//! The standard macro library: markers named as in Faber's grap, written out in Unicode.
//!
//! The expander reads [`SOURCE`] before the user's program, in the same macro table, so
//! that a `define` of the same name in the program replaces a library macro. Tokens that
//! a library macro's body makes take the span of the token that called it, so that no
//! span ever points into library text.

/// The library's source text.
pub(crate) const SOURCE: &str = include_str!("library.grap");
