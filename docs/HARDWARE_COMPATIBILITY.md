# Hardware compatibility

**No combination below has been run on a physical machine by this work.** "Supported" means
the output follows the firmware's documented syntax and passes the automated checks.

## FDM firmware (G-code)

| Capability | Klipper | Marlin | RepRapFirmware | Bambu |
|---|---|---|---|---|
| Planar features | yes | yes | yes | yes |
| Non-planar / conical / curved | with measured head | with measured head | with measured head | with measured head |
| G2/G3 arcs | with `[gcode_arcs]` | with `ARC_SUPPORT` | yes | yes |
| Adaptive pressure advance | `SET_PRESSURE_ADVANCE` | `M900 K` | `M572` | refused |
| Multi-tool | `T<n>`, `M104/M109 T` | same | same | refused (AMS sequence not written) |
| Sequential | gantry/carriage values required | same | same | same |

(Same as the matrix in SLICER_ADVANCED_LEDGER.md.) Machine-specific capability flags live in `Printer.caps` (`slicer::advanced::machine`).

## MSLA

| Target | Status |
|---|---|
| Prusa SL1/SL1S (`.sl1`) | archive structure per published format, **not tested on a printer**; default display 1440×2560 at 0.046875 mm, set `ResinSettings` for other displays |
| PNG stack + `job.json` | generic; for conversion tools |
| CTB / PWMX / other encrypted or proprietary formats | not written |

## Printer connections

OctoPrint, Moonraker, Duet (RRF/DSF), Bambu LAN MQTT – see `slicer::network`; tested against
recorded/mock protocols only.

## Not available

Cameras, load cells, accelerometers, filament sensors, enclosure heaters: no integration
(Hardware-dependent).
