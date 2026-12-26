#![forbid(unsafe_code)]

pub mod check;
pub mod cost;
pub mod docs;
pub mod fixture;
pub use loom_compiler::formatter;
pub mod lsp;
pub mod repair;
pub use loom_compiler::{Record, Value};
#[rustfmt::skip]
#[path = "../../compiler/src/date.rs"]
pub mod date;
#[rustfmt::skip]
#[path = "../../compiler/src/json.rs"]
pub mod json;
#[rustfmt::skip]
#[path = "../../compiler/src/number.rs"]
pub mod number;
pub mod arguments;
pub mod budget;
pub mod catalog;
pub mod diff;
pub mod files;
pub mod mcp;
pub mod profile;
pub mod protocol;
pub mod runner;
pub mod sandbox;
pub mod scenario;
pub mod skin;
