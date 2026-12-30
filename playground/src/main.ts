import "./style.css";
import * as monaco from "./monaco";
import EditorWorker from "monaco-editor/editor/editor.worker?worker";
import { loadChecker, type Checker, type Label } from "./checker";
import { EXAMPLES, type Example, type SourceFile } from "./examples";
import { LANGUAGE_ID, THEME_ID, registerInflexible } from "./inflexibleLanguage";
import { TIME_LIMIT_MS, createRunner, type Diagnostic, type Location, type RunResult } from "./runner";

self.MonacoEnvironment = { getWorker: () => new EditorWorker() };

registerInflexible();

const STORAGE_PREFIX = "inflexible-playground";
/** Owner of the editor markers set from checker diagnostics. */
const MARKER_OWNER = "inflexible";
/** Delay between the last keystroke in any file of the example and the live check. */
const CHECK_DELAY_MS = 250;

function element<T extends HTMLElement>(id: string): T {
  const found = document.getElementById(id);
  if (!found) {
    throw new Error(`missing element #${id}`);
  }
  return found as T;
}

const exampleSelect = element<HTMLSelectElement>("example-select");
const runButton = element<HTMLButtonElement>("run-button");
const resetButton = element<HTMLButtonElement>("reset-button");
const fileTabs = element<HTMLElement>("file-tabs");
const problemTitle = element<HTMLElement>("problem-title");
const problemBody = element<HTMLElement>("problem-body");
const statusFile = element<HTMLElement>("status-file");
const statusProblems = element<HTMLButtonElement>("status-problems");
const statusCursor = element<HTMLElement>("status-cursor");
const consoleStatus = element<HTMLElement>("console-status");
const consoleOutput = element<HTMLElement>("console-output");
const problemsCount = element<HTMLElement>("problems-count");
const problemsView = element<HTMLElement>("problems-view");
const astOutput = element<HTMLElement>("ast-output");

const editor = monaco.editor.create(element("editor"), {
  language: LANGUAGE_ID,
  theme: THEME_ID,
  automaticLayout: true,
  fontFamily: "'JetBrains Mono', 'Fira Code', Menlo, Consolas, monospace",
  fontSize: 14,
  tabSize: 2,
  insertSpaces: true,
  detectIndentation: false,
  rulers: [100],
  minimap: { enabled: false },
  scrollBeyondLastLine: false,
  renderWhitespace: "boundary",
  padding: { top: 12 },
});

// ---------------------------------------------------------------------------------------------
// Checker state

const checkerPromise = loadChecker();
const runner = createRunner();

/** Set once the WebAssembly checker has loaded. */
let checker: Checker | undefined;
/** Set if the checker could not be loaded; the rest of the playground keeps working. */
let checkerError: string | undefined;

/** Latest diagnostics of each model, keyed by model URI. */
const diagnosticsByModel = new Map<string, readonly Diagnostic[]>();
/**
 * Pending debounced check, keyed by example id. A check covers every file of the example,
 * since an edit in one file can fix or cause errors in the files that import it.
 */
const pendingChecks = new Map<string, number>();

// ---------------------------------------------------------------------------------------------
// Models and files

function storageKey(example: Example, file: SourceFile): string {
  return `${STORAGE_PREFIX}:${example.id}:${file.name}`;
}

function modelUri(example: Example, file: SourceFile): monaco.Uri {
  return monaco.Uri.parse(`inmemory://playground/${example.id}/${file.name}`);
}

function modelFor(example: Example, file: SourceFile): monaco.editor.ITextModel {
  const uri = modelUri(example, file);
  const existing = monaco.editor.getModel(uri);
  if (existing) {
    return existing;
  }
  const model = monaco.editor.createModel(savedText(example, file), LANGUAGE_ID, uri);
  model.onDidChangeContent(() => {
    const saved: SavedFile = { base: file.content, text: model.getValue() };
    localStorage.setItem(storageKey(example, file), JSON.stringify(saved));
    scheduleCheck(example);
  });
  return model;
}

/** An edited file, with the original it was edited from. */
interface SavedFile {
  readonly base: string;
  readonly text: string;
}

/**
 * The user's edited version of a file, or its original content. An edit made on an older
 * version of the example (or saved in an older format) is discarded, so changes to the
 * examples always reach the editor.
 */
function savedText(example: Example, file: SourceFile): string {
  const key = storageKey(example, file);
  const raw = localStorage.getItem(key);
  if (raw === null) {
    return file.content;
  }
  try {
    const saved = JSON.parse(raw) as Partial<SavedFile>;
    if (saved.base === file.content && typeof saved.text === "string") {
      return saved.text;
    }
  } catch {
    // Not JSON: saved by an older version of the playground.
  }
  localStorage.removeItem(key);
  return file.content;
}

let currentExample: Example = EXAMPLES[0] as Example;
let currentFile: SourceFile = currentExample.files[0] as SourceFile;

function renderTabs(): void {
  fileTabs.replaceChildren(
    ...currentExample.files.map((file) => {
      const tab = document.createElement("button");
      tab.type = "button";
      tab.className = "file-tab";
      tab.textContent = file.name;
      if (file.name === currentExample.entry) {
        tab.title = "entry file (contains main)";
        tab.classList.add("entry");
      }
      if (file === currentFile) {
        tab.classList.add("active");
      }
      if ((diagnosticsByModel.get(modelUri(currentExample, file).toString())?.length ?? 0) > 0) {
        tab.classList.add("has-errors");
      }
      tab.addEventListener("click", () => openFile(file));
      return tab;
    }),
  );
}

function openFile(file: SourceFile): void {
  currentFile = file;
  editor.setModel(modelFor(currentExample, file));
  statusFile.textContent = file.name;
  renderTabs();
  renderProblems();
  renderAst();
  editor.focus();
}

function openExample(example: Example): void {
  currentExample = example;
  problemTitle.textContent = example.title;
  // Descriptions are static, trusted strings defined in examples.ts.
  problemBody.innerHTML = example.description;
  showConsole("idle", "Click Run (or press Ctrl/Cmd + Enter).");
  checkExample(example);
  openFile(example.files[0] as SourceFile);
}

function resetExample(): void {
  for (const file of currentExample.files) {
    localStorage.removeItem(storageKey(currentExample, file));
    monaco.editor.getModel(modelUri(currentExample, file))?.setValue(file.content);
  }
  showConsole("idle", "Example reset to its original version.");
}

// ---------------------------------------------------------------------------------------------
// Live checking: markers in the editor

function scheduleCheck(example: Example): void {
  window.clearTimeout(pendingChecks.get(example.id));
  pendingChecks.set(
    example.id,
    window.setTimeout(() => {
      pendingChecks.delete(example.id);
      checkExample(example);
    }, CHECK_DELAY_MS),
  );
}

/**
 * Checks every file of the example together, right away: syntax errors, and resolution errors
 * across modules (unknown names, missing imports, methods called with a prefix...).
 */
function checkExample(example: Example): void {
  window.clearTimeout(pendingChecks.get(example.id));
  pendingChecks.delete(example.id);
  if (!checker) {
    return;
  }
  const models = example.files.map((file) => ({ file, model: modelFor(example, file) }));
  let byFile: Map<string, readonly Diagnostic[]>;
  try {
    const checked = checker.checkProject(
      models.map(({ file, model }) => ({ name: file.name, source: model.getValue() })),
    );
    byFile = new Map(
      checked.map(({ file, diagnostics }) => [
        file,
        diagnostics.map((diagnostic) => ({ ...diagnostic, file })),
      ]),
    );
  } catch (error) {
    const first = example.files[0] as SourceFile;
    byFile = new Map([[first.name, [internalError(first.name, error)]]]);
  }
  for (const { file, model } of models) {
    const diagnostics = byFile.get(file.name) ?? [];
    diagnosticsByModel.set(model.uri.toString(), diagnostics);
    monaco.editor.setModelMarkers(
      model,
      MARKER_OWNER,
      diagnostics.map((diagnostic) => toMarker(model, diagnostic)),
    );
  }
  if (example === currentExample) {
    renderTabs();
    renderProblems();
    renderAst();
  }
}

function internalError(fileName: string, error: unknown): Diagnostic {
  const at = { message: "", startLine: 1, startColumn: 1, endLine: 1, endColumn: 1 };
  return {
    file: fileName,
    message: `internal checker error: ${error instanceof Error ? error.message : String(error)}`,
    help: "this is a bug in inflexible, not in your program",
    primary: at,
    secondary: [],
  };
}

function toMarker(model: monaco.editor.ITextModel, diagnostic: Diagnostic): monaco.editor.IMarkerData {
  const lines = [diagnostic.message];
  if (diagnostic.primary.message) {
    lines.push(diagnostic.primary.message);
  }
  if (diagnostic.help) {
    lines.push(`help: ${diagnostic.help}`);
  }
  return {
    severity: monaco.MarkerSeverity.Error,
    source: "inflexible",
    message: lines.join("\n"),
    ...visibleRange(model, diagnostic.primary),
    relatedInformation: diagnostic.secondary.map((label) => ({
      resource: model.uri,
      message: label.message || "related location",
      ...visibleRange(model, label),
    })),
  };
}

/** The position fields of a label or a run location. */
type Range = Pick<Label, "startLine" | "startColumn" | "endLine" | "endColumn">;

function exactRange(label: Range): monaco.IRange {
  return {
    startLineNumber: label.startLine,
    startColumn: label.startColumn,
    endLineNumber: label.endLine,
    endColumn: label.endColumn,
  };
}

/** The label's range, widened to at least one column so that empty spans get a visible marker. */
function visibleRange(model: monaco.editor.ITextModel, label: Label): monaco.IRange {
  const range = exactRange(label);
  const isEmpty =
    range.startLineNumber > range.endLineNumber ||
    (range.startLineNumber === range.endLineNumber && range.endColumn <= range.startColumn);
  if (!isEmpty) {
    return range;
  }
  const line = Math.min(range.startLineNumber, model.getLineCount());
  const maxColumn = model.getLineMaxColumn(line);
  const column = Math.min(range.startColumn, maxColumn);
  if (column < maxColumn) {
    // Underline the character at the position.
    return { startLineNumber: line, startColumn: column, endLineNumber: line, endColumn: column + 1 };
  }
  if (column > 1) {
    // At the end of a line (e.g. "expected `}`" at end of file): underline the last character.
    return { startLineNumber: line, startColumn: column - 1, endLineNumber: line, endColumn: column };
  }
  // Empty line: Monaco still draws a short marker for an empty range.
  return { startLineNumber: line, startColumn: 1, endLineNumber: line, endColumn: 1 };
}

// ---------------------------------------------------------------------------------------------
// Output panel views: Output, Problems, Syntax tree

type View = "output" | "problems" | "ast";

let activeView: View = "output";

function showView(view: View): void {
  activeView = view;
  for (const tab of document.querySelectorAll<HTMLElement>(".console-tab")) {
    const active = tab.dataset.view === view;
    tab.classList.toggle("active", active);
    tab.setAttribute("aria-selected", String(active));
  }
  for (const panel of document.querySelectorAll<HTMLElement>(".console > [data-view]")) {
    panel.hidden = panel.dataset.view !== view;
  }
  renderAst();
}

function plural(count: number, noun: string): string {
  return `${count} ${noun}${count === 1 ? "" : "s"}`;
}

function exampleDiagnostics(): Diagnostic[] {
  return currentExample.files.flatMap(
    (file) => diagnosticsByModel.get(modelUri(currentExample, file).toString()) ?? [],
  );
}

function renderProblems(): void {
  // Status bar: errors of the current file.
  if (checkerError) {
    statusProblems.textContent = "Checker unavailable";
    statusProblems.dataset.state = "unavailable";
    statusProblems.title = checkerError;
  } else if (!checker) {
    statusProblems.textContent = "Loading checker...";
    statusProblems.dataset.state = "loading";
    statusProblems.title = "";
  } else {
    const count =
      diagnosticsByModel.get(modelUri(currentExample, currentFile).toString())?.length ?? 0;
    statusProblems.textContent = count === 0 ? "No errors" : plural(count, "error");
    statusProblems.dataset.state = count === 0 ? "ok" : "error";
    statusProblems.title = "Show problems";
  }

  // Problems view: errors of every file of the example, grouped by file.
  const diagnostics = exampleDiagnostics();
  problemsCount.textContent = diagnostics.length > 0 ? String(diagnostics.length) : "";
  problemsCount.hidden = diagnostics.length === 0;

  if (checkerError || !checker) {
    const message = document.createElement("p");
    message.className = checkerError ? "problems-empty problems-failure" : "problems-empty";
    message.textContent = checkerError ?? "Loading the checker...";
    problemsView.replaceChildren(message);
    return;
  }
  if (diagnostics.length === 0) {
    const message = document.createElement("p");
    message.className = "problems-empty";
    message.textContent = "No problems in this example.";
    problemsView.replaceChildren(message);
    return;
  }
  const list = document.createElement("ul");
  list.className = "problems-list";
  list.append(...diagnostics.map(problemItem));
  problemsView.replaceChildren(list);
}

function problemItem(diagnostic: Diagnostic): HTMLLIElement {
  const item = document.createElement("li");
  const button = document.createElement("button");
  button.type = "button";
  button.className = "problem-item";
  button.title = "Go to this error";
  button.addEventListener("click", () => reveal(diagnostic.file, diagnostic.primary));

  const location = document.createElement("span");
  location.className = "problem-location";
  location.textContent =
    `${diagnostic.file}:${diagnostic.primary.startLine}:${diagnostic.primary.startColumn}`;

  const message = document.createElement("span");
  message.className = "problem-message";
  message.textContent = diagnostic.primary.message
    ? `${diagnostic.message}: ${diagnostic.primary.message}`
    : diagnostic.message;

  button.append(location, message);
  if (diagnostic.help) {
    const help = document.createElement("span");
    help.className = "problem-help";
    help.textContent = `help: ${diagnostic.help}`;
    button.append(help);
  }
  item.append(button);
  return item;
}

/** Opens the file (if needed), selects the label's range and scrolls it into view. */
function reveal(fileName: string, label: Range): void {
  const file = currentExample.files.find((candidate) => candidate.name === fileName);
  if (!file) {
    return;
  }
  if (file !== currentFile) {
    openFile(file);
  }
  const range = exactRange(label);
  editor.setSelection(range);
  editor.revealRangeInCenterIfOutsideViewport(range);
  editor.focus();
}

function renderAst(): void {
  if (activeView !== "ast") {
    return;
  }
  const model = editor.getModel();
  if (checkerError) {
    astOutput.textContent = checkerError;
  } else if (!checker || !model) {
    astOutput.textContent = "Loading the checker...";
  } else {
    try {
      astOutput.textContent = checker.dumpAst(model.getValue());
    } catch (error) {
      astOutput.textContent = `internal checker error: ${String(error)}`;
    }
  }
}

// ---------------------------------------------------------------------------------------------
// Run

type ConsoleState = "idle" | "running" | "ok" | "error" | "unavailable";

const STATE_LABELS: Record<ConsoleState, string> = {
  idle: "",
  running: "running...",
  ok: "success",
  error: "error",
  unavailable: "interpreter unavailable",
};

/** Notes shown under fatal errors that the type checker (M5) will turn into compile errors. */
const INTERNAL_NOTE = "note: this will be a compile error once the type checker exists";

function showConsole(state: ConsoleState, ...content: (Node | string)[]): void {
  consoleStatus.textContent = STATE_LABELS[state];
  consoleStatus.dataset.state = state;
  consoleOutput.replaceChildren(...content);
}

function span(className: string, text: string): HTMLSpanElement {
  const element = document.createElement("span");
  element.className = className;
  element.textContent = text;
  return element;
}

function block(className: string, ...content: (Node | string)[]): HTMLDivElement {
  const element = document.createElement("div");
  element.className = className;
  element.append(...content);
  return element;
}

/** `file:line:col` as a button that jumps to the location in the editor. */
function locationLink(file: string, range: Range): HTMLButtonElement {
  const button = document.createElement("button");
  button.type = "button";
  button.className = "output-location";
  button.title = "Go to this location";
  button.textContent = `${file}:${range.startLine}:${range.startColumn}`;
  button.addEventListener("click", () => reveal(file, range));
  return button;
}

/** What the program printed; a muted note when it printed nothing. */
function programOutput(output: string, emptyNote: string): Node[] {
  return output === "" ? [span("output-note", emptyNote)] : [block("output-text", output)];
}

function compileErrorView(diagnostic: Diagnostic): HTMLDivElement {
  const { file, primary } = diagnostic;
  const view = block(
    "output-diagnostic",
    locationLink(file, primary),
    span("output-error", " error: "),
    diagnostic.message,
  );
  if (primary.message) {
    view.append(block("output-detail", primary.message));
  }
  for (const label of diagnostic.secondary) {
    view.append(
      block(
        "output-detail",
        locationLink(file, label),
        ` note: ${label.message || "related location"}`,
      ),
    );
  }
  if (diagnostic.help) {
    view.append(block("output-detail output-help", `help: ${diagnostic.help}`));
  }
  return view;
}

function fatalErrorView(message: string, internal: boolean, location: Location | null): HTMLDivElement {
  const view = block("output-diagnostic output-fatal", span("output-error", "fatal error: "), message);
  if (location) {
    view.append(" at ", locationLink(location.file, location));
  }
  if (internal) {
    view.append(block("output-detail output-help", INTERNAL_NOTE));
  }
  return view;
}

function showResult(result: RunResult): void {
  switch (result.status) {
    case "ok":
      showConsole("ok", ...programOutput(result.output, "The program finished without printing anything."));
      return;
    case "compileError":
      showConsole(
        "error",
        ...result.diagnostics.map(compileErrorView),
        span(
          "output-note",
          `${plural(result.diagnostics.length, "error")}. Click a location to jump to it.`,
        ),
      );
      return;
    case "fatalError":
      showConsole(
        "error",
        ...(result.output === "" ? [] : programOutput(result.output, "")),
        fatalErrorView(result.message, result.internal, result.location),
      );
      return;
    case "timeout":
      showConsole("error", block("output-diagnostic output-fatal", result.message));
      return;
    case "unavailable":
      showConsole("unavailable", block("output-text", result.message));
      return;
  }
}

let running = false;

async function run(): Promise<void> {
  if (running) {
    return;
  }
  running = true;
  showView("output");
  showConsole("running", span("output-note", `Running (stopped after ${TIME_LIMIT_MS / 1000} s)...`));
  runButton.disabled = true;
  try {
    const files = currentExample.files.map((file) => ({
      name: file.name,
      content: modelFor(currentExample, file).getValue(),
    }));
    showResult(await runner.run({ entry: currentExample.entry, files }));
  } catch (error) {
    showConsole("error", block("output-text", `unexpected playground failure: ${String(error)}`));
  } finally {
    running = false;
    runButton.disabled = false;
  }
}

// ---------------------------------------------------------------------------------------------
// Wiring

for (const example of EXAMPLES) {
  const option = document.createElement("option");
  option.value = example.id;
  option.textContent = example.title;
  exampleSelect.append(option);
}

exampleSelect.addEventListener("change", () => {
  const selected = EXAMPLES.find((example) => example.id === exampleSelect.value);
  if (selected) {
    const url = new URL(window.location.href);
    url.searchParams.set("example", selected.id);
    window.history.replaceState(null, "", url);
    openExample(selected);
  }
});
runButton.addEventListener("click", () => void run());
resetButton.addEventListener("click", resetExample);
statusProblems.addEventListener("click", () => showView("problems"));
for (const tab of document.querySelectorAll<HTMLElement>(".console-tab")) {
  tab.addEventListener("click", () => showView(tab.dataset.view as View));
}
editor.addCommand(monaco.KeyMod.CtrlCmd | monaco.KeyCode.Enter, () => void run());
editor.onDidChangeCursorPosition((event) => {
  statusCursor.textContent = `Ln ${event.position.lineNumber}, Col ${event.position.column}`;
});

// `?example=<id>` opens a specific example, so links can be shared.
const requestedId = new URLSearchParams(window.location.search).get("example");
const requested = EXAMPLES.find((example) => example.id === requestedId);
if (requested) {
  currentExample = requested;
  exampleSelect.value = requested.id;
}
openExample(currentExample);

checkerPromise.then(
  (loaded) => {
    checker = loaded;
    checkExample(currentExample);
  },
  (error: unknown) => {
    checkerError = error instanceof Error ? error.message : String(error);
    console.error(error);
    renderProblems();
    renderAst();
  },
);
