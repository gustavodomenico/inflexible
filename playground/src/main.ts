import "./style.css";
import * as monaco from "./monaco";
import EditorWorker from "monaco-editor/editor/editor.worker?worker";
import { EXAMPLES, type Example, type SourceFile } from "./examples";
import { LANGUAGE_ID, THEME_ID, registerInflexible } from "./inflexibleLanguage";
import { createRunner, type RunResult } from "./runner";

self.MonacoEnvironment = { getWorker: () => new EditorWorker() };

registerInflexible();

const STORAGE_PREFIX = "inflexible-playground";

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
const statusCursor = element<HTMLElement>("status-cursor");
const consoleStatus = element<HTMLElement>("console-status");
const consoleOutput = element<HTMLElement>("console-output");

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

const runner = createRunner();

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
  editor.focus();
}

function openExample(example: Example): void {
  currentExample = example;
  problemTitle.textContent = example.title;
  // Descriptions are static, trusted strings defined in examples.ts.
  problemBody.innerHTML = example.description;
  showConsole("idle", "Click Run (or press Ctrl/Cmd + Enter).");
  openFile(example.files[0] as SourceFile);
}

function resetExample(): void {
  for (const file of currentExample.files) {
    localStorage.removeItem(storageKey(currentExample, file));
    monaco.editor.getModel(modelUri(currentExample, file))?.setValue(file.content);
  }
  showConsole("idle", "Example reset to its original version.");
}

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

function describe(result: RunResult): [ConsoleState, string] {
  switch (result.status) {
    case "ok":
      return ["ok", result.output];
    case "compileError":
      return [
        "error",
        result.diagnostics
          .map((d) => `${d.file}:${d.line}:${d.column}: ${d.message}`)
          .join("\n"),
      ];
    case "fatalError":
      return ["error", `${result.output}\nfatal error: ${result.message}`];
    case "unavailable":
      return ["unavailable", result.message];
  }
}

async function run(): Promise<void> {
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
