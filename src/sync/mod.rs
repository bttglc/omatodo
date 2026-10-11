//! Sync: one list on every device through a folder the user already syncs. Each device writes its
//! own encrypted change files; every device applies everyone's changes field by field (newer stamp
//! wins), so the same changes give the same list in any order. No terminal code lives here. The
//! folder's format: `docs/sync-format.md`.

pub mod apply;
pub mod capture;
pub mod clock;
pub mod crypto;
pub mod engine;
pub mod folder;
pub mod format;
pub mod ids;
pub mod merge3;
pub mod setup;
#[cfg(test)]
mod sim_tests;
