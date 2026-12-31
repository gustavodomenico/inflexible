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

export type RunResult =
  | { readonly status: "ok"; readonly output: string }
  | { readonly status: "compileError"; readonly diagnostics: readonly Diagnostic[] }
  | {
      readonly status: "fatalError";
      readonly output: string;
      readonly message: string;
      /** An error the compiler is meant to prevent: a non-exhaustive `match` until M5c, otherwise a bug. */
      readonly internal: boolean;
      readonly location: Location | null;
    }
  | { readonly status: "timeout"; readonly message: string }
  | { readonly status: "unavailable"; readonly message: string };

export interface RunRequest {
  /** Path of the file whose `main` runs, relative to the project root (`main.ifx`). */
  readonly entry: string;
  /** Every file of the project, named by root-relative path (`user.ifx`, `tests/userTest.ifx`). */
  readonly files: readonly SourceFile[];
}

/** Executes inflexible programs. */
export interface Runner {
  run(request: RunRequest): Promise<RunResult>;
}

/** Message from the main thread to the worker. */
export interface WorkerRequest {
  readonly id: number;
  readonly files: readonly { readonly name: string; readonly source: string }[];
  readonly entry: string;
}

/** Message from the worker to the main thread. */
export type WorkerResponse =
  | { readonly id: number; readonly kind: "result"; readonly json: string }
  | { readonly id: number; readonly kind: "crash"; readonly message: string }
  | { readonly id: number; readonly kind: "unavailable"; readonly message: string };

/** How long a program may run before its worker is terminated. */
export const TIME_LIMIT_MS = 5000;

class WorkerRunner implements Runner {
  private worker: Worker = new RunWorker();
  private nextId = 0;

  run(request: RunRequest): Promise<RunResult> {
    const worker = this.worker;
    const id = ++this.nextId;
    return new Promise((resolve) => {
      const finish = (result: RunResult, restart: boolean): void => {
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
            let result: RunResult;
            try {
              result = parseRunResult(response.json);
            } catch (error) {
              result = crashed(error instanceof Error ? error.message : String(error));
            }
            finish(result, false);
            break;
          }
          case "crash":
            finish(crashed(response.message), true);
            break;
          case "unavailable":
            finish({ status: "unavailable", message: response.message }, false);
            break;
        }
      };
      const onError = (event: ErrorEvent): void => {
        event.preventDefault();
        finish(crashed(event.message || "the worker failed to start"), true);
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
        entry: request.entry,
        files: request.files.map((file) => ({ name: file.name, source: file.content })),
      };
      worker.postMessage(message);
    });
  }

  /** Replaces a stopped or broken worker with a fresh one, which starts loading right away. */
  private restart(worker: Worker): void {
    worker.terminate();
    if (this.worker === worker) {
      this.worker = new RunWorker();
    }
  }
}

function crashed(reason: string): RunResult {
  // The interpreter keeps its frames on the heap and stops deep recursion itself ("stack
  // overflow"), with a callback limit chosen to fit in a worker's stack; this is the safety net
  // if the engine runs out of stack anyway (comparing or printing a very deeply nested value).
  const outOfStack = /call stack|too much recursion/i.test(reason);
  return {
    status: "fatalError",
    output: "",
    message: outOfStack
      ? "stack overflow (the browser ran out of stack; the program's output was lost)"
      : `the interpreter crashed (${reason})`,
    internal: false,
    location: null,
  };
}

function parseRunResult(json: string): RunResult {
  const value: unknown = JSON.parse(json);
  if (!isRecord(value)) {
    throw new Error("malformed run result: expected an object");
  }
  switch (value.status) {
    case "ok":
      return { status: "ok", output: stringField(value, "output") };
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
        output: stringField(value, "output"),
        message: stringField(value, "message"),
        internal: value.internal === true,
        location: parseLocation(value.location),
      };
    default:
      throw new Error(`malformed run result: unknown status ${JSON.stringify(value.status)}`);
  }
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
