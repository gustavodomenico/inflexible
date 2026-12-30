//! Semantic analysis of the inflexible language.
//!
//! Planned responsibilities (not implemented yet):
//! - module graph resolution (no cycles, no name collisions);
//! - name resolution, turning variables into slots so later backends can reuse the typed AST;
//! - type checking with mandatory top-level annotations and local inference;
//! - the "one way only" rules enforced as errors (naming, exhaustiveness, redundant match,
//!   forwarding lambdas, unused bindings and imports).
//!
//! The output is a typed AST consumed by any backend (tree-walk now, bytecode VM later).

/// Name of the stage, used in diagnostics.
pub const STAGE: &str = "types";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stage_name() {
        assert_eq!(STAGE, "types");
    }
}
