# What Akari is built on

| What | Where | Licence |
|---|---|---|
| [OpenRGB](https://gitlab.com/CalcProgrammer1/OpenRGB): how mainboards, keyboards, mice, headsets, fans and the like of nearly all makers are told their colors. The people who found out are named at the top of each file. | `src/lights/` | GPL 2.0 or later |
| [uni-sync](https://github.com/EightB1ts/uni-sync), Copyright (c) 2023 Cameron Halter: how the fan speed of Lian Li hubs is set | `src/lights/lian_li.rs` | MIT |
| [msi-lightbar-linux](https://github.com/fenyxsomnia/msi-lightbar-linux), Copyright (c) 2026 fenyx: the light bar and the lid logo of the MSI Raider 16 | `src/lights/msi_laptop.rs` | MIT |
| [PawnIO modules](https://github.com/namazso/PawnIO.Modules): reading the processor, the mainboard's sensors and the memory | `modules/` | LGPL 2.1, `modules/PawnIO-Modules-COPYING.txt` |
| [Slint](https://slint.dev): the window | `src/ui/` | GPL 3.0 |

The Rust libraries are listed in `Cargo.toml`.
