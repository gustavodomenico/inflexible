import type { SourceFile } from "./examples";

export interface Diagnostic {
  readonly file: string;
  readonly line: number;
  readonly column: number;
  readonly message: string;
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
 * WebAssembly (a future `inflexible-wasm` crate) with the same request/result shapes.
 */
export interface Runner {
  run(request: RunRequest): Promise<RunResult>;
}

class UnavailableRunner implements Runner {
  run(request: RunRequest): Promise<RunResult> {
    return Promise.resolve({
      status: "unavailable",
      message:
        `The interpreter is not implemented yet, so "${request.entry}" cannot be run.\n` +
        "Once the inflexible-wasm crate exists, this panel will show the program output,\n" +
        "compile errors and fatal errors.",
    });
  }
}

export function createRunner(): Runner {
  return new UnavailableRunner();
}
