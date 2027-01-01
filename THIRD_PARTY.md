# What Akari is built on

| What | Where | Licence |
|---|---|---|
| [OpenRGB](https://gitlab.com/CalcProgrammer1/OpenRGB): how ASUS Aura mainboards, Lian Li SL Infinity hubs and Wooting keyboards are told their colors. The people who found out are named at the top of each file. | `src/lights/asus_aura.rs`, `lian_li.rs`, `wooting.rs`, `known.rs` | GPL 2.0 or later |
| [uni-sync](https://github.com/EightB1ts/uni-sync), Copyright (c) 2023 Cameron Halter: how the fan speed of Lian Li hubs is set | `src/lights/lian_li.rs` | MIT |
| [PawnIO modules](https://github.com/namazso/PawnIO.Modules): reading the processor, the mainboard's sensors and the memory | `modules/` | LGPL 2.1, `modules/PawnIO-Modules-COPYING.txt` |
| [Slint](https://slint.dev): the window | `src/ui/` | GPL 3.0 |

The Rust libraries are listed in `Cargo.toml`.
