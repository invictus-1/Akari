# Security

Please report anything that could harm somebody's device or PC privately through **Security > Report a vulnerability** on the repository's page, not in a public issue.

## What protects you

- **Nothing is saved inside a device.** Akari only sends live colors. It never sends a message that stores something in a device or changes its firmware, keys or pump. Where that wasn't certain, the device was left out. The Lian Li SL Infinity hub is the only one whose fans it steers, and only if you switch that on.
- **A device is known before anything is sent to it.** Akari goes by its exact numbers, and where the device can say what it is, by its answer. One that answers differently than expected is left alone, and the Devices page says why.
- **Almost nothing runs as administrator.** The window and the helper beside the clock run with your own rights. Only the small service for temperatures has more, and you can leave it out. It lies in Program Files, where no ordinary program can change it. It answers three questions, reads no file of yours and can't be told to send anything to a device but a speed to the pump header.
- **Fans fail towards full speed.** If a temperature can't be read, they run at 100 %. They never go below 20 %, and the pump header never below 30 %. When fan control is switched off, when Akari is closed or removed, and when the PC goes to sleep, the mainboard has them back. If Akari crashes or is ended by force, the pump header goes back within seconds, but the fans on the hub keep their last speed until Akari runs again.
- **Updates are checked.** Only a setup signed with the suite's own key is kept and opened, and only after your click.
- **One question to GitHub a day** at most, for the newest version, while the window is open. You can switch it off.

## What doesn't

- Programs that already run with your rights can change Akari's settings, and with that the colors and the fan curves. The limits above stay.
- PawnIO, the driver for temperatures, isn't part of Akari. It has its own page and its own updates.
- Two programs for the same lights disturb each other. Close the other one.
