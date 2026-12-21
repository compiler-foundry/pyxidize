//! Semantic analysis: from syntax to a typed representation.

mod analyze;
pub mod tir;
mod types;

pub use analyze::analyze;
pub use tir::TypedModule;
pub use types::ValueType;
