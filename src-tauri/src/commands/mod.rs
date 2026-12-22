//! دستورات Tauri که فرانت‌اند فراخوانی می‌کند.

pub mod hardsub;
pub mod history;
pub mod internet_search;
pub mod logs;
pub mod media;
pub mod media_preview;
pub mod metadata;
pub mod pipeline;
pub mod scan;
pub mod secrets;
pub mod settings;
pub mod setup;
pub mod subsource;
pub mod subtitle;
pub mod subtitle_appearance;
pub mod subtitle_import;
pub mod subtitle_local;
pub mod tools;
pub mod update;
pub mod watch;

pub mod archive;

pub mod batch_search;

#[cfg(test)]
mod tests;
