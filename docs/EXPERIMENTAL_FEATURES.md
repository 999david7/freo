# Experimental features

Off by default, labelled in the UI ("Experimentell") or CLI output, refused where the machine
cannot do them.

| Feature | How to enable | Why experimental |
|---|---|---|
| Non-planar layers, warp, 5-axis requests | Erweitert ▸ Experimentell, machine caps | no print validation; tilted tool orientation (A05) is not implemented and refused |
| Sequential printing with gantry checks | Erweitert, machine caps | clearance model is cylinder + gantry height only |
| Multi-tool / tool changes | modifiers with tools > 0 | purge volumes estimated; Bambu AMS blocked |
| Adaptive pressure advance from calibration points | `pa_points` | needs the user's measured points |
| MSLA backend | CLI `resin` | masks and archive tested; exposure and orientation not validated on hardware |
| Physics Standard level | `physics::thermal` | 1D only; material values mostly estimated |
| Optimiser strength index | `optimize` | an index, not a strength prediction |

Never enabled automatically: live corrections (LiveSlice, not implemented), firmware changes,
applying uncertain calibration values.
