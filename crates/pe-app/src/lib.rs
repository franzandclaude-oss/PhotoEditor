//! PhotoEditor's application layer, without its window.
//!
//! Everything here can be driven from a test with no screen: the background
//! worker that loads photos and draws tiles, the state of the open photo's
//! edits, the queue that saves them, and the folders the app keeps its own
//! files in. The window (`main.rs`) is a thin shell over it.

pub mod app;
#[cfg(test)]
extern crate self as pe_app;
pub mod autosave;
pub mod before_after;
pub mod debug;
pub mod dirs;
pub mod disk_writer;
pub mod display_profile;
pub mod drag;
pub mod export;
pub mod exports;
pub mod notices;
pub mod panels;
pub mod photo_state;
pub mod save_queue;
pub mod session;
pub mod settings_presets;
pub mod shortcuts;
pub mod strip;
#[doc(hidden)]
pub mod test_support;
pub mod tools;
pub mod trim_tool;
pub mod view;
pub mod worker;
