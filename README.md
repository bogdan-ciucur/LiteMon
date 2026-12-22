# LiteMon

A tiny Windows hardware monitor that lives on the taskbar. Each item is a small icon plus a value:
CPU/GPU temperature, CPU load and clock, CPU power, RAM, and the battery of wireless mice,
headsets and Bluetooth devices.

- Single ~540 KB `litemon.exe`, no runtime and no installer
- ~1–5 MB RAM, close to zero CPU at a 2 s refresh
- No dependencies beyond Windows itself (`windows-sys` bindings only)

## Install

Run `LiteMon-Setup.exe`. It's the same program as `litemon.exe`, and the name (or `--setup`) switches it into
installer mode. After one UAC prompt it:

1. Copies LiteMon to `%LOCALAPPDATA%\Programs\LiteMon\LiteMon.exe`
2. Installs the PawnIO driver for CPU temperature: through winget, or by downloading the official
   `PawnIO_setup.exe` 2.2.0 from GitHub and checking its SHA-256 before running it silently
3. Registers Start with Windows as a logon task with admin rights (no UAC prompt at login)
4. Adds a Start menu shortcut and an entry in Settings → Apps
5. Starts LiteMon

Uninstall from Settings → Apps, or run `LiteMon.exe --uninstall`. The PawnIO driver stays
installed (other tools may use it); remove it separately from Settings → Apps if you want.

Running `litemon.exe` directly also works as a portable app. Everything except CPU temperature/power
works without installing anything. From the tray menu, **Set up CPU temperature…** opens the setup.

## Using it

- **Taskbar panel** (main display): sits next to the tray (or on the left of the taskbar), with one
  or two rows of icon + value. It hides itself for full-screen apps.
- **Left-click** the panel or a tray icon: details popup.
- **Right-click**: Details, Settings, Refresh devices, Restart as administrator, Exit.
- **Settings**: for every item, choose whether it shows on the panel and/or as its own tray icon,
  its icon (19 built-in icons), its color (palette or custom), and its order. Also rows, position,
  refresh rate, °C/°F, and Start with Windows.
- **Appearance**: pick the font (any of 14 that ship with Windows; Bahnschrift reads well in tiny
  tray icons) and the weight (Regular, Semibold, Bold). A slider sets the size of the tray numbers
  (50–100% of the icon). All number icons share one size. You can show or hide the unit (`%`, `°`) on
  them; hiding it gives bigger digits. Text in the popup and settings uses ClearType.

Value colors: white = normal, yellow = warm / low battery, red = hot / critical, green = charging,
grey = unavailable or device asleep (last known value).

## Data sources

| Data | Source | Needs |
|---|---|---|
| CPU load, effective clock | Windows performance counters (same as Task Manager) | nothing |
| RAM | `GlobalMemoryStatusEx` | nothing |
| GPU temperature | `D3DKMTQueryAdapterInfo` adapter perf data (what Task Manager uses) | WDDM 2.4+ driver |
| GPU load | `GPU Engine` performance counters (3D engine) | nothing |
| CPU temperature & package power (AMD Ryzen) | PawnIO driver + LibreHardwareMonitor's signed `AMDFamily17` module | PawnIO installed + run as admin |
| Logitech devices | HID++ 2.0 over the Unifying / LIGHTSPEED / Bolt receiver or USB | nothing, works next to G HUB |
| HyperX Cloud III Wireless | vendor HID report `0x66` (read-only queries) | nothing, works next to NGENUITY |
| Bluetooth devices | battery % Windows already exposes | nothing |

Peripherals are polled once a minute on a background thread, and whenever the popup opens.

### CPU temperature

Reading CPU temperature needs a kernel driver. Install [PawnIO](https://pawnio.eu) (signed, open
source), then right-click → **Restart as administrator**. Turning on **Start with Windows** from an
elevated LiteMon registers a logon task with highest privileges, so it starts elevated without a
UAC prompt. Intel CPUs are not supported yet.

`assets/AMDFamily17.bin` is the signed PawnIO module from
[PawnIO.Modules](https://github.com/namazso/PawnIO.Modules) (LGPL-2.1), as shipped by
LibreHardwareMonitor.

## Build

```
cargo build --release
```

Uses the `x86_64-pc-windows-gnu` toolchain (no Visual Studio needed). Output: `target/release/litemon.exe`.
Copy it as `LiteMon-Setup.exe` to get the installer.

## Command line

- `litemon.exe --diag [file]`: writes detected HID devices, battery probes and sensor readings to a text file
- `litemon.exe --settings`: start and open the settings window
- `litemon.exe --preview file.bmp`: renders the icon set and a sample panel

Settings are stored in `%APPDATA%\LiteMon\settings.ini`.

## License

MIT, see [LICENSE](LICENSE). Bundled third-party files are listed in [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).
