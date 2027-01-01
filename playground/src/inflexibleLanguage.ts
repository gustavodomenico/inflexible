import * as monaco from "./monaco";

export const LANGUAGE_ID = "inflexible";
export const THEME_ID = "inflexible-dark";

const KEYWORDS = ["fn", "pub", "type", "let", "match", "import", "and", "or", "not"];

// Standard library v1 (docs/SPEC.md, section 13). Used for completion only. Every stdlib module
// is always available, with no `import` (decision 0028). `functions` take no receiver and are
// called with the prefix (`list::range(1, 4)`); `methods` take the module's type first and are
// called on a value (`xs.map(f)`, decision 0015). Both can be passed as values with the prefix
// (`int::toString`).
interface StdlibModule {
  readonly functions: readonly string[];
  readonly methods: readonly string[];
  readonly constants?: readonly string[];
}

const STDLIB: Record<string, StdlibModule> = {
  int: {
    functions: [],
    methods: ["toString", "toFloat", "absolute", "min", "max", "power", "compare"],
  },
  float: {
    functions: [],
    constants: ["pi"],
    methods: [
      "toString",
      "truncate",
      "round",
      "floor",
      "ceiling",
      "absolute",
      "min",
      "max",
      "squareRoot",
      "compare",
    ],
  },
  string: {
    functions: [],
    methods: [
      "length",
      "isEmpty",
      "has",
      "hasPrefix",
      "hasSuffix",
      "graphemes",
      "at",
      "slice",
      "split",
      "trim",
      "uppercase",
      "lowercase",
      "replace",
      "padStart",
      "padEnd",
      "toInt",
      "toFloat",
      "compare",
    ],
  },
  list: {
    functions: ["range"],
    methods: [
      "length",
      "isEmpty",
      "has",
      "at",
      "update",
      "slice",
      "append",
      "flatten",
      "reverse",
      "join",
      "each",
      "map",
      "filter",
      "find",
      "fold",
      "sort",
      "zip",
      "indexed",
      "takeWhile",
      "dropWhile",
    ],
  },
  option: { functions: [], methods: ["map", "withDefault", "toResult"] },
  result: { functions: [], methods: ["map", "mapError", "toOption"] },
  // `Order`, `Entry`, `Pair` and `Weekday` have `pub` constructors (decision 0029): values are
  // built with the prefix, `order::Less`, `entry::Entry(key: k, value: v)`,
  // `pair::Pair(first: a, second: b)`.
  order: { functions: [], methods: [] },
  entry: { functions: [], methods: [] },
  pair: { functions: [], methods: [] },
  dict: {
    functions: ["empty", "fromList"],
    methods: ["toList", "get", "has", "insert", "remove", "keys", "values", "length", "isEmpty"],
  },
  set: {
    functions: ["empty", "fromList"],
    methods: [
      "toList",
      "has",
      "insert",
      "remove",
      "union",
      "intersection",
      "difference",
      "length",
      "isEmpty",
    ],
  },
  instant: {
    functions: ["fromString"],
    methods: ["toString", "add", "until", "toDate", "toTime", "compare"],
  },
  date: {
    functions: ["new", "fromString"],
    methods: ["toString", "addDays", "addMonths", "daysUntil", "weekday", "at", "compare"],
  },
  time: { functions: ["new", "fromString"], methods: ["toString", "compare"] },
  duration: {
    functions: ["milliseconds", "seconds", "minutes", "hours"],
    methods: ["toString", "add", "compare"],
  },
  zone: { functions: ["fromString"], methods: [], constants: ["utc"] },
  weekday: { functions: [], methods: ["toString"] },
  // The capabilities (decisions 0027, 0029, 0030 and 0031): methods of `Console`, `Files`, `Env`,
  // `Clock`, `Random`, `Process` and `Net`, which are prelude types. `main` asks for the ones it
  // uses as parameters, in that order: `pub fn main(console: Console, clock: Clock) -> Unit`;
  // there is no free function.
  console: { functions: [], methods: ["print", "printError", "readLine"] },
  files: { functions: [], methods: ["read", "write"] },
  env: { functions: [], methods: ["args", "variable"] },
  clock: { functions: [], methods: ["now", "zone"] },
  random: { functions: [], methods: ["int", "float"] },
  process: { functions: [], methods: ["setExitCode", "run"] },
  // `ProcessOutput` (what `process.run` returns) has a `pub` constructor:
  // `processOutput::ProcessOutput(exitCode: 0, standardOutput: "", standardError: "")`.
  processOutput: { functions: [], methods: [] },
  net: { functions: [], methods: ["send"] },
  // What `net.send` sends and returns (decision 0031), with `pub` constructors:
  // `httpRequest::HttpRequest(method: httpMethod::Get, url: "https://...", headers: [], body: "")`
  // and `httpResponse::HttpResponse(status: 200, headers: [], body: "")`.
  httpMethod: { functions: [], methods: [] },
  httpRequest: { functions: [], methods: [] },
  httpResponse: { functions: [], methods: [] },
  json: {
    functions: ["parse", "serialize"],
    methods: ["decode", "field", "at", "toInt", "toFloat", "toString", "toBool", "toList"],
  },
  // Regular expressions (decision 0036): `regex::pattern("...")` takes a string literal that the
  // compiler checks and returns a `Regex`; the methods are called on it, `re.find(text)`.
  // `RegexMatch` has a `pub` constructor:
  // `regexMatch::RegexMatch(text: "a", start: 0, end: 1, groups: [])`.
  regex: { functions: ["pattern"], methods: ["find", "findAll", "replace", "split"] },
  regexMatch: { functions: [], methods: [] },
  resource: {
    functions: ["load"],
    methods: ["decode", "field", "at", "toInt", "toFloat", "toString", "toBool", "toList"],
  },
  test: {
    functions: [
      "equal",
      "console",
      "files",
      "env",
      "clock",
      "random",
      "process",
      "net",
      "output",
      "errorOutput",
      "exitCode",
    ],
    methods: [],
  },
};

/** Every stdlib method name, with the modules that define it (for `value.` completion). */
const METHODS: ReadonlyMap<string, readonly string[]> = (() => {
  const methods = new Map<string, string[]>();
  for (const [module, { methods: names }] of Object.entries(STDLIB)) {
    for (const name of names) {
      methods.set(name, [...(methods.get(name) ?? []), module]);
    }
  }
  return methods;
})();

const PRELUDE = [
  "Int",
  "Float",
  "Bool",
  "String",
  "List",
  "Option",
  "Result",
  "Unit",
  "Console",
  "Files",
  "Env",
  "Clock",
  "Random",
  "Process",
  "Net",
];
const PRELUDE_CONSTRUCTORS = ["True", "False", "Some", "None", "Ok", "Err", "Unit"];

const languageConfiguration: monaco.languages.LanguageConfiguration = {
  comments: { lineComment: "//" },
  brackets: [
    ["{", "}"],
    ["[", "]"],
    ["(", ")"],
  ],
  autoClosingPairs: [
    { open: "{", close: "}" },
    { open: "[", close: "]" },
    { open: "(", close: ")" },
    { open: '"', close: '"', notIn: ["string"] },
  ],
  surroundingPairs: [
    { open: "{", close: "}" },
    { open: "[", close: "]" },
    { open: "(", close: ")" },
    { open: '"', close: '"' },
  ],
  indentationRules: {
    increaseIndentPattern: /[{[(]\s*$/,
    decreaseIndentPattern: /^\s*[}\])]/,
  },
};

const tokenizer: monaco.languages.IMonarchLanguage = {
  defaultToken: "invalid",
  keywords: KEYWORDS,
  tokenizer: {
    root: [
      [/\/\/.*$/, "comment"],
      [/"/, { token: "string.quote", next: "@string" }],

      // `import geometry::shape`: the whole path is a module name
      [/(import)(\s+)([a-z][a-zA-Z0-9]*(?:::[a-z][a-zA-Z0-9]*)*)/, ["keyword", "white", "namespace"]],

      // module qualifier: `list::`, `user::`
      [/[a-z][a-zA-Z0-9]*(?=::)/, "namespace"],
      [/::/, "delimiter.module"],

      // types and constructors
      [/[A-Z][a-zA-Z0-9]*/, "type.identifier"],

      // function names (declaration or call)
      [/[a-z][a-zA-Z0-9]*(?=\s*\()/, { cases: { "@keywords": "keyword", "@default": "function" } }],
      [/[a-z][a-zA-Z0-9]*/, { cases: { "@keywords": "keyword", "@default": "identifier" } }],
      [/_/, "keyword.wildcard"],

      // numbers (canonical forms are checked by the compiler, not here)
      [/\d[\d_]*\.\d+/, "number.float"],
      [/\d[\d_]*/, "number"],

      [/->|\.\.|==|!=|<=|>=|[<>+\-*/%=?]/, "operator"],
      [/[{}()[\]]/, "@brackets"],
      [/[,:.]/, "delimiter"],
      [/[ \t\r\n]+/, "white"],
    ],
    string: [
      [/[^\\"{]+/, "string"],
      [/\\[nt"\\{]/, "string.escape"],
      [/\\./, "string.escape.invalid"],
      [/\{/, { token: "delimiter.interpolation", next: "@interpolation" }],
      [/"/, { token: "string.quote", next: "@pop" }],
    ],
    interpolation: [
      [/\}/, { token: "delimiter.interpolation", next: "@pop" }],
      { include: "root" },
    ],
  },
};

const theme: monaco.editor.IStandaloneThemeData = {
  base: "vs-dark",
  inherit: true,
  rules: [
    { token: "comment", foreground: "6b7a8f", fontStyle: "italic" },
    { token: "keyword", foreground: "c792ea", fontStyle: "bold" },
    { token: "keyword.wildcard", foreground: "c792ea" },
    { token: "namespace", foreground: "82aaff" },
    { token: "delimiter.module", foreground: "82aaff" },
    { token: "type.identifier", foreground: "ffcb6b" },
    { token: "function", foreground: "39d98a" },
    { token: "identifier", foreground: "e6edf3" },
    { token: "number", foreground: "f78c6c" },
    { token: "number.float", foreground: "f78c6c" },
    { token: "string", foreground: "c3e88d" },
    { token: "string.quote", foreground: "c3e88d" },
    { token: "string.escape", foreground: "89ddff" },
    { token: "string.escape.invalid", foreground: "ff5370", fontStyle: "underline" },
    { token: "delimiter.interpolation", foreground: "89ddff", fontStyle: "bold" },
    { token: "operator", foreground: "89ddff" },
    { token: "delimiter", foreground: "a6b3c4" },
    { token: "invalid", foreground: "ff5370" },
  ],
  colors: {
    "editor.background": "#0e141e",
    "editor.lineHighlightBackground": "#162030",
    "editorLineNumber.foreground": "#3d4b5f",
    "editorLineNumber.activeForeground": "#a6b3c4",
    "editorRuler.foreground": "#2a3a50",
    "editorIndentGuide.background1": "#1c2737",
    "editor.selectionBackground": "#264f78",
  },
};

function completionItems(
  model: monaco.editor.ITextModel,
  position: monaco.Position,
): monaco.languages.CompletionItem[] {
  const word = model.getWordUntilPosition(position);
  const range = new monaco.Range(
    position.lineNumber,
    word.startColumn,
    position.lineNumber,
    word.endColumn,
  );
  const before = model
    .getLineContent(position.lineNumber)
    .slice(0, word.startColumn - 1);
  const qualifier = /([a-z][a-zA-Z0-9]*)::$/.exec(before);
  const Kind = monaco.languages.CompletionItemKind;

  if (qualifier) {
    const module = STDLIB[qualifier[1] ?? ""];
    if (!module) {
      return [];
    }
    return [
      ...module.functions.map((name) => ({
        label: name,
        kind: Kind.Function,
        insertText: name,
        range,
      })),
      ...(module.constants ?? []).map((name) => ({
        label: name,
        kind: Kind.Constant,
        insertText: name,
        range,
      })),
      ...module.methods.map((name) => ({
        label: name,
        kind: Kind.Method,
        insertText: name,
        detail: `method: call it as value.${name}(...)`,
        range,
      })),
    ];
  }

  // `value.`: the receiver's type is not known yet, so offer every method.
  if (/[\w)\]"]\.$/.test(before)) {
    return [...METHODS].map(([name, modules]) => ({
      label: name,
      kind: Kind.Method,
      insertText: name,
      detail: modules.join(", "),
      range,
    }));
  }

  return [
    ...KEYWORDS.map((label) => ({ label, kind: Kind.Keyword, insertText: label, range })),
    ...Object.keys(STDLIB).map((label) => ({
      label,
      kind: Kind.Module,
      insertText: label,
      detail: "stdlib module (no import needed)",
      range,
    })),
    ...PRELUDE.map((label) => ({ label, kind: Kind.Class, insertText: label, range })),
    ...PRELUDE_CONSTRUCTORS.map((label) => ({
      label,
      kind: Kind.EnumMember,
      insertText: label,
      range,
    })),
  ];
}

export function registerInflexible(): void {
  monaco.languages.register({ id: LANGUAGE_ID, extensions: [".ifx"], aliases: ["Inflexible"] });
  monaco.languages.setLanguageConfiguration(LANGUAGE_ID, languageConfiguration);
  monaco.languages.setMonarchTokensProvider(LANGUAGE_ID, tokenizer);
  monaco.languages.registerCompletionItemProvider(LANGUAGE_ID, {
    triggerCharacters: [":", "."],
    provideCompletionItems: (model, position) => ({
      suggestions: completionItems(model, position),
    }),
  });
  monaco.editor.defineTheme(THEME_ID, theme);
}
