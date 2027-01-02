![Akari 灯り — All the lights of your PC in one place](docs/banner.png)

# 灯り Akari

**Akari sets the lights of your PC on 64-bit Windows 10 and 11: mainboard, fans, keyboard, mouse, headset and more, from nearly all makers, in one small program.** No account, no advertising, nothing else to install for the lights. It can also steer the fans on a Lian Li SL Infinity hub by temperature.

*Akari* (灯り) means *a light*, the kind that glows in a window at night. It is part of the free 生活 (Seikatsu) Suite.

![The window in the Hanabi theme](docs/window.png)

## Lights

- **19 effects**, from one steady color over Rainbow, Aurora and Comet to Temperature, which goes from your cool color to your hot one as the PC warms up.
- **One look for everything, or one for each device.** Save looks as profiles and switch between them in the window or beside the clock.
- **Night schedule**: dimmed or off between two times of your choice.
- **Light on the PC.** A picture is only sent when a light would visibly change, so a steady color costs nothing.

## Eight themes that light up

Fireflies, dawn, moonlight, maple leaves, the deep sea, fireworks, cherry petals and paper lanterns. Each is a look of the window and an effect for your lights. Pick one, and choose whether the devices join in. Dark and Light are there too.

![The eight themes](docs/themes.png)

## Which devices?

Akari knows **about 900 devices by name** and finds them by itself, also when you plug one in later. Among them are many of:

| | |
|---|---|
| **Mainboards, hubs, coolers** | ASUS Aura, MSI, Gigabyte, Lian Li, NZXT, Cooler Master, Thermaltake, Corsair, EVGA, Cryorig, HYTE, AMD Wraith Prism |
| **Keyboards, mice, headsets** | Razer, Corsair, Logitech, SteelSeries, HyperX, Roccat, Turtle Beach, ASUS, Wooting, Keychron and others with QMK or Vial, Ducky, Anne Pro, Bloody |
| **More** | MSI laptops, AMD Radeon 6000, PlayStation controllers, Nollie, DeepRGB and SRGBmods controllers, and everything that follows the open standard behind Windows' Dynamic Lighting |

**Most of them have only been tested against made-up devices so far.** Seen working on real ones: an ASUS Aura mainboard, a Lian Li SL Infinity hub, a Wooting 80HE, and the keyboard and light strip of an MSI Raider laptop. The Devices page tells you when you are the first with yours. If it works, or doesn't, please say so in an issue.

**Strips and fans can't say how long they are.** Set each on the Devices page until the last light is lit.

**Left out on purpose:** lights on memory. They share a wire with the chip that tells the PC what memory it is, and a mix-up with another program there could ruin a stick.

**Not supported yet:** lights on graphics cards, apart from the Radeon 6000. Devices that can only save colors for good are left out, and so are coolers whose lights can't be told apart from their pump. Recent wireless Logitech mice and keyboards, the first Lian Li Uni Hub for SL fans, ASRock boards and Alienware are missing too. The Devices page names what it found and can't light.

**Close the maker's own program**, such as iCUE, Synapse, Armoury Crate or MSI Center. Two programs at once paint over each other. When Akari ends, devices get their own lights back where they can. MSI laptops keep the last color until their own program sets another.

## Fans and temperatures

![Fan curves](docs/fans.png)

Fan control is **off until you switch it on**. Then the fans on a Lian Li SL Infinity hub follow two curves, one for the processor and one for the graphics card, whichever asks for more. They never go below 20 %, and they run at full speed when it gets hot or a temperature can't be read. When you switch fan control off, close Akari, or the PC goes to sleep, the mainboard has them back. Other hubs only get their lights from Akari. On an ASUS ROG STRIX X670E-E, Akari can also steer the AIO_PUMP header.

The temperature of the processor needs the free driver [PawnIO](https://pawnio.eu), which you install yourself, and Akari's small service, a switch in the setup. **So far that works with AMD Ryzen processors only.** With another processor the fans stay with the mainboard, and everything else works. Many laptops report a temperature to Windows by themselves. Akari shows it without the driver or the service, and the Temperature effect can follow it, but fans never do. More readings come from the ASUS ROG STRIX X670E mainboards, from NVIDIA graphics cards and from drives. On other mainboards and on laptops, Akari leaves the sensor chips alone. It never touches the memory.

## More

- **Seven languages**: English, German, Spanish, Russian, Chinese, Japanese and Korean. It starts in the language of Windows, and Settings has the choice.
- **Screen readers and the keyboard**: every control has a name, and everything works without a mouse, the fan curve too.
- **Updates**: once a day, while the window is open, Akari asks GitHub for the newest version, unless you switch that off. Nothing is downloaded without a click, and only a setup with the suite's own signature is opened. Nothing else ever leaves your PC.
- **A list of problems**, kept on your PC in fixed words and numbers, without names of devices or files. It makes a fault easier to find. You can read it, copy it, delete it or switch it off.

## Installation

![The setup with its three lanterns](docs/setup.png)

1. Download `Akari-Setup-<version>.exe` from the [latest release](https://github.com/invictus-1/Akari/releases/latest) and open it.
2. Choose what you want. Windows asks once for an administrator, because Akari goes into Program Files.

Akari isn't signed with a paid certificate, so Windows may warn you the first time. Choose **More info**, then **Run anyway**.

To update, run a newer setup. To remove Akari, use Windows' Installed apps. Your settings stay unless you say otherwise.

## Build

Install Rust for `x86_64-pc-windows-msvc`, the Visual Studio C++ Build Tools with the Windows SDK, and Python 3.11 or newer for the window tests. Then, in PowerShell 7:

```powershell
cargo fetch --locked
pwsh tools/build.ps1
```

`dist` then holds the setup, which is also the program itself.

```powershell
cargo test --locked
```

runs the tests. They use made-up devices and never touch a real one.

## Licence

Akari is free software under the [GNU General Public License, version 3](LICENSE), with [additional terms](ADDITIONAL-TERMS.md): you may use, study, change and share it, but not pass it off as your own. It comes without any warranty.

How most devices are spoken to was found out by the people of [OpenRGB](https://openrgb.org). Without their work Akari would know a handful. [All the parts of others](THIRD_PARTY.md) keep their own licences, and Settings has a button that shows them all.

Found a way it could harm a device, or do something it shouldn't? Please read [Security](SECURITY.md).
