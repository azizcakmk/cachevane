//! Cachevane core: rule loading, scanning, size calculation and cleaning.
//! The CLI and the desktop app are thin layers on top of this library.

// `mod` includes another file of this folder in the crate.
pub mod clean;
pub mod cloud;
pub mod drives;
pub mod filter;
mod git;
pub mod loader;
pub mod log;
pub mod process;
mod remove;
pub mod rules;
pub mod safety;
mod scan;
mod size;
pub mod vars;
pub mod wildcard;

// `pub use` re-exports items so callers can write `cachevane_core::scan_projects`.
pub use scan::{Entry, Item, ScanResult, scan_global, scan_projects};
pub use size::{dir_size, format_size};
