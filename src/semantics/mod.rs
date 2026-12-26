//! Semantic analysis: from syntax to a typed representation.

mod analyze;
#[path = "../runtime/members.rs"]
pub mod modules;
pub mod tir;
mod types;

pub use analyze::{analyze, analyze_with};
pub use tir::Mode;
pub use tir::TypedModule;
pub use types::ValueType;
