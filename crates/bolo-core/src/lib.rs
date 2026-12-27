//! The parts of Bolo that do not touch the screen, keyboard or microphone.

pub mod catalog;
pub mod config;
pub mod download;
pub mod export;
pub mod gguf_check;
pub mod guard;
pub mod hardware;
pub mod history;
pub mod llm;
pub mod modes;
pub mod net;
pub mod notes;
pub mod paths;
pub mod prompt;
pub mod rewrite;
#[cfg(test)]
mod testing;
pub mod vocabulary;

pub use bolo_engine as engine;
pub use config::Config;
pub use paths::Paths;
