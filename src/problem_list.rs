//! What can go wrong in Akari: a number that never changes, where it was, what happened, what to try.
//! These words are all the problem log ever says (see `problems.rs`). Never a device's name, a path or a temperature.
pub const APP: &str = "Akari";
/// Akari's own source files, the only names an entry may give as its place. A test compares them with the folders in `SOURCES`.
/// The drivers in `lights` are left out on purpose: their names tell what somebody owns. They show as "other-code 0".
pub const FILES: &[&str] = &[
    "board.rs", "config.rs", "effects.rs", "engine.rs", "engine_test.rs", "fan.rs", "gpu.rs", "hardware.rs", "hardware_test.rs", "helper.rs", "icon.rs", "ipc.rs", "lib.rs", "pawnio.rs", "problem_list.rs",
    "problems.rs", "problems_test.rs", "repaint.rs", "sensors.rs", "service.rs", "setup.rs", "setup_window.rs", "trouble.rs", "update.rs", "update_tests.rs", "updates.rs", "words.rs", "words_list.rs", "zone.rs",
];
#[cfg(test)]
pub const SOURCES: &[&str] = &["src"];

crate::problems! {
    Crash = 1, "Inside Akari", "Something failed that shouldn't have.", "If it keeps happening, copy the report and send it to whoever helps you with Akari.";
    ClosedUnexpectedly = 2, "The last time Akari ran", "It ended without closing. It crashed, or it was ended from outside, in Task Manager for example.", "If it keeps happening, look for other entries around the same time.";
    Page = 3, "Akari's window", "It crashed. The lights went on by themselves.", "Open it again. If it keeps happening, copy the report and send it to whoever helps you with Akari.";
    NothingStarted = 10, "Starting the lights", "None of the devices could be started.", "Close other programs for lights, then choose Restart devices beside the clock.";
    DeviceStart = 11, "One of the devices", "It didn't start, also not at the second try.", "The Devices page says which one and why. Close its maker's own program, or unplug it and plug it in again.";
    DeviceLost = 12, "One of the devices", "It stopped answering and didn't come back.", "Unplug it and plug it in again. If that doesn't help, restart the PC.";
    TooMany = 13, "The devices", "They had to be restarted many times within ten minutes, so Akari leaves them as they are.", "Close other programs for lights, then choose Restart devices beside the clock.";
    Blind = 20, "Fan control", "A temperature couldn't be read any more, so the fans ran at full speed.", "If it lasts, restart the PC. If that doesn't help, install PawnIO again.";
    FansStopped = 21, "Fan control", "It stopped because of a fault of ours. The fans ran at full speed.", "Choose Restart devices beside the clock, and copy the report for whoever helps you with Akari.";
    SettingsSave = 30, "Your settings", "They couldn't be saved.", "Is there room on the drive with Windows? An antivirus may also have stopped it.";
    SettingsRead = 31, "Your settings", "They couldn't be read, so Akari used its own.", "Akari kept a copy of the damaged file beside it. Set up your look again.";
    SettingsReload = 33, "Your settings", "The changed file couldn't be read, so Akari went on with the settings it had.", "A comma or a bracket may be missing. Akari kept a copy of the file beside it.";
    Autostart = 32, "Starting with Windows", "It couldn't be changed.", "Try it in Windows' own settings, under Apps, Startup.";
    UpdateCheck = 40, "Looking for a new version", "GitHub couldn't be asked, or its answer couldn't be read.", "Try again later.";
    UpdateGet = 41, "Downloading a new version", "It didn't arrive, or it couldn't be saved.", "Try again later.";
    UpdateRefused = 42, "Downloading a new version", "What came wasn't Akari's own newer setup, so it wasn't kept.", "Try again later. If it happens again, tell whoever helps you with Akari.";
    UpdateOpen = 43, "Installing a new version", "The setup couldn't be opened.", "An antivirus may have taken it. Download it again.";
}
