# Third-party notices

## PawnIO AMDFamily17 module

`assets/AMDFamily17.bin` is the signed, compiled `AMDFamily17` module from
[PawnIO.Modules](https://github.com/namazso/PawnIO.Modules) by namazso, as redistributed in
[LibreHardwareMonitor](https://github.com/LibreHardwareMonitor/LibreHardwareMonitor) 0.9.6.

- License: GNU Lesser General Public License v2.1 or later (`LGPL-2.1-or-later`)
- Source: https://github.com/namazso/PawnIO.Modules/blob/main/AMDFamily17.p
- License text: https://github.com/namazso/PawnIO.Modules/blob/main/LICENSE

LiteMon loads this module unmodified into the separately installed PawnIO driver at runtime.

## PawnIO driver

The PawnIO driver is not included in this repository or in LiteMon builds. The setup downloads it from
its official release (https://github.com/namazso/PawnIO.Setup) or installs it through winget
(`namazso.PawnIO`). See https://pawnio.eu for its license.

## windows-sys

Rust bindings by Microsoft, licensed MIT or Apache-2.0: https://github.com/microsoft/windows-rs

## Protocol references

- HyperX Cloud III Wireless battery queries follow the community
  [HyperHeadset](https://github.com/LennardKittner/HyperHeadset) project.
- AMD temperature register handling follows LibreHardwareMonitor's `Amd17Cpu` and Linux `k10temp`.
