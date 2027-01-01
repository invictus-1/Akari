//! Akari 灯り: one place for all the lights of a PC, and its fans.
//! Shared by the window (`akari`), the helper beside the clock (`akari-helper`) and the command
//! line (`akari-cli`).

pub mod board;
pub mod config;
pub mod effects;
pub mod engine;
pub mod fan;
/// The app icon artwork (also used by build.rs for the embedded .ico).
pub mod icon {
    include!("icon_art.rs");
}
pub mod hardware;
pub mod helper;
pub mod ipc;
pub mod lights;
pub mod nvapi;
pub mod pawnio;
pub mod sensors;
pub mod service;
pub mod setup;
pub mod smbus;
