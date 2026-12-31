import "./style.css";
import * as monaco from "./monaco";
import EditorWorker from "monaco-editor/editor/editor.worker?worker";
import { FMT_HELP, isFixedByFormat, loadChecker, type Checker, type Label } from "./checker";
import { CATEGORIES, EXAMPLES, type Example, type SourceFile, isResource } from "./examples";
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

const exampleTree = element<HTMLUListElement>("example-tree");
const runButton = element<HTMLButtonElement>("run-button");
const formatButton = element<HTMLButtonElement>("format-button");
const resetButton = element<HTMLButtonElement>("reset-button");
const fileTabs = element<HTMLElement>("file-tabs");
const problemTitle = element<HTMLElement>("problem-title");
const problemBody = element<HTMLElement>("problem-body");
const problemOutput = element<HTMLElement>("problem-output");
const problemOutputTitle = element<HTMLElement>("problem-output-title");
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
  // Resources are YAML, which the playground only shows as text.
  const language = isResource(file.name) ? "plaintext" : LANGUAGE_ID;
  const model = monaco.editor.createModel(savedText(example, file), language, uri);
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

/** `focus` is false when the example was picked from the sidebar, so keyboard users stay there. */
function openFile(file: SourceFile, focus = true): void {
  currentFile = file;
  editor.setModel(modelFor(currentExample, file));
  statusFile.textContent = file.name;
  renderTabs();
  renderProblems();
  renderAst();
  if (focus) {
    editor.focus();
  }
}

function openExample(example: Example, focus = true): void {
  currentExample = example;
  problemTitle.textContent = example.title;
  // Descriptions are static, trusted HTML fragments from examples/<id>/description.html.
  problemBody.innerHTML = example.description;
  // The expected output is program text: set as text so `<` and `&` show as written. The final
  // line break would show as an empty last line.
  problemOutput.textContent = example.expectedOutput.replace(/\n$/, "");
  problemOutput.hidden = example.expectedOutput === "";
  problemOutputTitle.hidden = problemOutput.hidden;
  markCurrentInTree(example);
  showConsole("idle", "Click Run (or press Ctrl/Cmd + Enter).");
  checkExample(example);
  openFile(example.files[0] as SourceFile, focus);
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
 * Checks every file of the example together, right away: syntax errors, and resolution and type
 * errors across modules (unknown names, missing imports, wrong types, unknown methods...).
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

/** The `code` of the markers of formatting errors, which the Format quick fix repairs. */
const FORMAT_CODE = "format";

/** The compiler's help, with the playground's way to format instead of the command line's. */
function displayHelp(help: string): string {
  return help.endsWith(FMT_HELP)
    ? `${help.slice(0, -FMT_HELP.length)}press Format (Shift+Alt+F) to format the file`
    : help;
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
    lines.push(`help: ${displayHelp(diagnostic.help)}`);
  }
  return {
    severity: monaco.MarkerSeverity.Error,
    source: "inflexible",
    // Marks the errors that the Format quick fix repairs.
    ...(isFixedByFormat(diagnostic) ? { code: FORMAT_CODE } : {}),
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
    help.textContent = `help: ${displayHelp(diagnostic.help)}`;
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
  } else if (isResource(currentFile.name)) {
    astOutput.textContent = "Resources are YAML files: they have no syntax tree here.";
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

/** Note shown under fatal errors that the compiler is meant to prevent: a program that compiles cannot reach them. */
const INTERNAL_NOTE = "note: the compiler is meant to prevent this error, so it is a bug in inflexible; please report it";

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
    view.append(block("output-detail output-help", `help: ${displayHelp(diagnostic.help)}`));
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
// Formatting (SPEC 8): the Format button, Shift+Alt+F and the quick fix of formatting errors

/** The canonical text of a model, or `undefined` when it cannot be formatted (or is already). */
function canonicalText(model: monaco.editor.ITextModel): string | undefined {
  if (!checker) {
    return undefined;
  }
  const text = model.getValue();
  const { formatted } = checker.format(text);
  return formatted === null || formatted === text ? undefined : formatted;
}

/** Shift+Alt+F and the editor's "Format Document" command. */
monaco.languages.registerDocumentFormattingEditProvider(LANGUAGE_ID, {
  displayName: "inflexible fmt",
  provideDocumentFormattingEdits(model) {
    const formatted = canonicalText(model);
    return formatted === undefined ? [] : [{ range: model.getFullModelRange(), text: formatted }];
  },
});

/** A "Format the file" quick fix on every formatting error. */
monaco.languages.registerCodeActionProvider(LANGUAGE_ID, {
  provideCodeActions(model, _range, context) {
    const markers = context.markers.filter((marker) => marker.code === FORMAT_CODE);
    const formatted = markers.length > 0 ? canonicalText(model) : undefined;
    if (formatted === undefined) {
      return { actions: [], dispose: () => undefined };
    }
    const action: monaco.languages.CodeAction = {
      title: "Format the file",
      kind: "quickfix",
      diagnostics: markers,
      isPreferred: true,
      edit: {
        edits: [
          {
            resource: model.uri,
            versionId: model.getVersionId(),
            textEdit: { range: model.getFullModelRange(), text: formatted },
          },
        ],
      },
    };
    return { actions: [action], dispose: () => undefined };
  },
});

/** The Format button: formats the open file, or explains why it cannot. */
function formatCurrentFile(): void {
  const model = editor.getModel();
  if (!checker || !model) {
    showConsole("idle", checkerError ?? "The formatter is still loading.");
    return;
  }
  if (isResource(currentFile.name)) {
    showConsole("idle", "Resources are YAML files: only inflexible files are formatted.");
    return;
  }
  const { formatted, diagnostics } = checker.format(model.getValue());
  if (formatted === null) {
    const reason = diagnostics[0]?.message ?? "it has errors";
    showView("output");
    showConsole("error", block("output-text", `Cannot format this file: ${reason}. Fix the errors first.`));
    return;
  }
  void editor.getAction("editor.action.formatDocument")?.run();
  editor.focus();
}

// ---------------------------------------------------------------------------------------------
// Sidebar: examples grouped by category

/**
 * The page URL for an example. The `/` of the id is kept as is (instead of `%2F`) so shared
 * links stay readable; ids are folder names, so they need no other escaping.
 */
function exampleHref(example: Example): string {
  const params = new URLSearchParams(window.location.search);
  params.set("example", example.id);
  return `?${params.toString().replaceAll("%2F", "/")}${window.location.hash}`;
}

function selectExample(example: Example): void {
  if (example === currentExample) {
    return;
  }
  window.history.replaceState(null, "", exampleHref(example));
  openExample(example, false);
}

function setExpanded(toggle: HTMLElement, expanded: boolean): void {
  toggle.setAttribute("aria-expanded", String(expanded));
  const list = document.getElementById(toggle.getAttribute("aria-controls") ?? "");
  if (list) {
    list.hidden = !expanded;
  }
}

/**
 * Categories are disclosure buttons and examples are links (`?example=<id>`), so the tree works
 * with Tab, Enter and Space, and an example can be opened in a new tab. Plain clicks switch the
 * example in place instead of reloading the page.
 */
function renderTree(): void {
  exampleTree.replaceChildren(
    ...CATEGORIES.map((category) => {
      const item = document.createElement("li");
      item.className = "tree-category";

      const listId = `tree-${category.id}`;
      const toggle = document.createElement("button");
      toggle.type = "button";
      toggle.className = "tree-toggle";
      toggle.textContent = category.title;
      toggle.setAttribute("aria-controls", listId);
      toggle.addEventListener("click", () =>
        setExpanded(toggle, toggle.getAttribute("aria-expanded") !== "true"),
      );

      const list = document.createElement("ul");
      list.id = listId;
      list.className = "tree-examples";
      list.append(
        ...category.examples.map((example) => {
          const entry = document.createElement("li");
          const link = document.createElement("a");
          link.className = "tree-example";
          link.href = exampleHref(example);
          link.textContent = example.title;
          link.dataset.example = example.id;
          link.addEventListener("click", (event) => {
            // Modified clicks keep their browser meaning (open in a new tab or window).
            const modified = event.metaKey || event.ctrlKey || event.shiftKey || event.altKey;
            if (event.button !== 0 || modified) {
              return;
            }
            event.preventDefault();
            selectExample(example);
          });
          entry.append(link);
          return entry;
        }),
      );

      item.append(toggle, list);
      setExpanded(toggle, true);
      return item;
    }),
  );
}

/** Highlights the current example, expanding its category so it is visible. */
function markCurrentInTree(example: Example): void {
  for (const link of exampleTree.querySelectorAll<HTMLAnchorElement>(".tree-example")) {
    const current = link.dataset.example === example.id;
    if (current) {
      link.setAttribute("aria-current", "page");
      const toggle = link.closest(".tree-category")?.querySelector<HTMLElement>(".tree-toggle");
      if (toggle) {
        setExpanded(toggle, true);
      }
      link.scrollIntoView({ block: "nearest" });
    } else {
      link.removeAttribute("aria-current");
    }
  }
}

/** Arrow keys move between the visible items, as in a file tree; Left and Right fold. */
function onTreeKeydown(event: KeyboardEvent): void {
  // Leave shortcuts such as Alt + Left (browser back) alone.
  if (event.altKey || event.ctrlKey || event.metaKey || event.shiftKey) {
    return;
  }
  const items = [
    ...exampleTree.querySelectorAll<HTMLElement>(".tree-toggle, .tree-example"),
  ].filter((item) => item.closest("[hidden]") === null);
  const active = items.find((item) => item === document.activeElement);
  if (!active) {
    return;
  }
  const index = items.indexOf(active);
  const isToggle = active.classList.contains("tree-toggle");
  const expanded = active.getAttribute("aria-expanded") === "true";
  let target: HTMLElement | null | undefined;
  switch (event.key) {
    case "ArrowDown":
      target = items[index + 1];
      break;
    case "ArrowUp":
      target = items[index - 1];
      break;
    case "Home":
      target = items[0];
      break;
    case "End":
      target = items[items.length - 1];
      break;
    case "ArrowRight":
      if (isToggle && !expanded) {
        setExpanded(active, true);
      } else if (isToggle) {
        target = items[index + 1];
      }
      break;
    case "ArrowLeft":
      if (isToggle && expanded) {
        setExpanded(active, false);
      } else if (!isToggle) {
        target = active.closest(".tree-category")?.querySelector<HTMLElement>(".tree-toggle");
      }
      break;
    default:
      return;
  }
  event.preventDefault();
  target?.focus();
}

// ---------------------------------------------------------------------------------------------
// Storage housekeeping

/**
 * Removes saved edits of files that no longer exist (examples renamed or removed, such as the
 * flat examples of earlier versions), so they do not stay in localStorage forever.
 */
function removeStaleEdits(): void {
  const known = new Set(
    EXAMPLES.flatMap((example) => example.files.map((file) => storageKey(example, file))),
  );
  const stale: string[] = [];
  for (let i = 0; i < localStorage.length; i++) {
    const key = localStorage.key(i);
    if (key?.startsWith(`${STORAGE_PREFIX}:`) && !known.has(key)) {
      stale.push(key);
    }
  }
  for (const key of stale) {
    localStorage.removeItem(key);
  }
}

// ---------------------------------------------------------------------------------------------
// Wiring

renderTree();
exampleTree.addEventListener("keydown", onTreeKeydown);
runButton.addEventListener("click", () => void run());
formatButton.addEventListener("click", formatCurrentFile);
resetButton.addEventListener("click", resetExample);
statusProblems.addEventListener("click", () => showView("problems"));
for (const tab of document.querySelectorAll<HTMLElement>(".console-tab")) {
  tab.addEventListener("click", () => showView(tab.dataset.view as View));
}
editor.addCommand(monaco.KeyMod.CtrlCmd | monaco.KeyCode.Enter, () => void run());
editor.onDidChangeCursorPosition((event) => {
  statusCursor.textContent = `Ln ${event.position.lineNumber}, Col ${event.position.column}`;
});

removeStaleEdits();

// `?example=<category>/<example>` opens a specific example, so links can be shared. An unknown
// id (e.g. from an older version of the playground) falls back to the first example.
const requestedId = new URLSearchParams(window.location.search).get("example");
const requested = EXAMPLES.find((example) => example.id === requestedId);
if (requested) {
  currentExample = requested;
} else if (requestedId !== null) {
  window.history.replaceState(null, "", exampleHref(currentExample));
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
