# 0008. No warnings, nothing unused, canonical formatting enforced

- Status: accepted
- Date: 2026-12-30

## Context

Warnings get ignored, and optional formatters still leave room for several layouts of the same
code.

## Decision

- The compiler only reports errors; there is no warning level.
- An unused variable, parameter or import is an error.
- Code that is not in canonical format does not compile. `inflexible fmt` produces that format.
- Comments are `//` on their own line. A comment block directly above a declaration is its
  documentation.
- Number literals have a single spelling: `_` every three digits from five digits on, no leading
  zeros, no trailing fractional zeros and no scientific notation.

## Alternatives considered

- **Warnings for style issues**: rejected, since they would be a way to keep two styles.

## Consequences

- Diagnostics must always say how to fix the problem; the lexer computes the canonical spelling
  and suggests it.
