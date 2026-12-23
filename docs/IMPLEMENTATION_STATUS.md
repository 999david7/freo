# Implementation status – Advanced Additive Manufacturing Platform

Tracks the platform specification ("SolidWork – Advanced Additive Manufacturing Platform",
§1–28) against the code. The advanced slicing features (IDs A01–I06) have their own per-ID
ledger in [SLICER_ADVANCED_LEDGER.md](SLICER_ADVANCED_LEDGER.md); the CAD/engineering roadmap
is in [IMPLEMENTATION_PROGRESS.md](IMPLEMENTATION_PROGRESS.md).

## States

| State | Meaning |
|---|---|
| Not started | no code |
| In progress | code exists, incomplete |
| Implemented | works, no automated test yet |
| Automatically tested | unit/integration tests pass |
| Numerically validated | tested against an analytic or reference solution with a tolerance |
| Physically validated | checked against prints or measurements – **nothing is in this state** |
| Experimental | opt-in, labelled in UI/CLI, not for production use |
| Hardware-dependent | needs hardware (camera, sensor, printer) that is not available here |
| Blocked | needs datasets, research or decisions that are not available |

No feature is marked "Physically validated": no printer, camera or measuring equipment was
available while this was written.

## §3 Geometry engine

| Feature | State | Where | Notes |
|---|---|---|---|
| STL / 3MF / OBJ / STEP import | Automatically tested | `slicer::mesh`, `slicer::modelfile`, `model::step_import` | existed before |
| Direct STEP/B-rep slicing (exact curves) | Not started | – | slicing goes through tessellation |
| Mesh analysis: boundary, non-manifold, flipped edges, degenerate/duplicate faces, components, holes, volume | Automatically tested | `slicer::meshfix::analyze` | CLI `mesh-check` |
| Self-intersection detection | Automatically tested | `meshfix::analyze` via `kernel::bvh::TriangleTree::self_intersections` | detected, not resolved |
| Self-intersection resolution | Not started | – | needs a robust mesh boolean union |
| Repair: weld, remove degenerate/duplicate, consistent + outward orientation, hole filling (ear clipping, fan fallback) | Automatically tested | `meshfix::repair` | CLI `mesh-check -o` |
| Wall thickness / minimum feature size | Automatically tested | `meshfix::thickness` | inward ray per triangle |
| Booleans | Automatically tested | `kernel::csg` (B-rep/polygon CSG) | existed before; not exposed on raw print meshes |
| Signed distance field | Numerically validated | `slicer::voxel::Sdf` | vs analytic box SDF, error < 0.36 mm at 0.5 mm cells |
| Hollowing (spherical erosion of slices) | Automatically tested | `voxel::hollow` | not yet a slicer setting |
| Insert pockets → pause detection | Automatically tested | `voxel::pockets` | gives the layer to pause before; existing `LayerEvent::Pause` emits it |
| Splitting / connectors | Not started | – | |
| Printability report (overhang, bridges, islands) | Automatically tested | existing plan diagnostics, `resin` islands | |

## §4 Manufacturing techniques and machine capabilities

| Feature | State | Where |
|---|---|---|
| Capability model + per-feature gates (Available / Experimental / Blocked) | Automatically tested | `slicer::advanced::machine` |
| Output bound to technology (no G-code for resin, no masks for FDM) | Automatically tested | `slicer::backend::check` |
| Non-planar, multi-tool, sequential, arcs, PA… | see ledger | `slicer::advanced` |

## §5 Physics

| Feature | State | Where | Notes |
|---|---|---|---|
| Accuracy levels with stated assumptions | Automatically tested | `slicer::physics::Level` | High/Research return an error, never a cheaper result |
| Lumped layer cooling (Fast) | Numerically validated | `physics::thermal` | equals closed-form exponential |
| 1D transient conduction through the stack (Standard) | Numerically validated | `physics::thermal` | steady state within 0.01 °C of the network solution, 0.4 °C of the continuum |
| 3D transient deposition FEM | Not started | – | `src/sim/fea.rs` has steady thermal FEM on CAD solids |
| Bridge sag (Euler–Bernoulli) | Numerically validated | `physics::bridge_sag` | scaling laws checked; effective modulus is an estimate |
| Shrink strain / warping | Implemented (formula) | `physics::shrink`, `advanced::warp` | adhesion not modelled |
| Residual stress, distortion prediction | Not started | – | |

## §6 VirtualPrint (digital twin)

| Feature | State | Notes |
|---|---|---|
| G-code preview, round-trip volume check, collision grid | Automatically tested | existing preview + `advanced::validate` |
| Thermal/mechanical replay of a print | Not started | needs §5 3D model |

## §7 Optimisation

| Feature | State | Where |
|---|---|---|
| Multi-objective search over layer height, walls, density, speed with constraints | Automatically tested | `slicer::optimize::run` |
| Pareto front (non-dominated sorting) | Automatically tested | `optimize::ranks` |
| Objectives from real slices (time, grams, cost) | Automatically tested | each candidate is sliced and written |
| Strength / quality | Implemented (indices) | Gibson–Ashby ρ^1.5 index and layer height, **not** predictions |
| UI | Not started | |

## §8 Materials

| Feature | State | Where |
|---|---|---|
| Engineering materials with mandatory sources | Automatically tested | `eng::materials` (existed) |
| Filament records with per-value provenance (estimated / manufacturer / measured) | Automatically tested | `slicer::matdb` |
| Measured values override estimates; CSV import | Automatically tested | `Db::import_measured`, `Db::all` |
| Versioned local DB, round trip | Automatically tested | `Db::load/save` |
| Recommendations with reasons | Automatically tested | `matdb::recommend` |
| Spools, batches, consumption | Automatically tested | `Db::consume` |
| UI and persistence file | Not started | |

## §9 Calibration

Existing calibration prints (`slicer::calibrate`, `zoffset`), adaptive PA from user-entered
points (ledger H03). Applying uncertain measurements or firmware changes: **not automated** –
values are entered by the user. Camera/sensor based calibration: Hardware-dependent.

## §10 Vision · §12 Farm · §17 LiveSlice

| Feature | State | Notes |
|---|---|---|
| Camera failure detection | Hardware-dependent | no camera; must stay local (no paid AI APIs) |
| Printer connections (OctoPrint, Moonraker, Duet, Bambu LAN) | Automatically tested | `slicer::network` (existed) |
| Farm queue, scheduling, multiple printers | Not started | |
| Credential storage in the OS keychain | Not started | tokens currently live in the settings file |
| LiveSlice (live corrections) | Not started | must be Experimental and off by default |

## §11 Visualisation

Existing colour modes (role, speed, width, flow, temperature, fan, nozzle Z, tool, …).
Stress/thermal overlays from §5: Not started.

## §13 Generative · §15 ForceFlow · §16 AdaptiveMatter

| Feature | State | Notes |
|---|---|---|
| Stress-field-driven density (from a field file) | Automatically tested | ledger E05/F06; field file is user supplied |
| FEA on the part feeding the slicer | Not started | `src/sim/fea.rs` exists; coupling not built |
| Topology optimisation / lattice generation | Not started | |
| Graded / multi-material property fields | In progress | density fields and modifiers exist (ledger) |

## §14 Layerless

Non-planar layers with a planar fallback: Experimental (ledger A-series). Fully layerless /
continuous deposition: Not started.

## §18 NodeSlice (node graph)

Not started.

## §19 Multi-technology backends

| Technology | State | Output |
|---|---|---|
| FDM/FFF | Production (Automatically tested) | G-code |
| MSLA | Experimental (Automatically tested) | SL1 archive, PNG stack – `slicer::resin`, CLI `resin` |
| DLP, Laser-SLA, SLS, MJF, Binder jetting, Material jetting, DED, L-PBF | Unavailable | refused by `backend::check` |

## §20 SDK / CLI / plugins

| Feature | State |
|---|---|
| CLI (`solidwork-cli`): calc, generate, convert, massprops, validate, project, **mesh-check**, **resin** | Automatically tested |
| MCP server (`src/mcp.rs`) | Automatically tested (existed) |
| Plugin system with filesystem / network / machine permissions | Not started |

## §21 HPC

Multi-threaded: SDF sampling, resin masks, optimiser candidates (`std::thread::scope`); the
existing slicer already runs in parallel. GPU, distributed: Not started.

## §22–24 Professional features, modules, UI

The advanced slicer tab has Basic / Advanced / Expert / Experimental levels (ledger). The
modules added here (meshfix, voxel, physics, optimize, matdb, resin) are reachable from code
and the CLI; their UI panels are Not started.
