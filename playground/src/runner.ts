import type { Checker, Diagnostic as SourceDiagnostic } from "./checker";
import type { SourceFile } from "./examples";

/** A checker diagnostic together with the file it belongs to. */
export interface Diagnostic extends SourceDiagnostic {
  readonly file: string;
}

export type RunResult =
  | { readonly status: "ok"; readonly output: string }
  | { readonly status: "compileError"; readonly diagnostics: readonly Diagnostic[] }
  | { readonly status: "fatalError"; readonly output: string; readonly message: string }
  | { readonly status: "unavailable"; readonly message: string };

export interface RunRequest {
  readonly entry: string;
  readonly files: readonly SourceFile[];
}

/**
 * Executes inflexible programs. The real implementation will call the interpreter compiled to
 * WebAssembly (the `inflexible-wasm` crate) with the same request/result shapes.
 */
export interface Runner {
  run(request: RunRequest): Promise<RunResult>;
}

/** Checks every file of the request (each one on its own) and collects the diagnostics. */
export function checkFiles(checker: Checker, files: readonly SourceFile[]): Diagnostic[] {
  return files.flatMap((file) =>
    checker.check(file.content).map((diagnostic) => ({ ...diagnostic, file: file.name })),
  );
}

/**
 * Until the interpreter exists (M4), Run only reports compile errors found by the front-end
 * checker; programs without errors get an "unavailable" message.
 */
class CheckOnlyRunner implements Runner {
  constructor(private readonly checker: Promise<Checker>) {}

  async run(request: RunRequest): Promise<RunResult> {
    let checkResult: string;
    try {
      const diagnostics = checkFiles(await this.checker, request.files);
      if (diagnostics.length > 0) {
        return { status: "compileError", diagnostics };
      }
      checkResult = "The program has no syntax errors.";
    } catch (error) {
      checkResult = error instanceof Error ? error.message : String(error);
    }
    return {
      status: "unavailable",
      message:
        `The interpreter is not implemented yet, so "${request.entry}" cannot be run.\n` +
        "Once it is available, this panel will show the program output and fatal errors.\n\n" +
        checkResult,
    };
  }
}

export function createRunner(checker: Promise<Checker>): Runner {
  return new CheckOnlyRunner(checker);
}
