import * as monaco from "./monaco";
import EditorWorker from "monaco-editor/editor/editor.worker?worker";
import { FMT_HELP, isFixedByFormat, loadChecker, type Checker, type FormatResult, type Label } from "./checker";
import { CATEGORIES, EXAMPLES, type Example, type SourceFile, isResource } from "./examples";
import {
  EXERCISES,
  RUNS_BEFORE_SOLUTION,
  difficultyLabel,
  hintsShown,
  isSolved,
  loadSolution,
  nextExercise,
  openFiles,
  personalFile,
  recordHint,
  recordRun,
  runsOf,
  solutionUnlocked,
  testsPath,
  type Exercise,
  type ExerciseFiles,
} from "./exercises";
import { readItem, removeItem, storageKeys, writeItem } from "./storage";
import { renderReport } from "./testReport";
import { LANGUAGE_ID, THEME_ID, registerInflexible } from "./inflexibleLanguage";
import {
  TIME_LIMIT_MS,
  createRunner,
  type Diagnostic,
  type Location,
  type OutputLine,
  type RunResult,
  type TestRunResult,
  type TraceLine,
} from "./runner";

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

const layout = element<HTMLElement>("layout");
const exampleTree = element<HTMLUListElement>("example-tree");
const exerciseList = element<HTMLOListElement>("exercise-list");
const tabExamples = element<HTMLButtonElement>("tab-examples");
const tabExercises = element<HTMLButtonElement>("tab-exercises");
const hintButton = element<HTMLButtonElement>("hint-button");
const solutionButton = element<HTMLButtonElement>("solution-button");
const problemMeta = element<HTMLElement>("problem-meta");
const exerciseExtras = element<HTMLElement>("exercise-extras");
const hintsSection = element<HTMLElement>("hints");
const hintListElement = element<HTMLOListElement>("hint-list");
const solutionSection = element<HTMLElement>("solution");
const solutionCode = element<HTMLElement>("solution-code");
const cheatsheet = element<HTMLElement>("cheatsheet");
const testsTab = element<HTMLElement>("tests-tab");
const testsView = element<HTMLElement>("tests-view");
const runButton = element<HTMLButtonElement>("run-button");
const runTestsButton = element<HTMLButtonElement>("run-tests-button");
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

// The page ships with a "Loading editor..." message in the container; Monaco replaces it.
element("editor").replaceChildren();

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
    writeItem(storageKey(example, file), JSON.stringify(saved));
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
  const raw = readItem(key);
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
  removeItem(key);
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
  if (mode === "examples") {
    testsView.replaceChildren(
      span("output-note", "Click Run tests (or press Shift+Ctrl/Cmd + Enter) to run the tests of this example."),
    );
  }
  updateTestControls();
  checkExample(example);
  openFile(example.files[0] as SourceFile, focus);
}

/** Whether the example has test files (SPEC 12.2): the files under `tests/`. */
function hasTests(example: Example): boolean {
  return example.files.some((file) => file.name.startsWith("tests/") && file.name.endsWith(".ifx"));
}

/**
 * The Tests tab is for the exercises and for the examples that have tests; the Run tests button
 * is only for those examples (an exercise has a single button, Run, which runs its tests).
 */
function updateTestControls(): void {
  const examplesWithTests = mode === "examples" && hasTests(currentExample);
  testsTab.hidden = mode === "examples" && !examplesWithTests;
  runTestsButton.hidden = !examplesWithTests;
  if (testsTab.hidden && activeView === "tests") {
    showView("output");
  }
}

function resetExample(): void {
  for (const file of currentExample.files) {
    removeItem(storageKey(currentExample, file));
    monaco.editor.getModel(modelUri(currentExample, file))?.setValue(file.content);
  }
  showConsole(
    "idle",
    mode === "exercises" ? "Starter code restored." : "Example reset to its original version.",
  );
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

type View = "output" | "tests" | "problems" | "ast";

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

/**
 * What the program printed, in order; a muted note when it printed nothing. Lines printed with
 * `console.printError` (standard error) are styled as errors.
 */
function programOutput(output: readonly OutputLine[], emptyNote: string): Node[] {
  if (output.length === 0) {
    return emptyNote === "" ? [] : [span("output-note", emptyNote)];
  }
  const text = block("output-text");
  for (const line of output) {
    if (line.error) {
      text.append(span("output-stderr", line.text), "\n");
    } else {
      text.append(`${line.text}\n`);
    }
  }
  return [text];
}

/** The note under the output of a program that set an exit code other than 0 (decision 0030). */
function exitCodeNote(code: number): HTMLElement {
  return block("output-note output-exit", `exited with code ${code}`);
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

function fatalErrorView(
  message: string,
  internal: boolean,
  location: Location | null,
  trace: readonly TraceLine[],
): HTMLDivElement {
  const view = block("output-diagnostic output-fatal", span("output-error", "fatal error: "), message);
  if (location) {
    view.append(" at ", locationLink(location.file, location));
  }
  // The calls that led to the error, innermost first (decision 0030), each linked to its line.
  for (const line of trace) {
    const detail = block("output-detail output-trace", line.text);
    if (line.location) {
      detail.append(" at ", locationLink(line.location.file, line.location));
    }
    detail.append(line.after);
    view.append(detail);
  }
  if (internal) {
    view.append(block("output-detail output-help", INTERNAL_NOTE));
  }
  return view;
}

function showResult(result: RunResult): void {
  switch (result.status) {
    case "ok": {
      const exited = result.exitCode === 0 ? [] : [exitCodeNote(result.exitCode)];
      const empty = result.exitCode === 0 ? "The program finished without printing anything." : "";
      showConsole(result.exitCode === 0 ? "ok" : "error", ...programOutput(result.output, empty), ...exited);
      return;
    }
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
        ...programOutput(result.output, ""),
        fatalErrorView(result.message, result.internal, result.location, result.trace),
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

/** Whether a run is in progress: there is never more than one, so both run buttons wait for it. */
let running = false;

function setRunning(value: boolean): void {
  running = value;
  runButton.disabled = value;
  runTestsButton.disabled = value;
}

async function run(): Promise<void> {
  if (running) {
    return;
  }
  if (mode === "exercises") {
    await runExerciseTests();
    return;
  }
  setRunning(true);
  showView("output");
  showConsole("running", span("output-note", `Running (stopped after ${TIME_LIMIT_MS / 1000} s)...`));
  try {
    const files = currentExample.files.map((file) => ({
      name: file.name,
      content: modelFor(currentExample, file).getValue(),
    }));
    showResult(await runner.run({ entry: currentExample.entry, files }));
  } catch (error) {
    showConsole("error", block("output-text", `unexpected playground failure: ${String(error)}`));
  } finally {
    setRunning(false);
  }
}

/** Runs the tests of the open example (every file under `tests/`) on the current text of all its files. */
async function runExampleTests(): Promise<void> {
  const example = currentExample;
  if (running || mode !== "examples" || !hasTests(example)) {
    return;
  }
  setRunning(true);
  showView("tests");
  showTests("running", span("output-note", `Running the tests (stopped after ${TIME_LIMIT_MS / 1000} s)...`));
  try {
    const files = example.files.map((file) => ({
      name: file.name,
      content: modelFor(example, file).getValue(),
    }));
    const result = await runner.runProjectTests(files);
    if (currentExample === example) {
      showTestResult(result);
    }
  } catch (error) {
    showTests("error", block("output-text", `unexpected playground failure: ${String(error)}`));
  } finally {
    setRunning(false);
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
  let result: FormatResult;
  try {
    result = checker.format(model.getValue());
  } catch (error) {
    showView("output");
    showConsole("error", block("output-text", internalError(currentFile.name, error).message));
    return;
  }
  const { formatted, diagnostics } = result;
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
  params.delete("exercise");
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
// Exercises (decision 0025): the same editor and runner, with a statement, hints, a solution that
// unlocks, and a test report. An exercise is shown as an `Example` with one file, the starter
// code, so the editor, the saved edits and the live check work as they do for examples.

type Mode = "examples" | "exercises";

let mode: Mode = "examples";
/** The example open when the person switched to the exercises, and the exercise left behind. */
let lastExample: Example = currentExample;
let lastExercise: Exercise | undefined;
let currentExercise: Exercise | undefined;
let currentExerciseFiles: ExerciseFiles | undefined;
let solutionShown = false;
/** Identifies the latest request to open an exercise, so a slow load cannot replace a newer one. */
let openingExercise = 0;

const exerciseExamples = new Map<string, Example>();

function exerciseStorageKey(exercise: Exercise): string {
  return `${STORAGE_PREFIX}:exercises/${exercise.id}:${exercise.module}.ifx`;
}

/** The exercise as an example whose only file is the one the person edits. */
function exampleOf(exercise: Exercise, files: ExerciseFiles): Example {
  let example = exerciseExamples.get(exercise.id);
  if (!example) {
    const file = personalFile(exercise, files.starter);
    example = {
      id: `exercises/${exercise.id}`,
      title: exercise.title,
      description: files.statement,
      expectedOutput: "",
      entry: file.name,
      files: [file],
    };
    exerciseExamples.set(exercise.id, example);
  }
  return example;
}

function setMode(next: Mode): void {
  mode = next;
  const exercises = next === "exercises";
  layout.dataset.mode = next;
  for (const [tab, active] of [
    [tabExamples, !exercises],
    [tabExercises, exercises],
  ] as const) {
    tab.classList.toggle("active", active);
    tab.setAttribute("aria-selected", String(active));
  }
  exampleTree.hidden = exercises;
  exerciseList.hidden = !exercises;
  cheatsheet.hidden = exercises;
  problemMeta.hidden = !exercises;
  exerciseExtras.hidden = !exercises;
  solutionButton.hidden = !exercises;
  // The columns changed width: the editor measures itself again.
  editor.layout();
  runButton.textContent = exercises ? "▶ Run tests" : "▶ Run";
  runButton.title = exercises ? "Run the tests (Ctrl/Cmd + Enter)" : "Run (Ctrl/Cmd + Enter)";
  resetButton.title = exercises
    ? "Go back to the starter code"
    : "Discard your edits to this example";
  if (!exercises) {
    hintButton.hidden = true;
    currentExercise = undefined;
    currentExerciseFiles = undefined;
  }
  updateTestControls();
}

/** The page URL of an exercise (relative, so it works wherever the playground is served). */
function exerciseHref(exercise: Exercise): string {
  const params = new URLSearchParams(window.location.search);
  params.delete("example");
  params.set("exercise", exercise.id);
  return `?${params.toString()}${window.location.hash}`;
}

/** The Examples tab: back to the example the person was reading. */
function showExamples(): void {
  if (mode === "examples") {
    return;
  }
  openingExercise += 1;
  lastExercise = currentExercise ?? lastExercise;
  setMode("examples");
  window.history.replaceState(null, "", exampleHref(lastExample));
  currentExample = lastExample;
  openExample(lastExample, false);
}

/**
 * The Exercises tab: `exercise`, or the one the person left, or the first one not solved yet
 * (the first one when all are).
 */
function showExercises(exercise?: Exercise): void {
  if (mode === "exercises" && exercise === undefined) {
    return;
  }
  if (mode === "examples") {
    lastExample = currentExample;
  }
  const target =
    exercise ?? lastExercise ?? EXERCISES.find((candidate) => !isSolved(candidate)) ?? EXERCISES[0];
  if (target) {
    void openExercise(target, false);
  }
}

async function openExercise(exercise: Exercise, focus = true): Promise<void> {
  const ticket = ++openingExercise;
  setMode("exercises");
  window.history.replaceState(null, "", exerciseHref(exercise));
  markCurrentExercise(exercise);
  let files: ExerciseFiles;
  try {
    files = await openFiles(exercise);
  } catch (error) {
    if (ticket === openingExercise) {
      problemTitle.textContent = exercise.title;
      problemBody.textContent = `Could not load this exercise: ${String(error)}`;
    }
    return;
  }
  if (ticket !== openingExercise) {
    return;
  }
  currentExercise = exercise;
  currentExerciseFiles = files;
  solutionShown = false;
  openExample(exampleOf(exercise, files), focus);
  problemMeta.textContent = `Exercise ${exercise.number} of ${EXERCISES.length} · ${difficultyLabel(exercise.difficulty)}`;
  solutionSection.hidden = true;
  solutionCode.textContent = "";
  renderHints();
  renderExerciseActions();
  showView("tests");
  showTests("idle", span("output-note", "Run the tests to see how your code does."));
  showConsole("idle", "Run the tests to see how your code does.");
}

/** The hints already shown, one more with each click of "Show hint". */
function renderHints(): void {
  const exercise = currentExercise;
  const files = currentExerciseFiles;
  if (!exercise || !files) {
    return;
  }
  const shown = Math.min(hintsShown(exercise), files.hints.length);
  hintsSection.hidden = shown === 0;
  hintListElement.replaceChildren(
    ...files.hints.slice(0, shown).map((hint) => {
      const item = document.createElement("li");
      // Hints are static, trusted HTML fragments from exercises/<id>/hints.html.
      item.innerHTML = hint;
      return item;
    }),
  );
}

/** The labels and availability of Show hint and Show solution. */
function renderExerciseActions(): void {
  const exercise = currentExercise;
  const files = currentExerciseFiles;
  if (!exercise || !files) {
    return;
  }
  const total = files.hints.length;
  const shown = Math.min(hintsShown(exercise), total);
  hintButton.hidden = total === 0;
  hintButton.disabled = shown >= total;
  hintButton.textContent = shown >= total ? "No more hints" : `Show hint (${shown + 1} of ${total})`;
  hintButton.title = "Shows the next hint, one at a time";

  const unlocked = solutionUnlocked(exercise);
  solutionButton.disabled = !unlocked;
  if (unlocked) {
    solutionButton.textContent = solutionShown ? "Hide solution" : "Show solution";
    solutionButton.title = "";
  } else {
    const runs = Math.min(runsOf(exercise), RUNS_BEFORE_SOLUTION);
    solutionButton.textContent = `Show solution (${runs} of ${RUNS_BEFORE_SOLUTION} runs)`;
    solutionButton.title = `The solution unlocks after ${RUNS_BEFORE_SOLUTION} runs of the tests, or when the exercise is solved`;
  }
}

function showHint(): void {
  const exercise = currentExercise;
  const files = currentExerciseFiles;
  if (!exercise || !files) {
    return;
  }
  const shown = hintsShown(exercise);
  if (shown < files.hints.length) {
    recordHint(exercise, shown + 1);
  }
  renderHints();
  renderExerciseActions();
}

async function toggleSolution(): Promise<void> {
  const exercise = currentExercise;
  if (!exercise || !solutionUnlocked(exercise)) {
    return;
  }
  if (solutionShown) {
    solutionShown = false;
    solutionSection.hidden = true;
    renderExerciseActions();
    return;
  }
  try {
    const text = await loadSolution(exercise);
    if (currentExercise !== exercise) {
      return;
    }
    solutionCode.textContent = text.replace(/\n$/, "");
    // Colored like the editor; the plain text stays if the coloring is not available.
    monaco.editor.colorize(text.replace(/\n$/, ""), LANGUAGE_ID, { tabSize: 2 }).then(
      (html) => {
        if (currentExercise === exercise && solutionShown) {
          // The editor's own coloring of source text it escaped.
          solutionCode.innerHTML = html;
        }
      },
      () => undefined,
    );
    solutionShown = true;
    solutionSection.hidden = false;
    solutionSection.scrollIntoView({ block: "nearest" });
    renderExerciseActions();
  } catch (error) {
    showTests("error", block("output-text", `Could not load the solution: ${String(error)}`));
  }
}

function showTests(state: ConsoleState, ...content: (Node | string)[]): void {
  consoleStatus.textContent = STATE_LABELS[state];
  consoleStatus.dataset.state = state;
  testsView.replaceChildren(...content);
}

/** Runs the tests of the open exercise on the current text of the person's file. */
async function runExerciseTests(): Promise<void> {
  const exercise = currentExercise;
  const files = currentExerciseFiles;
  if (!exercise || !files || running) {
    return;
  }
  setRunning(true);
  showView("tests");
  showTests("running", span("output-note", `Running the tests (stopped after ${TIME_LIMIT_MS / 1000} s)...`));
  try {
    const example = exampleOf(exercise, files);
    const file = example.files[0] as SourceFile;
    // The test file is added here, to the project that is run; it is never an editor file.
    const result = await runner.runTests({
      entry: testsPath(exercise),
      files: [
        { name: file.name, content: modelFor(example, file).getValue() },
        { name: testsPath(exercise), content: files.tests },
      ],
    });
    if (currentExercise === exercise) {
      showTestResult(result, exercise);
    } else if (result.status !== "unavailable") {
      recordRun(exercise, false);
    }
  } catch (error) {
    showTests("error", block("output-text", `unexpected playground failure: ${String(error)}`));
  } finally {
    setRunning(false);
  }
}

/** Shows a test run in the Tests tab; for an exercise, it also records the run and offers the next step. */
function showTestResult(result: TestRunResult, exercise?: Exercise): void {
  const record = (passed: boolean): void => {
    if (exercise) {
      recordRun(exercise, passed);
    }
  };
  switch (result.status) {
    case "ok": {
      const report = renderReport(result.cases);
      record(report.summary.allPassed);
      const status: ConsoleState = report.summary.allPassed ? "ok" : "error";
      const content: Node[] = [...report.nodes];
      if (exercise && report.summary.allPassed) {
        content.push(successBox(exercise));
      }
      showTests(status, ...content);
      consoleStatus.textContent = report.summary.allPassed ? "all tests passed" : "tests failed";
      break;
    }
    case "compileError":
      record(false);
      showTests(
        "error",
        span(
          "output-note",
          `The tests did not run: ${exercise ? "your code" : "the example"} does not compile yet.`,
        ),
        ...result.diagnostics.map(compileErrorView),
        span("output-note", "Click a location to jump to it."),
      );
      break;
    case "invalid":
    case "timeout":
      record(false);
      showTests("error", block("output-diagnostic output-fatal", result.message));
      break;
    case "unavailable":
      showTests("unavailable", block("output-text", result.message));
      return;
  }
  if (exercise) {
    renderExerciseActions();
    renderExerciseList();
  }
}

/** The message shown when every test passes, with the way to the next exercise. */
function successBox(exercise: Exercise): HTMLElement {
  const next = nextExercise(exercise);
  const box = block("test-success");
  box.append(block("test-success-title", "All the tests passed. Well done!"));
  if (next) {
    const button = document.createElement("button");
    button.type = "button";
    button.className = "button primary";
    button.textContent = "Next exercise";
    button.addEventListener("click", () => void openExercise(next, false));
    box.append(button);
  } else {
    box.append(block("output-note", "That was the last exercise."));
  }
  return box;
}

/** The list of exercises: one flat sequence, with number, title, difficulty and a solved mark. */
function renderExerciseList(): void {
  exerciseList.replaceChildren(
    ...EXERCISES.map((exercise) => {
      const item = document.createElement("li");
      const link = document.createElement("a");
      link.className = "exercise-link";
      link.href = exerciseHref(exercise);
      link.dataset.exercise = exercise.id;
      if (currentExercise === exercise || (currentExercise === undefined && lastExercise === exercise)) {
        link.setAttribute("aria-current", "page");
      }
      const solved = isSolved(exercise);
      link.append(
        span("exercise-number", String(exercise.number)),
        span("exercise-title", exercise.title),
        span(`exercise-difficulty ${exercise.difficulty}`, difficultyLabel(exercise.difficulty)),
        span(solved ? "exercise-solved" : "exercise-unsolved", solved ? "✓" : ""),
      );
      if (solved) {
        link.title = "Solved";
        link.querySelector(".exercise-solved")?.setAttribute("aria-label", "solved");
      }
      link.addEventListener("click", (event) => {
        const modified = event.metaKey || event.ctrlKey || event.shiftKey || event.altKey;
        if (event.button !== 0 || modified) {
          return;
        }
        event.preventDefault();
        if (currentExercise !== exercise) {
          void openExercise(exercise, false);
        }
      });
      item.append(link);
      return item;
    }),
  );
}

/** Highlights the open exercise in the list as soon as it is chosen, before it has loaded. */
function markCurrentExercise(exercise: Exercise): void {
  for (const link of exerciseList.querySelectorAll<HTMLAnchorElement>(".exercise-link")) {
    if (link.dataset.exercise === exercise.id) {
      link.setAttribute("aria-current", "page");
      link.scrollIntoView({ block: "nearest" });
    } else {
      link.removeAttribute("aria-current");
    }
  }
}

// ---------------------------------------------------------------------------------------------
// Storage housekeeping

/**
 * Removes saved edits of files that no longer exist (examples renamed or removed, such as the
 * flat examples of earlier versions), so they do not stay in localStorage forever.
 */
function removeStaleEdits(): void {
  const known = new Set([
    ...EXAMPLES.flatMap((example) => example.files.map((file) => storageKey(example, file))),
    ...EXERCISES.map((exercise) => exerciseStorageKey(exercise)),
  ]);
  for (const key of storageKeys()) {
    if (key.startsWith(`${STORAGE_PREFIX}:`) && !known.has(key)) {
      removeItem(key);
    }
  }
}

// ---------------------------------------------------------------------------------------------
// Wiring

renderTree();
renderExerciseList();
exampleTree.addEventListener("keydown", onTreeKeydown);
tabExamples.addEventListener("click", showExamples);
tabExercises.addEventListener("click", () => showExercises());
hintButton.addEventListener("click", showHint);
solutionButton.addEventListener("click", () => void toggleSolution());
runButton.addEventListener("click", () => void run());
runTestsButton.addEventListener("click", () => void runExampleTests());
formatButton.addEventListener("click", formatCurrentFile);
resetButton.addEventListener("click", resetExample);
statusProblems.addEventListener("click", () => showView("problems"));
for (const tab of document.querySelectorAll<HTMLElement>(".console-tab")) {
  tab.addEventListener("click", () => showView(tab.dataset.view as View));
}
editor.addCommand(monaco.KeyMod.CtrlCmd | monaco.KeyCode.Enter, () => void run());
editor.addCommand(
  monaco.KeyMod.CtrlCmd | monaco.KeyMod.Shift | monaco.KeyCode.Enter,
  () => void runExampleTests(),
);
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
lastExample = currentExample;
// `?exercise=<id>` opens an exercise in the Exercises tab; an unknown id opens the list's first.
const requestedExercise = new URLSearchParams(window.location.search).get("exercise");
if (requestedExercise !== null) {
  showExercises(EXERCISES.find((exercise) => exercise.id === requestedExercise));
} else {
  openExample(currentExample);
}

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
