//! Execution of inflexible programs.
//!
//! Planned responsibilities (not implemented yet):
//! - tree-walking interpreter over the typed AST, with guaranteed tail calls;
//! - runtime values: arbitrary precision `Int`, persistent vector `List`, reference counting;
//! - native primitives of the standard library (`io`, `file`, `env`, ...).
//!
//! Every backend implements [`Backend`], so a future bytecode VM can replace the
//! tree-walker without touching the front-end.

/// Contract shared by every execution backend.
pub trait Backend {
    /// Program representation consumed by the backend (the typed AST, once it exists).
    type Program;
    /// Error reported when execution aborts (fatal runtime errors such as division by zero).
    type Error;

    /// Runs the program's `main` function to completion.
    fn run(&mut self, program: &Self::Program) -> Result<(), Self::Error>;
}

#[cfg(test)]
mod tests {
    use super::*;

    struct NoopBackend;

    impl Backend for NoopBackend {
        type Program = ();
        type Error = ();

        fn run(&mut self, _program: &Self::Program) -> Result<(), Self::Error> {
            Ok(())
        }
    }

    #[test]
    fn backend_contract_is_implementable() {
        assert_eq!(NoopBackend.run(&()), Ok(()));
    }
}
