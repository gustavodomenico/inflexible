// Runs inflexible programs in a Web Worker (runWorker.ts) with the interpreter compiled to
// WebAssembly, so a program that never ends cannot freeze the page.

import RunWorker from "./runWorker?worker";
import { isRecord, parseDiagnostic, type Diagnostic as SourceDiagnostic } from "./checker";
import type { SourceFile } from "./examples";

/** A checker diagnostic together with the file it belongs to. */
export interface Diagnostic extends SourceDiagnostic {
  readonly file: string;
}

/** A range of a file. 1-based; columns are UTF-16 code units; the end is exclusive. */
export interface Location {
  readonly file: string;
  readonly startLine: number;
  readonly startColumn: number;
  readonly endLine: number;
  readonly endColumn: number;
}

/** A line the program printed; `error` when it was printed with `console.printError`. */
export interface OutputLine {
  readonly text: string;
  readonly error: boolean;
}

/**
 * A line of a stack trace (decision 0030): `text`, then " at " and the location when there is
 * one, then `after` (", repeated 12 times", or empty).
 */
export interface TraceLine {
  readonly text: string;
  readonly location: Location | null;
  readonly after: string;
}

export type RunResult =
  | {
      readonly status: "ok";
      /** Standard output and standard error together, in the order printed. */
      readonly output: readonly OutputLine[];
      /** The last code given to `process.setExitCode`, 0 if none. */
      readonly exitCode: number;
    }
  | { readonly status: "compileError"; readonly diagnostics: readonly Diagnostic[] }
  | {
      readonly status: "fatalError";
      readonly output: readonly OutputLine[];
      readonly message: string;
      /** An error the compiler is meant to prevent: if it happens, it is a bug in inflexible. */
      readonly internal: boolean;
      readonly location: Location | null;
      /** The calls that led to the error, innermost first; empty when it happened in `main`. */
      readonly trace: readonly TraceLine[];
    }
  | { readonly status: "timeout"; readonly message: string }
  | { readonly status: "unavailable"; readonly message: string };

export interface RunRequest {
  /** Path of the file whose `main` runs, relative to the project root (`main.ifx`). */
  readonly entry: string;
  /** Every file of the project, named by root-relative path (`user.ifx`, `tests/userTest.ifx`). */
  readonly files: readonly SourceFile[];
}

/** The outcome of one test of a test run (the `TestCase` of the WebAssembly module). */
export interface TestCase {
  /** The test function, such as `twentyOne`. Cases come in the order of the test file. */
  readonly name: string;
  /** The name starts with `hidden`: the exercises show these cases as a count. */
  readonly hidden: boolean;
  /** The comment above the test: what it calls, such as `double(21)`. */
  readonly call: string | null;
  readonly passed: boolean;
  /** For a failed `test::equal`: the value expected and the value found, as the language writes them. */
  readonly expected: string | null;
  readonly actual: string | null;
  /** For any other failure: the message of the test, or the fatal error. */
  readonly message: string | null;
}

export type TestRunResult =
  | { readonly status: "ok"; readonly cases: readonly TestCase[] }
  | { readonly status: "compileError"; readonly diagnostics: readonly Diagnostic[] }
  | { readonly status: "invalid"; readonly message: string }
  | { readonly status: "timeout"; readonly message: string }
  | { readonly status: "unavailable"; readonly message: string };

/** Executes inflexible programs. */
export interface Runner {
  run(request: RunRequest): Promise<RunResult>;
  /**
   * Runs the tests of the test file `entry` (a path such as `tests/doublingTest.ifx`), each with
   * a step limit, so that a loop that never ends fails its test instead of using the whole time
   * limit.
   */
  runTests(request: RunRequest): Promise<TestRunResult>;
  /**
   * Runs every public function of every file under `tests/` of the project `files`, as
   * `inflexible test` does, with the same step limit. Used for the examples, which have no
   * hidden cases.
   */
  runProjectTests(files: readonly SourceFile[]): Promise<TestRunResult>;
}

/** Message from the main thread to the worker. */
export interface WorkerRequest {
  readonly id: number;
  /**
   * `run` runs `main` of `entry`; `tests` runs the tests of the test file `entry`;
   * `projectTests` runs the tests of every file under `tests/` and ignores `entry`.
   */
  readonly operation: "run" | "tests" | "projectTests";
  readonly files: readonly { readonly name: string; readonly source: string }[];
  readonly entry: string;
  /**
   * Starts the random numbers of a `run` (the `Random` capability, decision 0030): a whole
   * number below 2^53, drawn with `crypto.getRandomValues` for each run. Tests ignore it: they
   * build their own fake `Random` with `test::random` (decision 0032).
   */
  readonly seed: number;
}

/** A new seed for a run: 53 random bits, so it is exact as a JavaScript number. */
function newSeed(): number {
  const [high = 0, low = 0] = crypto.getRandomValues(new Uint32Array(2));
  return (high & 0x1fffff) * 2 ** 32 + low;
}

/** Message from the worker to the main thread. */
export type WorkerResponse =
  | { readonly id: number; readonly kind: "result"; readonly json: string }
  | { readonly id: number; readonly kind: "crash"; readonly message: string }
  | { readonly id: number; readonly kind: "unavailable"; readonly message: string };

/** How long a program may run before its worker is terminated. */
export const TIME_LIMIT_MS = 5000;

class WorkerRunner implements Runner {
  private worker: Worker | undefined = startWorker();
  private nextId = 0;

  run(request: RunRequest): Promise<RunResult> {
    return this.call("run", request, parseRunResult, crashed);
  }

  runTests(request: RunRequest): Promise<TestRunResult> {
    return this.call("tests", request, parseTestRunResult, testsCrashed);
  }

  runProjectTests(files: readonly SourceFile[]): Promise<TestRunResult> {
    return this.call("projectTests", { entry: "", files }, parseTestRunResult, testsCrashed);
  }

  /**
   * Sends `request` to the worker and waits for its answer, which `parse` reads. A program that
   * runs past the time limit stops the worker and is replaced by a new one.
   */
  private call<T extends { readonly status: string }>(
    operation: WorkerRequest["operation"],
    request: RunRequest,
    parse: (json: string) => T,
    crash: (reason: string) => T,
  ): Promise<T | { readonly status: "timeout" | "unavailable"; readonly message: string }> {
    this.worker ??= startWorker();
    const worker = this.worker;
    if (!worker) {
      return Promise.resolve({
        status: "unavailable",
        message: "Could not start the interpreter: this browser did not allow a Web Worker.",
      });
    }
    const id = ++this.nextId;
    return new Promise((resolve) => {
      const finish = (
        result: T | { readonly status: "timeout" | "unavailable"; readonly message: string },
        restart: boolean,
      ): void => {
        window.clearTimeout(timer);
        worker.removeEventListener("message", onMessage);
        worker.removeEventListener("error", onError);
        if (restart) {
          this.restart(worker);
        }
        resolve(result);
      };
      const onMessage = (event: MessageEvent<WorkerResponse>): void => {
        const response = event.data;
        if (response.id !== id) {
          return;
        }
        switch (response.kind) {
          case "result": {
            let result: T;
            try {
              result = parse(response.json);
            } catch (error) {
              result = crash(error instanceof Error ? error.message : String(error));
            }
            finish(result, false);
            break;
          }
          case "crash":
            finish(crash(response.message), true);
            break;
          case "unavailable":
            // The worker keeps its failed load forever: a new one tries again on the next run
            // (the failure may have been the network).
            finish({ status: "unavailable", message: response.message }, true);
            break;
        }
      };
      const onError = (event: ErrorEvent): void => {
        event.preventDefault();
        finish(crash(event.message || "the worker failed to start"), true);
      };
      const timer = window.setTimeout(() => {
        finish(
          {
            status: "timeout",
            message: `The program took too long and was stopped (${TIME_LIMIT_MS / 1000} s limit).`,
          },
          true,
        );
      }, TIME_LIMIT_MS);

      worker.addEventListener("message", onMessage);
      worker.addEventListener("error", onError);
      const message: WorkerRequest = {
        id,
        operation,
        entry: request.entry,
        files: request.files.map((file) => ({ name: file.name, source: file.content })),
        seed: newSeed(),
      };
      worker.postMessage(message);
    });
  }

  /** Replaces a stopped or broken worker with a fresh one, which starts loading right away. */
  private restart(worker: Worker): void {
    worker.terminate();
    if (this.worker === worker) {
      this.worker = startWorker();
    }
  }
}

/** A new run worker, or `undefined` when the browser refuses to create one (such as a CSP). */
function startWorker(): Worker | undefined {
  try {
    return new RunWorker();
  } catch (error) {
    console.error(error);
    return undefined;
  }
}

function crashed(reason: string): RunResult {
  // The interpreter keeps its frames on the heap and stops deep recursion itself ("stack
  // overflow"), with a callback limit chosen to fit in a worker's stack; this is the safety net
  // if the engine runs out of stack anyway (comparing or printing a very deeply nested value).
  const outOfStack = /call stack|too much recursion/i.test(reason);
  return {
    status: "fatalError",
    output: [],
    message: outOfStack
      ? "stack overflow (the browser ran out of stack; the program's output was lost)"
      : `the interpreter crashed (${reason})`,
    internal: false,
    location: null,
    trace: [],
  };
}

function testsCrashed(reason: string): TestRunResult {
  const result = crashed(reason);
  return { status: "invalid", message: result.status === "fatalError" ? result.message : reason };
}

function parseRunResult(json: string): RunResult {
  const value: unknown = JSON.parse(json);
  if (!isRecord(value)) {
    throw new Error("malformed run result: expected an object");
  }
  switch (value.status) {
    case "ok": {
      const exitCode = value.exitCode;
      if (typeof exitCode !== "number" || !Number.isInteger(exitCode) || exitCode < 0 || exitCode > 255) {
        throw new Error("malformed run result: `exitCode` must be a whole number from 0 to 255");
      }
      return { status: "ok", output: parseOutput(value.output), exitCode };
    }
    case "compileError": {
      if (!Array.isArray(value.diagnostics)) {
        throw new Error("malformed run result: missing `diagnostics` array");
      }
      return {
        status: "compileError",
        diagnostics: value.diagnostics.map((item: unknown) => {
          if (!isRecord(item)) {
            throw new Error("malformed run result: expected a diagnostic object");
          }
          return { ...parseDiagnostic(item), file: stringField(item, "file") };
        }),
      };
    }
    case "fatalError":
      return {
        status: "fatalError",
        output: parseOutput(value.output),
        message: stringField(value, "message"),
        internal: value.internal === true,
        location: parseLocation(value.location),
        trace: parseTrace(value.trace),
      };
    default:
      throw new Error(`malformed run result: unknown status ${JSON.stringify(value.status)}`);
  }
}

function parseOutput(value: unknown): OutputLine[] {
  if (!Array.isArray(value)) {
    throw new Error("malformed run result: `output` must be an array");
  }
  return value.map((line: unknown) => {
    if (!isRecord(line)) {
      throw new Error("malformed run result: expected an output line object");
    }
    return { text: stringField(line, "text"), error: line.error === true };
  });
}

function parseTrace(value: unknown): TraceLine[] {
  if (value === undefined) {
    return [];
  }
  if (!Array.isArray(value)) {
    throw new Error("malformed run result: `trace` must be an array");
  }
  return value.map((line: unknown) => {
    if (!isRecord(line)) {
      throw new Error("malformed run result: expected a trace line object");
    }
    return {
      text: stringField(line, "text"),
      location: parseLocation(line.location),
      after: stringField(line, "after"),
    };
  });
}

function parseLocation(value: unknown): Location | null {
  if (value === null || value === undefined) {
    return null;
  }
  if (!isRecord(value)) {
    throw new Error("malformed run result: `location` must be an object or null");
  }
  const position = (key: string): number => {
    const n = value[key];
    if (typeof n !== "number" || !Number.isInteger(n) || n < 1) {
      throw new Error(`malformed location: \`${key}\` must be a positive integer`);
    }
    return n;
  };
  return {
    file: stringField(value, "file"),
    startLine: position("startLine"),
    startColumn: position("startColumn"),
    endLine: position("endLine"),
    endColumn: position("endColumn"),
  };
}

function parseTestRunResult(json: string): TestRunResult {
  const value: unknown = JSON.parse(json);
  if (!isRecord(value)) {
    throw new Error("malformed test report: expected an object");
  }
  switch (value.status) {
    case "ok": {
      if (!Array.isArray(value.cases)) {
        throw new Error("malformed test report: missing `cases` array");
      }
      return { status: "ok", cases: value.cases.map(parseTestCase) };
    }
    case "compileError": {
      if (!Array.isArray(value.diagnostics)) {
        throw new Error("malformed test report: missing `diagnostics` array");
      }
      return {
        status: "compileError",
        diagnostics: value.diagnostics.map((item: unknown) => {
          if (!isRecord(item)) {
            throw new Error("malformed test report: expected a diagnostic object");
          }
          return { ...parseDiagnostic(item), file: stringField(item, "file") };
        }),
      };
    }
    case "invalid":
      return { status: "invalid", message: stringField(value, "message") };
    default:
      throw new Error(`malformed test report: unknown status ${JSON.stringify(value.status)}`);
  }
}

function parseTestCase(value: unknown): TestCase {
  if (!isRecord(value)) {
    throw new Error("malformed test report: expected a case object");
  }
  const optionalString = (key: string): string | null => {
    const field = value[key];
    if (field === null || field === undefined) {
      return null;
    }
    if (typeof field !== "string") {
      throw new Error(`malformed test report: \`${key}\` must be a string or null`);
    }
    return field;
  };
  return {
    name: stringField(value, "name"),
    hidden: value.hidden === true,
    call: optionalString("call"),
    passed: value.passed === true,
    expected: optionalString("expected"),
    actual: optionalString("actual"),
    message: optionalString("message"),
  };
}

function stringField(value: Record<string, unknown>, key: string): string {
  const field = value[key];
  if (typeof field !== "string") {
    throw new Error(`malformed run result: \`${key}\` must be a string`);
  }
  return field;
}

export function createRunner(): Runner {
  return new WorkerRunner();
}
