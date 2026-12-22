//! Waiver validation, expiration checks, and monotonic debt ratchets for `deslop`.

pub mod ratchet;
pub mod reason;
pub mod waiver;
mod waiver_codec;
pub use waiver_codec::load_project_waivers;
