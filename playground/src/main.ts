import "./style.css";
import * as monaco from "./monaco";
import EditorWorker from "monaco-editor/editor/editor.worker?worker";
import { loadChecker, type Checker, type Label } from "./checker";
import { EXAMPLES, type Example, type SourceFile } from "./examples";
import { LANGUAGE_ID, THEME_ID, registerInflexible } from "./inflexibleLanguage";
import { createRunner, type Diagnostic, type RunResult } from "./runner";

self.MonacoEnvironment = { getWorker: () => new EditorWorker() };

registerInflexible();

const STORAGE_PREFIX = "inflexible-playground";
/** Owner of the editor markers set from checker diagnostics. */
const MARKER_OWNER = "inflexible";
/** Delay between the last keystroke and the live check. */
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
const runner = createRunner(checkerPromise);

/** Set once the WebAssembly checker has loaded. */
let checker: Checker | undefined;
/** Set if the checker could not be loaded; the rest of the playground keeps working. */
let checkerError: string | undefined;

/** Latest diagnostics of each model, keyed by model URI. */
const diagnosticsByModel = new Map<string, readonly Diagnostic[]>();
/** Pending debounced checks, keyed by model URI. */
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
  const saved = localStorage.getItem(storageKey(example, file));
  const model = monaco.editor.createModel(saved ?? file.content, LANGUAGE_ID, uri);
  model.onDidChangeContent(() => {
    localStorage.setItem(storageKey(example, file), model.getValue());
    scheduleCheck(model, file.name);
  });
  return model;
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

function scheduleCheck(model: monaco.editor.ITextModel, fileName: string): void {
  const key = model.uri.toString();
  window.clearTimeout(pendingChecks.get(key));
  pendingChecks.set(
    key,
    window.setTimeout(() => {
      pendingChecks.delete(key);
      checkModel(model, fileName);
    }, CHECK_DELAY_MS),
  );
}

/** Checks every file of the example right away, so all tabs have markers and problems. */
function checkExample(example: Example): void {
  for (const file of example.files) {
    const model = modelFor(example, file);
    window.clearTimeout(pendingChecks.get(model.uri.toString()));
    pendingChecks.delete(model.uri.toString());
    checkModel(model, file.name);
  }
}

function checkModel(model: monaco.editor.ITextModel, fileName: string): void {
  if (!checker || model.isDisposed()) {
    return;
  }
  let diagnostics: Diagnostic[];
  try {
    diagnostics = checker
      .check(model.getValue())
      .map((diagnostic) => ({ ...diagnostic, file: fileName }));
  } catch (error) {
    diagnostics = [internalError(fileName, error)];
  }
  diagnosticsByModel.set(model.uri.toString(), diagnostics);
  monaco.editor.setModelMarkers(
    model,
    MARKER_OWNER,
    diagnostics.map((diagnostic) => toMarker(model, diagnostic)),
  );
  renderTabs();
  renderProblems();
  if (model === editor.getModel()) {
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

function exactRange(label: Label): monaco.IRange {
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
function reveal(fileName: string, label: Label): void {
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

function showConsole(state: ConsoleState, text: string): void {
  consoleStatus.textContent = STATE_LABELS[state];
  consoleStatus.dataset.state = state;
  consoleOutput.textContent = text;
}

function formatDiagnostic(diagnostic: Diagnostic): string {
  const { file, primary } = diagnostic;
  const lines = [`${file}:${primary.startLine}:${primary.startColumn}: error: ${diagnostic.message}`];
  if (primary.message) {
    lines.push(`  ${primary.message}`);
  }
  for (const label of diagnostic.secondary) {
    lines.push(
      `  ${file}:${label.startLine}:${label.startColumn}: note: ${label.message || "related location"}`,
    );
  }
  if (diagnostic.help) {
    lines.push(`  help: ${diagnostic.help}`);
  }
  return lines.join("\n");
}

function describe(result: RunResult): [ConsoleState, string] {
  switch (result.status) {
    case "ok":
      return ["ok", result.output];
    case "compileError":
      return [
        "error",
        `${result.diagnostics.map(formatDiagnostic).join("\n\n")}\n\n` +
          `${plural(result.diagnostics.length, "error")}. Open the Problems tab to jump to them.`,
      ];
    case "fatalError":
      return ["error", `${result.output}\nfatal error: ${result.message}`];
    case "unavailable":
      return ["unavailable", result.message];
  }
}

async function run(): Promise<void> {
  showView("output");
  showConsole("running", "");
  runButton.disabled = true;
  try {
    const files = currentExample.files.map((file) => ({
      name: file.name,
      content: modelFor(currentExample, file).getValue(),
    }));
    const result = await runner.run({ entry: currentExample.entry, files });
    const [state, text] = describe(result);
    showConsole(state, text);
  } catch (error) {
    showConsole("error", `unexpected playground failure: ${String(error)}`);
  } finally {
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
