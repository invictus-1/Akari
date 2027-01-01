//! Akari 灯り: one place for all the lights of a PC, and its fans.
//! Shared by the window (`akari`), the helper beside the clock (`akari-helper`) and the command
//! line (`akari-cli`).

pub mod board;
pub mod config;
pub mod effects;
pub mod engine;
pub mod fan;
pub mod gate;
pub mod gpu;
pub mod hardware;
pub mod helper;
pub mod icon;
pub mod ipc;
pub mod lights;
pub mod memory;
pub mod pawnio;
pub mod problem_list;
pub mod problems;
pub mod sensors;
pub mod service;
pub mod setup;
pub mod smbus;
pub mod trouble;
pub mod update;
pub mod words;
#[cfg(test)]
mod words_list;
