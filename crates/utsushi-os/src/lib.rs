//! The decisions of the service and the helper about Windows calls, verified
//! over a trusted interface (ADR-019; the properties L-1 to L-10 and H-1 to
//! H-3 of `docs/p2/os-constraints.md` §4.2; M-1 to M-4 and N-1 to N-3 of
//! `docs/p3/specifications.md` §9.5).
//!
//! No Windows code. The Windows side implements the traits of this crate, one
//! API call for each method. A trait's `requires` is a rule of the Windows
//! documentation or a property; its `ensures` says only what the
//! documentation promises, and leaves what Windows chooses arbitrary.
#![forbid(unsafe_code)]
// Parameters and bindings that only the proofs use are unused in a normal
// build, which erases the proofs.
#![allow(unused_variables)]
// `verus!` writes every shorthand field pattern in full.
#![allow(non_shorthand_field_patterns)]
// Written the long way for Verus: the contracts are about a `Vec`'s view, and
// the proofs need the branches and comparisons that these lints would hide.
#![allow(
    clippy::ptr_arg,
    clippy::too_many_arguments,
    clippy::question_mark,
    clippy::manual_map,
    clippy::manual_range_contains,
    clippy::implicit_saturating_sub,
    clippy::collapsible_if,
    clippy::redundant_field_names,
    clippy::len_zero,
    clippy::new_without_default,
    clippy::vec_init_then_push
)]

pub mod arranged;
pub mod helper;
pub mod holding;
pub mod service;
