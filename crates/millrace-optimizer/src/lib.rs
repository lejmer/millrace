//! Portable plan analysis. Verification is separate from semantic research.
pub mod passes;
mod proposal;
mod rewrite;

pub use proposal::{AffineProposal, Observation, propose_affine};
pub use rewrite::{VerifiedRewrite, fuse_repeated_steps, verify_rewrite};

pub mod kernel_math;
