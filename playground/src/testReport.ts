// The report of a test run (decision 0025), as DOM: a counter, one line for each visible case
// and, for the hidden cases, a count. A hidden case that fails is shown in full, because seeing
// what was missed is how the person learns.

import type { TestCase } from "./runner";

export interface Summary {
  readonly total: number;
  readonly passed: number;
  readonly allPassed: boolean;
}

export function summarize(cases: readonly TestCase[]): Summary {
  const passed = cases.filter((testCase) => testCase.passed).length;
  return { total: cases.length, passed, allPassed: cases.length > 0 && passed === cases.length };
}

/** A test name as words: `twentyOne` is "twenty one". */
export function humanize(name: string): string {
  return name.replace(/([a-z0-9])([A-Z])/g, "$1 $2").toLowerCase();
}

/** What a case calls: the comment above the test, or its name as words. */
export function caseLabel(testCase: TestCase): string {
  if (testCase.call !== null) {
    return testCase.call;
  }
  return humanize(testCase.hidden ? testCase.name.replace(/^hidden/, "") : testCase.name);
}

function count(amount: number, noun: string): string {
  return `${amount} ${noun}${amount === 1 ? "" : "s"}`;
}

function element(tag: string, className: string, text?: string): HTMLElement {
  const node = document.createElement(tag);
  node.className = className;
  if (text !== undefined) {
    node.textContent = text;
  }
  return node;
}

function detail(label: string, value: string): HTMLElement {
  const row = element("div", "test-detail");
  row.append(element("span", "test-detail-label", label), element("code", "test-detail-value", value));
  return row;
}

function failureDetails(testCase: TestCase): HTMLElement[] {
  const rows: HTMLElement[] = [];
  if (testCase.expected !== null && testCase.actual !== null) {
    rows.push(detail("expected", testCase.expected), detail("found", testCase.actual));
  }
  if (testCase.message !== null) {
    rows.push(element("div", "test-detail test-message", testCase.message));
  }
  return rows;
}

/** One case: a mark, what it calls and, when it failed, what was expected and what was found. */
function caseRow(testCase: TestCase): HTMLElement {
  const row = element("li", `test-case ${testCase.passed ? "passed" : "failed"}`);
  const head = element("div", "test-case-head");
  head.append(
    element("span", "test-mark", testCase.passed ? "✓" : "✗"),
    element("code", "test-call", caseLabel(testCase)),
    element("span", "test-state", testCase.passed ? "passed" : "failed"),
  );
  row.append(head);
  if (!testCase.passed) {
    row.append(...failureDetails(testCase));
  }
  return row;
}

/** The line for the hidden cases that passed: a count only. */
function hiddenLine(passed: number, total: number): HTMLElement {
  const text =
    passed === total
      ? `${count(total, "hidden case")} passed`
      : `${passed} of ${count(total, "hidden case")} passed`;
  const row = element("li", `test-case hidden-summary ${passed === total ? "passed" : "failed"}`);
  const head = element("div", "test-case-head");
  head.append(
    element("span", "test-mark", passed === total ? "✓" : "✗"),
    element("span", "test-hidden-text", text),
  );
  row.append(head);
  return row;
}

export interface ReportNodes {
  readonly summary: Summary;
  /** The counter, the list of cases and nothing else; the caller adds the success message. */
  readonly nodes: readonly Node[];
}

/** The report of a run that compiled. */
export function renderReport(cases: readonly TestCase[]): ReportNodes {
  const summary = summarize(cases);
  const counter = element("div", `test-counter ${summary.allPassed ? "passed" : "failed"}`);
  counter.textContent = `${summary.passed} of ${summary.total} passed`;

  const visible = cases.filter((testCase) => !testCase.hidden);
  const hidden = cases.filter((testCase) => testCase.hidden);
  const list = element("ul", "test-cases");
  list.append(...visible.map(caseRow));
  if (hidden.length > 0) {
    const hiddenPassed = hidden.filter((testCase) => testCase.passed).length;
    list.append(hiddenLine(hiddenPassed, hidden.length));
    list.append(...hidden.filter((testCase) => !testCase.passed).map(caseRow));
  }
  return { summary, nodes: [counter, list] };
}
