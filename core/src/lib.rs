//! omatodo's core: what each list shows and in what order, the to-do line's meaning, the database,
//! and sync. No terminal and no phone code: the terminal app and the phone app both build on it.

pub mod actions;
pub mod backup;
pub mod capture;
pub mod clock;
pub mod details;
pub mod domain;
pub mod export;
pub mod find;
pub mod fuzzy;
pub mod notify;
pub mod store;
pub mod sync;
pub mod theme;
pub mod view;
