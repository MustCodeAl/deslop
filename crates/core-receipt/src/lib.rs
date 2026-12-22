//! Honest verification receipts, regression diffing, and self-explanatory output formatters.

pub mod batch_hints;
pub mod builder;
mod codec;
pub mod concurrency;
pub mod diff;
pub mod organize;
pub mod render;
mod render_batch;
mod render_formats;
mod render_human;
pub mod render_opts;
mod render_verbose;
mod sarif;
