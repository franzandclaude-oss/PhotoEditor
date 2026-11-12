//! PhotoEditor's application layer, without its window.
//!
//! Everything here can be driven from a test with no screen: the background
//! worker that loads photos and draws tiles, and the folders the app keeps
//! its own files in. The window (`main.rs`) is a thin shell over it.

pub mod dirs;
pub mod worker;
