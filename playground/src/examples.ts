// The examples live in ../examples, one project folder per example
// (`examples/<category>/<example>/`), shared with the Rust tests and the docs. They are found
// here by glob, so adding an example only takes its folder and an entry in index.json.
import indexJson from "../../examples/index.json";

export interface SourceFile {
  /**
   * Path relative to the example's root, with `/` separators (`main.ifx`, `tests/a.ifx`,
   * `resources/config.yaml`).
   */
  readonly name: string;
  readonly content: string;
}

export interface Example {
  /** `<category>/<example>`: the folder under examples/, used in `?example=` and storage keys. */
  readonly id: string;
  readonly title: string;
  /** HTML shown in the description panel: static, trusted content from description.html. */
  readonly description: string;
  /**
   * What a run of `main` shows, as plain text (not HTML): its stdout (output.txt), then its
   * stderr (errors.txt, if any), then how it ends when that is not a normal end with code 0
   * (exit.txt: `exited with code N`, or the fatal error with its stack trace).
   */
  readonly expectedOutput: string;
  /** Always `main.ifx`, which is also the first of `files`. */
  readonly entry: string;
  readonly files: readonly SourceFile[];
}

export interface Category {
  readonly id: string;
  readonly title: string;
  readonly examples: readonly Example[];
}

/** Shape of examples/index.json; `tsc` rejects an index.json that does not match it. */
interface ExampleIndex {
  readonly categories: readonly {
    readonly id: string;
    readonly title: string;
    readonly examples: readonly { readonly id: string; readonly title: string }[];
  }[];
}

const ENTRY = "main.ifx";
const EXAMPLES_DIR = "../../examples/";

// Eager raw imports: every example is small and the whole set is needed to build the sidebar.
// `**` also matches no folder, so this covers `main.ifx`, other modules and `tests/`.
const sources = import.meta.glob<string>("../../examples/*/*/**/*.ifx", {
  query: "?raw",
  import: "default",
  eager: true,
});
// The YAML files `resource::load` reads (decision 0024): shown and run with the example.
const resources = import.meta.glob<string>("../../examples/*/*/resources/**/*.yaml", {
  query: "?raw",
  import: "default",
  eager: true,
});
const descriptions = import.meta.glob<string>("../../examples/*/*/description.html", {
  query: "?raw",
  import: "default",
  eager: true,
});
// output.txt is stdout, errors.txt stderr and exit.txt how the run ends (decision 0030).
const outputs = import.meta.glob<string>("../../examples/*/*/{output,errors,exit}.txt", {
  query: "?raw",
  import: "default",
  eager: true,
});

/** The expected output of an example: its stdout, stderr and end, in that order. */
function expectedOutputOf(id: string): string {
  return ["output", "errors", "exit"]
    .map((name) => outputs[`${EXAMPLES_DIR}${id}/${name}.txt`] ?? "")
    .join("");
}

/** Whether `name` is a resource (`resources/config.yaml`) rather than an inflexible module. */
export function isResource(name: string): boolean {
  return name.startsWith("resources/");
}

/**
 * The entry first, then the example's own modules, then nested files such as `tests/`, then its
 * resources.
 */
function fileOrder(name: string): number {
  if (isResource(name)) {
    return 3;
  }
  return name === ENTRY ? 0 : name.includes("/") ? 2 : 1;
}

function filesOf(id: string): SourceFile[] {
  const prefix = `${EXAMPLES_DIR}${id}/`;
  const files = Object.entries({ ...sources, ...resources })
    .filter(([path]) => path.startsWith(prefix))
    .map(([path, content]) => ({ name: path.slice(prefix.length), content }));
  files.sort((a, b) => fileOrder(a.name) - fileOrder(b.name) || a.name.localeCompare(b.name));
  if (files[0]?.name !== ENTRY) {
    throw new Error(`examples/${id} has no ${ENTRY}`);
  }
  return files;
}

const index: ExampleIndex = indexJson;

export const CATEGORIES: readonly Category[] = index.categories.map((category) => ({
  id: category.id,
  title: category.title,
  examples: category.examples.map((example) => {
    const id = `${category.id}/${example.id}`;
    return {
      id,
      title: example.title,
      description: descriptions[`${EXAMPLES_DIR}${id}/description.html`] ?? "",
      expectedOutput: expectedOutputOf(id),
      entry: ENTRY,
      files: filesOf(id),
    };
  }),
}));

/** Every example, in sidebar order. */
export const EXAMPLES: readonly Example[] = CATEGORIES.flatMap((category) => category.examples);
