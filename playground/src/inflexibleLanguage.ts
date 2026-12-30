import * as monaco from "./monaco";

export const LANGUAGE_ID = "inflexible";
export const THEME_ID = "inflexible-dark";

const KEYWORDS = ["fn", "pub", "type", "let", "match", "import", "and", "or", "not"];

// Standard library v1 (docs/SPEC.md, section 13). Used for completion only.
const STDLIB: Record<string, string[]> = {
  int: ["toString", "toFloat", "absolute", "min", "max", "power", "compare"],
  float: [
    "pi",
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
  string: [
    "length",
    "isEmpty",
    "has",
    "hasPrefix",
    "hasSuffix",
    "graphemes",
    "at",
    "slice",
    "split",
    "join",
    "trim",
    "uppercase",
    "lowercase",
    "replace",
    "toInt",
    "toFloat",
    "compare",
  ],
  list: [
    "length",
    "isEmpty",
    "has",
    "at",
    "update",
    "slice",
    "append",
    "flatten",
    "reverse",
    "range",
    "each",
    "map",
    "filter",
    "find",
    "fold",
    "sort",
  ],
  option: ["isSome", "map", "withDefault", "toResult"],
  result: ["isOk", "map", "mapError", "withDefault", "toOption"],
  order: [],
  entry: ["new"],
  dict: [
    "empty",
    "fromList",
    "toList",
    "get",
    "has",
    "insert",
    "remove",
    "keys",
    "values",
    "length",
    "isEmpty",
  ],
  set: [
    "empty",
    "fromList",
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
  io: ["print", "readLine"],
  file: ["read", "write"],
  env: ["args", "variable"],
  resource: ["text"],
  test: ["equal"],
};

const PRELUDE = ["Int", "Float", "Bool", "String", "List", "Option", "Result", "Unit"];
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
    const functions = STDLIB[qualifier[1] ?? ""] ?? [];
    return functions.map((name) => ({
      label: name,
      kind: Kind.Function,
      insertText: name,
      range,
    }));
  }

  return [
    ...KEYWORDS.map((label) => ({ label, kind: Kind.Keyword, insertText: label, range })),
    ...Object.keys(STDLIB).map((label) => ({
      label,
      kind: Kind.Module,
      insertText: label,
      detail: "stdlib module",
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
    triggerCharacters: [":"],
    provideCompletionItems: (model, position) => ({
      suggestions: completionItems(model, position),
    }),
  });
  monaco.editor.defineTheme(THEME_ID, theme);
}
