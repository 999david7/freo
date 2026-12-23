# Implementation progress — engineering platform roadmap

This file tracks the large feature roadmap across sessions. Update it whenever a stage moves.
Status values:

- **Not started**
- **In development**
- **Implemented**: the code exists but has no automated test.
- **Tested**: automated tests pass.
- **Verified**: tests check the result against independent reference values or exact geometry.
- **Blocked**: the exact blocker is named.

"Existing" marks functionality that was already in SolidWork before this roadmap.

Last update: 2026-12-11, session 3. It added:

- sheet metal hems and jogs;
- gear backlash;
- the ISO 606 sprocket generator;
- the project vault (revisions, check-out / check-in, release), in the CLI and in the app;
- write protection when saving.

Session 2 added:

- the material database;
- helical gears, through a twisted extrude;
- ball bearings;
- planetary assemblies;
- clearance analysis;
- two kernel CSG speed-ups;
- benchmarks.

## Baseline (2026-12-11, before the roadmap work)

- `cargo test --no-fail-fast`: 619 tests passed, 0 failed, on Apple Silicon (macOS, dev profile with opt-level 2).
- After this session: 637 tests passed, 0 failed. The 18 new tests cover the engineering module, the CLI, the app window and crash-safe saving.
- STEP export of a 36 000-facet helix: **55 s**. Cause: the face/boundary grouping in `step_export` grew quadratically.
  - After the fix: **0.26 s**, with byte-identical output apart from the header timestamp.
- Snap overhead from exact geometry through booleans: about 2 % (step_exact release run, 2.20 s against 2.15 s).
- Startup and memory: `cargo run --release --example startupbench`. Run on 2026-12-11, Apple Silicon, release build.

  | Measurement | Result |
  |---|---|
  | `App::new` (headless, no GPU) | 1.4 ms |
  | Resident memory: process start → after `App::new` | 5.0 MiB → 6.5 MiB |
  | Library catalogue (96 items, metadata only) | 0.02 ms |
  | Material database (13 records) | 0.04 ms |

  Regeneration and STEP export of the generated parts:

  | Part | Regeneration | Polygons | STEP export |
  |---|---|---|---|
  | Spur gear z24 | 19 ms | 2 586 | 10 ms |
  | Helical gear z40 | 67 ms | 16 746 | 73 ms |
  | Internal gear z60 | 290 ms | 6 387 | 17 ms |
  | Spring, 8 coils | 35 ms | 36 988 | 176 ms |
  | Ball bearing 20×47×14 | 707 ms | 21 888 | 16 ms |

  Memory over the whole benchmark: resident 189 MiB at the end, 260 MiB peak.

  Not measured: frame times of the GUI with a GPU (`examples/homebench.rs` measures headless frames).
- CSG speed-ups from session 2:
  - **Pattern instances**: now added with `union_local` / `subtract_local`. Instances that do not touch keep their polygons whole. Nine disjoint balls: 139 844 → 18 432 polygons, 2.8 s → 0.46 s (dev build).
  - **`union_local` / `subtract_local`**: they no longer build a BSP tree of the tool (that split a non-convex tool by its own planes). The tool's original polygons are clipped one by one, with the same coplanar handling. Two nested rings: 23 939 → 3 456 polygons, 292 → 35 ms. The snap step's 6 open edges are gone.

## Architecture notes (audit)

- **Kernel**: `src/kernel`. Polygon BSP CSG, with exact analytic surfaces carried per face tag. Vertices are snapped onto exact surfaces and intersection curves after booleans (`model::exact_snap`). This is not a full B-rep boolean kernel.
- **Parametric model**: `model::features`, `model::regen`. The feature tree is regenerated from sketches and `Dim` expressions, and parameters and relations go through `model::expr`.
- **App**: egui/glow (`src/app`). The ribbon follows Creo's layout. Specialised tools live on the *Anwendungen* tab (`app/apps.rs`).
- **Headless access**:
  - `mcp.rs`: MCP server with tools for parts, export and mass properties.
  - `src/bin/solidwork-cli.rs` (new).
- **Native format**: `.swprt`, which is JSON (`ModelData`). New fields need `#[serde(default)]`, which serves as the backward-compatibility mechanism.
- **Generators**: write ordinary feature trees, so their output is editable CAD geometry. Generated parts carry `apps.generator` (spec and feature ids) and mirror the spec as model parameters. `eng::generators::rebuild` re-runs them in place.

## 2. Engineering tools

### Component generators (`src/eng/generators.rs`, UI: Anwendungen ▸ Engineering, CLI: `generate`, MCP: `generate_component`)

| Feature | Status | Notes |
|---|---|---|
| Spur gears (involute, profile shift) | Verified | Volume equals the exact involute polygon area × width (tests/engineering.rs). Parameter rebuild keeps user features. Below the base circle the flank is radial, with no trochoid fillet. |
| Internal gears | Verified | x = 0 only. Volume is checked exactly. |
| Rack | Verified | ISO 53 profile. |
| Compression springs | Verified | Helical sweep. Volume checked by Pappus. Ends are not closed or ground in the geometry; the spring calculation accounts for them. |
| Shafts (stepped, chamfers) | Verified | Revolve. Volume checked against cylinders and frustums. |
| Helical gears | Verified | New general feature *Verdrehung* (twist) on extrudes (UI: Profil ▸ Optionen). The twist follows `BREITE` through a parameter expression. Volume equals A·b; the twist works for flipped and symmetric depths; a twist together with a taper is refused. |
| Bevel, worm gears | Not started | Need a spherical involute (bevel) or a helicoid (worm). |
| Planetary systems | Verified | Assembly: sun, N planets and ring, tooth phases from rolling the pitch circles. Checks: no interference; meshing pairs at distance 0; a half-tooth mis-phase is detected. Coaxial, assembly and neighbour conditions are validated. UI: calculation *planetary* ▸ *Als Baugruppe erzeugen*. CLI: `generate planetary`. Optional backlash per gear. |
| Gear backlash | Verified | Tooth thickness allowance js per gear on the reference circle: the tooth gets thinner, the internal gear's space wider. Parameter `FLANKENSPIEL` in every gear generator. Planetary test: js = 0.1 per gear gives a flank gap of 0.094 mm, which is jt·cos α/2, to within the chord error. |
| Deep groove ball bearings | Verified | Envelope d × D × B entered from the catalogue (no invented standard sizes). Balls (Dw = 0.3·(D − d)), count and raceways are a display model, labelled as such. Volume checked analytically (Pappus and spheres). |
| Extension / torsion spring geometry | Not started | Calculations exist. |
| Roller / thrust bearings, bearing size tables | Blocked | Need dimension tables (ISO 15 / ISO 104) from a licensed source. The ball bearing generator above takes catalogue dimensions as input instead. |
| Roller chain sprockets | Verified | ISO 606 tooth form from the profile formulas (ri, α, re, da, df), using the middle of each limit range. Chain pitch and roller diameter are entered from the chain catalogue. Tests: roller seat at exactly ri; tip and root diameters exact; volume matches the profile's area. Calculation *sprocket* lists all limits. CLI: `generate sprocket`. |
| Timing belt pulleys | Blocked | GT2, GT3 and HTD tooth profiles are Gates proprietary. Trapezoidal profiles (ISO 5294: MXL, XL, L, H) need verified dimensions from the standard, which are not available here. The belt calculation (length, wrap) exists. |
| Couplings, V-belt pulleys, cams | Not started | V-belt groove dimensions need ISO 4183 / DIN 2211 tables (licensed). |
| Lead screws, ball screws, linear motion, hinges | Not started | |
| Fasteners | Existing | `model::fastener`: ISO coarse screws. `library::nut`: ISO 4032. |
| Internal/external threads | Existing | Cosmetic threads and helical cuts (`Thread`, `Helix`). |

### Engineering calculations (`src/eng`, UI, CLI `calc`, MCP `engineering_calc`)

Every report shows its formulas, units, the standard it follows, assumptions and warnings, and flags estimates.

| Feature | Status | Reference checked |
|---|---|---|
| Spur gear pair geometry, centre distance with shift, contact ratio | Verified | Contact ratio εα checked by hand calculation; inv/inv⁻¹ checked to 1e-12. |
| Lewis tooth bending (estimate) | Verified | Shigley Table 14-2. |
| Planetary conditions and ratio (Willis) | Verified | Coaxial, assembly and neighbour conditions. |
| Compression / extension / torsion springs (EN 13906-1/-2/-3) | Verified | Rate, stresses, block length, buckling. |
| Bolt preload and tightening torque (VDI 2230-1) | Verified | M10 8.8 at μ 0.12: FMzul 29.6 kN, matching the VDI table. |
| Bearing life (ISO 281, a1) | Verified | |
| Shaft bending, torsion, von Mises, twist, minimum diameter | Verified | |
| Torque, power and speed; belts; roller chains | Verified | |
| Sheet metal bend allowance and deduction, K-factor (DIN 6935), minimum radius check | Verified | |
| Units: metric and imperial with dimension check | Verified | Exact conversion factors. |
| Mass, volume, area, CoG, inertia | Existing / Verified | `model::massprops`: exact on analytic surfaces. |
| Principal axes | Existing | `kernel::topology::sym_eigen3` in the analysis UI. |
| Distance, angle and radius measurement; minimum wall thickness | Existing | `app/analysis.rs`. |
| Interference detection | Existing | `model::assembly::interference`. |
| Tolerance stack-up | Existing | `apps::stackup`: worst case, RSS and Monte Carlo. |
| Clearance analysis | Verified | `model::assembly::clearance`, built on the new exact `TriangleTree::min_distance` (branch and bound; vertex–triangle and edge–edge distances). Face gap 1.5 mm and edge gap 5 mm are exact to 1e-9. UI: Baugruppe ▸ Analyse ▸ *Spielanalyse*. |
| Material property database | Tested | `eng::materials`: 13 records, each value cited to a standard or reference:<br>• S235/S275/S355 (EN 10025-2, EN 1993-1-1/-1-2)<br>• 1.4301 (EN 1993-1-4, EN 10088-1)<br>• EN AW-6061/6082 T6 (EN 1999-1-1)<br>• spring wire (EN 13906-1)<br>• pure Al/Cu/Ti/Mg (CRC)<br>• float glass (EN 572-1)<br>• C24 timber (EN 338)<br>Unknown values stay empty. User records go in `materials.json` and must give a source; they are validated, including the consistency of E, G and ν. UI: Engineering ▸ Werkstoffe (assign density to the part). CLI: `materials`, `materials --import`, `massprops --material`. |
| Plastics (PLA, PETG, ABS, ASA, TPU, PA), composites, rubber | Blocked | Properties depend on manufacturer and grade, and no standard gives design values. Import them from manufacturer datasheets as user records. |

### Structural / sheet metal

| Feature | Status | Notes |
|---|---|---|
| Sheet metal: wall, flange, bend, reliefs, punch, form, flat pattern, DXF | Existing | `model::sheet`, tests/sheetmetal.rs. |
| Hems (Saum) | Verified | Open (gap g, inner radius g/2) and closed (gap 0), with insets; edge picking as for flanges. Tests: height t + g + t; fold sticks out by r + t; flat length 50 + BA(180°) + leg; volume equals t × flat area. UI: Blech ▸ Wände ▸ Saum. |
| Jogs (Absatz) | Verified | Two opposite bends with the run L = (h − 2(r + t/2)(1 − cos θ))/sin θ. Offset h is measured between the sheet planes; up or down. Tests at 30°, 45° and 90°: height h + t exact; flat pattern unchanged; offset below the minimum refused. UI: Blech ▸ Biegungen ▸ Absatz. |
| Contour flanges, corner reliefs, closed corners | Not started | |
| Weldments | Existing | `model::weld`, `apps::weld`. |
| Frames, extrusion profiles, cut lists, gussets, end caps | Not started | |
| Pipe/tube routing, hydraulic/pneumatic circuits, cable harness | Not started | |
| PCB enclosure generation | Existing | `pcb::enclosure`. |

## 3. Asset and component library

| Feature | Status | Notes |
|---|---|---|
| Boards (Raspberry Pi, Orange Pi, microcontrollers), electronic parts | Existing | `model::library`, `pcb::devices`. |
| Standards-based families (ISO/DIN/ANSI/…): screws, nuts | Existing (partial) | ISO 261 / ISO 273 / ASME B1.1 tables in `model::threads`. |
| Bearings, washers, pins, retaining rings, O-rings | Blocked | Dimension tables have to come from licensed standards or manufacturer data; none are in the repository. |
| Asset browser infrastructure: metadata index, lazy geometry, favourites, collections, remote repositories | Not started | |

## 4. Rendering and visualization

| Feature | Status | Notes |
|---|---|---|
| Shaded, edges, wireframe, hidden line, transparency | Existing | glow viewport. |
| Section views, draft/curvature analysis | Existing (partial) | `app/analysis.rs`. |
| Ray-traced still rendering | Existing | `apps::raytrace` (Render Studio). |
| PBR viewport, HDRI, multi-viewport, animation timeline, EXR/TIFF/WebP output | Not started | |

## 5. File formats

| Format | Import | Export | Notes |
|---|---|---|---|
| STEP AP214 | Existing / Verified | Existing / Verified | Exact analytic surfaces; cubic B-spline intersection curves (tests/step_exact.rs, tests/exact_booleans.rs). |
| STL, OBJ | Existing | Existing | Imported meshes stay mesh import features, not exact solids. |
| 3MF, PLY, VRML, glTF | — | Existing | |
| DXF (ASCII and binary) | Existing | Existing | 2D. |
| PDF, SVG | — | Existing | Drawings. |
| KiCad | Existing | Existing | PCB. |
| IGES, BREP, IFC, SAT, Parasolid, JT, DWG | Not started | | DWG: no permissively licensed reader; the ODA SDK is commercial (blocked). Parasolid and JT: proprietary SDKs (blocked). |
| SolidWorks, Inventor, CATIA, NX, Creo native files | Blocked | | Undocumented proprietary formats with no licensed SDK. Exchange goes through STEP. |
| CLI batch conversion | Tested | | `solidwork-cli convert` (tests/cli.rs). |
| Crash-safe saving | Tested | | `model::fileio::write_atomic` (temporary file, fsync, rename) for parts, assemblies, drawings, UDFs and MCP saves. |

## 6–7. Project management, PDM, collaboration

| Feature | Status | Notes |
|---|---|---|
| Project container | Tested | `pdm::Project`: a folder with `solidwork-project.json` and a `.vault`. Projects are found from subfolders. |
| Revisions | Tested | Content stored deflated and named by SHA-256 (identical content is stored once). Every load checks the hash, so damage is detected (`verify`). History shows user, size, comment and release flag. Restore any revision. |
| Check-out / check-in | Tested | Lock files created with O_EXCL: of 8 users racing for one file, exactly one wins. The manifest is only rewritten under a project lock and by atomic replacement: 7 parallel check-ins lose no revision. A file that is not checked out is read-only, and `write_atomic` refuses to replace read-only files, so saving from the app cannot bypass the check-out. Undo check-out restores the last revision. |
| Lifecycle | Tested | In work → released (frozen) → revise. Release is refused while the file is checked out or differs from its last revision. |
| Interfaces | Tested | CLI `solidwork-cli project init/add/checkout/checkin/undo/status/history/restore/release/revise/verify`. App: Engineering ▸ Projekt for the open file. |
| Multi-user over a network share | Implemented | The locks and manifest work on a shared folder as long as the file system supports O_EXCL creation and atomic rename (local disks, SMB 3, NFSv4). Not tested on network file systems. |
| Where-used / references between assemblies and parts, approval workflows, roles | Not started | |
| Collaboration server (real-time co-editing, comments, permissions) | Not started | Needs a server component; stays a separate crate. |

## 8. Developer and automation features

| Feature | Status | Notes |
|---|---|---|
| MCP server (AI assistants) | Existing | Now with `engineering_calc`, `generate_component` and `rebuild_component`. |
| Headless CLI (`solidwork-cli`) | Tested | Commands: calc, generate, rebuild, info, massprops, validate, convert, run, tools. Supports `--json` and `--imperial`. Exit codes: 0 OK, 1 runtime, 2 usage, 3 invalid input, 4 validation problems. |
| Workflow scripts (`run`) | Tested | A JSON list of MCP tool calls and calculations that stops at the first failing step. |
| Python scripting, plugins, node editor, macro recording | Not started | Python needs an embedded interpreter (PyO3 with a bundled CPython; PSF licence, compatible). Plugins need an isolation design first (WASM recommended). |

## 9. Performance

- Fixed a quadratic slowdown in STEP export (55 s → 0.26 s; see the baseline above).
- Startup and RAM: see the baseline above. Large-assembly benchmarks are still missing.

## Additive manufacturing platform

Tracked separately in [IMPLEMENTATION_STATUS.md](IMPLEMENTATION_STATUS.md) (platform spec) and
[SLICER_ADVANCED_LEDGER.md](SLICER_ADVANCED_LEDGER.md) (advanced slicing IDs).

## Next steps (in order)

1. Import of IGES (5.3, public specification) and STEP AP242 PMI.
2. Sheet metal: corner reliefs and contour flanges.
3. PDM: where-used across assemblies, references followed when checking in an assembly.
4. Large-assembly benchmark (hundreds of components) and level-of-detail display.
