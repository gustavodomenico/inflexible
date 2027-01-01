// The exercises live in ../../exercises, one folder per exercise (decision 0025), shared with the
// Rust tests that keep them correct. The list comes from exercises/index.json; each folder's
// files are loaded when the exercise is opened, so the statements, tests and solutions of the
// exercises nobody opens are not downloaded.
import indexJson from "../../exercises/index.json";
import type { SourceFile } from "./examples";
import { readItem, writeItem } from "./storage";

export type Difficulty = "warmUp" | "easy" | "medium" | "hard";

/** The difficulties from the easiest, with the label the list shows. */
export const DIFFICULTIES: readonly { readonly id: Difficulty; readonly label: string }[] = [
  { id: "warmUp", label: "Very easy" },
  { id: "easy", label: "Easy" },
  { id: "medium", label: "Medium" },
  { id: "hard", label: "Hard" },
];

/**
 * An entry of the list. The index also has a topic for each exercise, kept for the repository's
 * own coverage checks; it is deliberately not read here: choosing the tool is part of the
 * exercise (decision 0025), so the interface never shows it.
 */
export interface Exercise {
  /** The folder under exercises/. */
  readonly id: string;
  /** Position in the list, from 1. */
  readonly number: number;
  readonly title: string;
  readonly difficulty: Difficulty;
  /** The module the person's file defines (`doubling`); its file is `<module>.ifx`. */
  readonly module: string;
}

/** What opening an exercise loads. */
export interface ExerciseFiles {
  /** HTML, from statement.html: static, trusted content. */
  readonly statement: string;
  readonly starter: string;
  /** The test file, never shown for editing: it is added to the project when tests run. */
  readonly tests: string;
  /** One HTML fragment for each hint, from hints.html; empty when there are no hints. */
  readonly hints: readonly string[];
}

/** Shape of exercises/index.json; `tsc` rejects an index.json that does not match it. */
interface ExerciseIndex {
  readonly exercises: readonly {
    readonly id: string;
    readonly module: string;
    readonly title: string;
    readonly difficulty: string;
  }[];
}

const index: ExerciseIndex = indexJson;

function difficultyOf(id: string, value: string): Difficulty {
  const known = DIFFICULTIES.find((difficulty) => difficulty.id === value);
  if (!known) {
    throw new Error(`exercises/index.json: unknown difficulty \`${value}\` for ${id}`);
  }
  return known.id;
}

export const EXERCISES: readonly Exercise[] = index.exercises.map((exercise, position) => ({
  id: exercise.id,
  number: position + 1,
  title: exercise.title,
  difficulty: difficultyOf(exercise.id, exercise.difficulty),
  module: exercise.module,
}));

export function difficultyLabel(difficulty: Difficulty): string {
  return DIFFICULTIES.find((known) => known.id === difficulty)?.label ?? difficulty;
}

const EXERCISES_DIR = "../../exercises/";

// Lazy raw imports: each file is its own chunk, fetched on demand.
const loaders = import.meta.glob<string>(
  "../../exercises/*/{statement.html,hints.html,starter.ifx,tests.ifx,solution.ifx}",
  { query: "?raw", import: "default" },
);

async function load(exercise: Exercise, file: string): Promise<string | undefined> {
  const loader = loaders[`${EXERCISES_DIR}${exercise.id}/${file}`];
  return loader ? await loader() : undefined;
}

async function loadRequired(exercise: Exercise, file: string): Promise<string> {
  const text = await load(exercise, file);
  if (text === undefined) {
    throw new Error(`exercises/${exercise.id}/${file} is missing`);
  }
  return text;
}

/** The hints of a hints.html: one per `<li>`. */
function parseHints(html: string): string[] {
  const document = new DOMParser().parseFromString(html, "text/html");
  return [...document.querySelectorAll("li")].map((item) => item.innerHTML.trim());
}

const opened = new Map<string, Promise<ExerciseFiles>>();

/** Loads what the exercise needs to be shown and tested. */
export function openFiles(exercise: Exercise): Promise<ExerciseFiles> {
  let files = opened.get(exercise.id);
  if (!files) {
    files = Promise.all([
      loadRequired(exercise, "statement.html"),
      loadRequired(exercise, "starter.ifx"),
      loadRequired(exercise, "tests.ifx"),
      load(exercise, "hints.html"),
    ]).then(([statement, starter, tests, hints]) => ({
      statement,
      starter,
      tests,
      hints: hints === undefined ? [] : parseHints(hints),
    }));
    // A failed load (the network) can be tried again.
    files.catch(() => opened.delete(exercise.id));
    opened.set(exercise.id, files);
  }
  return files;
}

/** The reference solution; only fetched when the person asks for it. */
export function loadSolution(exercise: Exercise): Promise<string> {
  return loadRequired(exercise, "solution.ifx");
}

/** The file the person edits. */
export function personalFile(exercise: Exercise, starter: string): SourceFile {
  return { name: `${exercise.module}.ifx`, content: starter };
}

/** The path of the test file in the project that is run (tests live in `tests/`, SPEC 12.2). */
export function testsPath(exercise: Exercise): string {
  return `tests/${exercise.module}Test.ifx`;
}

// ---------------------------------------------------------------------------------------------
// Progress

/** Test runs needed before the solution can be shown, if the exercise is not solved first. */
export const RUNS_BEFORE_SOLUTION = 3;

interface ExerciseProgress {
  solved: boolean;
  /** Times the tests were run. */
  runs: number;
  /** Hints shown so far. */
  hints: number;
}

const PROGRESS_KEY = "inflexible-exercises:progress";

function readProgress(): Record<string, ExerciseProgress> {
  try {
    const value: unknown = JSON.parse(readItem(PROGRESS_KEY) ?? "{}");
    if (typeof value !== "object" || value === null) {
      return {};
    }
    const progress: Record<string, ExerciseProgress> = {};
    for (const [id, entry] of Object.entries(value)) {
      const item = entry as Partial<ExerciseProgress> | null;
      progress[id] = {
        solved: item?.solved === true,
        runs: typeof item?.runs === "number" ? item.runs : 0,
        hints: typeof item?.hints === "number" ? item.hints : 0,
      };
    }
    return progress;
  } catch {
    return {};
  }
}

function update(id: string, change: (progress: ExerciseProgress) => void): ExerciseProgress {
  const all = readProgress();
  const progress = all[id] ?? { solved: false, runs: 0, hints: 0 };
  change(progress);
  all[id] = progress;
  writeItem(PROGRESS_KEY, JSON.stringify(all));
  return progress;
}

export function isSolved(exercise: Exercise): boolean {
  return readProgress()[exercise.id]?.solved === true;
}

export function runsOf(exercise: Exercise): number {
  return readProgress()[exercise.id]?.runs ?? 0;
}

export function hintsShown(exercise: Exercise): number {
  return readProgress()[exercise.id]?.hints ?? 0;
}

/** Whether "Show solution" is available: after enough test runs, or once solved. */
export function solutionUnlocked(exercise: Exercise): boolean {
  return isSolved(exercise) || runsOf(exercise) >= RUNS_BEFORE_SOLUTION;
}

export function recordRun(exercise: Exercise, solved: boolean): void {
  update(exercise.id, (progress) => {
    progress.runs += 1;
    progress.solved ||= solved;
  });
}

export function recordHint(exercise: Exercise, shown: number): void {
  update(exercise.id, (progress) => {
    progress.hints = Math.max(progress.hints, shown);
  });
}

/** The exercise after `exercise` in the list, if any. */
export function nextExercise(exercise: Exercise): Exercise | undefined {
  return EXERCISES[exercise.number];
}
