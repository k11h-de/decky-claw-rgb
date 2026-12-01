# Claw RGB

Control the RGB lights of the **MSI Claw** handhelds (the rings around both sticks and the ABXY light)
on **SteamOS / Linux**: the same effects MSI Center M offers on Windows.

- **Decky plugin** for Game Mode: pick the effect in the quick access menu; changes apply live.
- **`claw-licht`**: a small program (window + command line) for Desktop Mode, scripts or other distros.

Effects: Off · Steady · Breathing · Colour cycle · Wave (clockwise / counter-clockwise) · Info mode
(colour shows the controller mode). Each one is available as MSI's rainbow preset or with your own colours. You can also set
speed and brightness, and save to the controller so the setting survives reboots and Windows.
Brightness works in steps from 0 to 100, finer than MSI Center M's on/off.

**Tested:** Claw A8 (controller firmware 0314), SteamOS 3.11 with the `hid-msi` kernel driver: the Decky plugin
installs and the lights change. Other Claw models with the same controller (USB `0DB0:1901` / `0DB0:1902`)
should work; reports welcome (the plugin's **Write diagnosis** button helps).

> Not affiliated with or endorsed by MSI. "MSI", "Claw" and "Mystic Light" are trademarks of
> Micro-Star International, named only to say which hardware this is for. No MSI code or files are included.

## Install the Decky plugin

1. Install [Decky Loader](https://decky.xyz) if you haven't.
2. Decky → Settings → General → enable **Developer mode**.
3. Either Developer → **Install Plugin from URL** with
   `https://github.com/k11h-de/decky-claw-rgb/releases/latest/download/claw-rgb-0.2.0.zip`,
   or download the ZIP from the [Releases](https://github.com/k11h-de/decky-claw-rgb/releases) and use
   **Install Plugin from ZIP**.
4. Open the quick access menu (`…`), choose **Claw RGB**.

The plugin's backend runs as root (Decky flag `_root`), so no udev rule or password is needed.

## Standalone program

```
claw-licht                                   # window (needs access to the controller, see below)
claw-licht --apply steady --colors ff0000    # red until reboot
claw-licht --apply wave --speed fast --save  # rainbow wave, saved in the controller
claw-licht --apply breath --colors 00ff80,ffb90f
claw-licht --apply off --save
claw-licht --detect | --diagnose [file] | --help
```

For access without root, `steamos/install.sh` installs the program and a udev rule
(`70-claw-licht.rules`, `uaccess` for `0db0:1901/1902`).

## How it works

The controller takes 64-byte HID output reports (report id `0x0F`, header `0F 00 00 3C <cmd>`) on the
vendor interface. Lights are part of the controller profile:

- light block at profile address `0x024A`, or `0x01FA` on older firmware (below 1.66 / 2.17)
- `[active animation][keyframes][9][speed byte][brightness]` + 8 keyframes × 9 LEDs × RGB
- write: command `0x21`, profile 1, big-endian address, length ≤ 55, data
- save to flash: command `0x22`

The details, with sources, are in [MECHANICS.md](../MECHANICS.md). They were worked out for interoperability
from how MSI Center M talks to the controller, and cross-checked against the Linux kernel's `hid-msi` driver.

**Kernel driver note:** recent kernels (SteamOS 3.11 included) bind `hid-msi` to the controller. It
consumes "read profile" replies, so Claw RGB writes without reading back when that driver is bound. `hid-msi` also
offers its own LED device (`/sys/class/leds/msi_claw:rgb:joystick_rings`) with a few fixed effects.
Claw RGB sends MSI's own effects and colours instead.

## Build

```
cargo build --release                       # program (Linux x86_64)
scripts/package-decky.sh                    # Decky ZIP into dist/ (uses cargo-zigbuild on macOS)
python3 decky/test_backend.py target/debug/claw-licht   # backend checks (dry run, sends nothing)
cargo test
```

## Licence

BSD-3-Clause, see [LICENSE](../LICENSE). Decky scaffolding from the Steam Deck Homebrew plugin template.
