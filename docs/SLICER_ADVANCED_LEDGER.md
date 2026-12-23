# SolidWork Slicer – Advanced Slicing Ledger

Status of every feature ID of the *Advanced Slicing Implementation Specification*.
Code: `src/slicer/advanced/` (engine), `src/slicer/plan.rs` (per-layer hooks),
`src/slicer/gcode.rs` (writer), `src/app/print_advanced.rs` (UI).
Tests: unit tests in each module (`cargo test --lib slicer::advanced`) and end-to-end
`tests/slicer_advanced.rs`; every end-to-end test parses the G-code back and compares the
extruded filament with the internal path model (tolerance 0.2 %).

**Status words.** *Done* = implemented, opt-in, tested in software. *Partial* = a real but
reduced version; the limitation is stated. *Not implemented* = no code path; nothing in the UI
pretends otherwise. *Blocked* = needs hardware, firmware or data this repository does not have.
**Nothing here is hardware-validated**: no physical print was made for any feature. The
"Physical coupon" column names the print that would validate it.

Settings live in `Process::adv` (`settings.rs`, schema `ADV_VERSION = 1`, `#[serde(default)]`,
so older profiles load unchanged). With everything off, `pipeline::plan` takes the fast path to
the unchanged planar planner (test `planar_cube_unchanged_by_the_advanced_block`).

## A – Advanced slicing

| ID | Feature | Status | Where | Tests | Limitations | Physical coupon |
|---|---|---|---|---|---|---|
| A01 | Non-planar top surfaces | Done (experimental, gated) | `nonplanar.rs` | `nonplanar_top_follows_a_dome`, `nonplanar_refuses_…` | Conservative axisymmetric head model; only up-facing regions ≤ `np_max_angle`; regions the head would hit stay planar with a named warning | Dome 40 × 40 mm, 2 mm rise |
| A02 | Curved layers | Done (experimental, gated) | `warp.rs` (Curved) | `curved_layers_follow_the_top` | Height field smoothed until slope ≤ `warp_max_slope`; supports/brim/skirt off in warped space | Saddle |
| A03 | Adaptive layer height | Done | `adaptive.rs` (cusp height, Dolenc & Mäkelä 1994) | `adaptive_layers_follow_the_slope` | Global per layer, not per region | Cone + cube |
| A04 | Variable line width (gap fill) | Done | `walls.rs` gap_regions/medial, `Role::GapFill` | `gap_fill_fills_thin_walls` | Medial axis by cross-sections along the principal axis: best for elongated gaps, branched gaps get the longest chords only | Thin-wall coupon 1.0/1.1/1.9 mm |
| A05 | Multi-axis (5-axis) | Not implemented | – | – | Five-axis kinematics only gates/warns; no tilted tool orientations, no IK, no post-processor | – |
| A06 | Continuous Z | Partial | spiral vase (existing) + conical/curved warps | existing vase tests | No continuous-Z for arbitrary multi-wall parts | Vase |
| A07 | Spiral vase | Done (pre-existing) | `plan.rs` | `tests/slicer.rs` | – | Vase |
| A08 | Regional modifiers | Done | `settings.rs` Modifier, `patterns::sparse_layer` | `advanced_infill_and_modifiers_slice`, `modifier_precedence` | Modifiers act on sparse infill only (walls/shells unchanged); box/sphere/cylinder | Cube with solid core |
| A09 | Local layer subdivision | Done | `plan.rs` (outer sublayers) | `sublayers_split_shallow_outer_walls` | Outer wall only; sublayer loops printed before the other walls | 14° cone |
| A10 | Interlocking layers | Done via B02 | `walls.rs` brick | see B02 | – | – |
| A11 | Hybrid (planar + non-planar) | Done | A01 keeps planar body, conformal top | A01 tests | – | – |
| A12 | Stress-oriented slicing | Partial | C01 stress lines | `stress_lines…` | Infill only; layers stay planar | – |

## B – Layer strategies and toolpaths

| ID | Feature | Status | Where | Tests | Limitations |
|---|---|---|---|---|---|
| B01 | Conical slicing | Done (experimental, gated) | `warp.rs` (z' = z − r·tanα) | `conical_layers_need_a_capable_head` | Needs measured head; slope and collision checks reject, never clip |
| B02 | Brick layers | Done | `walls.rs` brick/apply_brick | `brick_layers_shift_every_other_inner_wall`, `brick_offsets` | Odd inner loops shifted by h_next/2, flat bottom/top, works with varying layer heights |
| B03 | Arc overhangs | Done | `walls.rs` arc_fronts (after S. McCulloch's arc-overhang method, 2022; re-implemented, no code copied) | `arc_overhangs_replace_the_bridge_where_anchored`, `arcs_grow_from_the_anchor` | Fronts are offset rings of the anchor, not true arcs centred per segment; pieces > `arc_max_area` fall back to bridges |
| B04 | Non-planar ironing | Done | `nonplanar.rs` (np_ironing) | A01 test | Only on accepted non-planar regions |
| B05 | Freeform slicing | Not implemented | – | – | – |
| B06 | Multi-directional | Not implemented | – | – | Needs multi-axis (A05) |
| B07 | Continuous toolpath | Partial | infill connect (existing), compression H09 | – | No Eulerian whole-layer path |
| B08 | Support-free orientation | Done (analysis) | `engineering::orientations` | engineering tests | Suggests orientations; does not rotate automatically |
| B09 | Belt printing | Done (experimental, gated) | `warp.rs` (belt shear) | `belt_printing_needs_a_belt_machine` | Requires Belt kinematics; untested on hardware |
| B10 | Sequential printing | Done | `sequential.rs`, pipeline, writer lift | `sequential_prints_object_by_object`, `split_and_arrange` | Convex-hull clearance vs. carriage radius; gantry height from the printer dialog (user-measured) |

## C – Infill

| ID | Feature | Status | Notes |
|---|---|---|---|
| C01 | Stress-based | Done | CSV stress field (x,y,z,σ…) → principal-direction streamlines (Jobard & Lefer 1997); fallback parallel lines in gaps; no FEA solver inside |
| C02 | Adaptive density | Done | density fields (linear, wall distance, stress) quantised to 6 levels |
| C03 | Gyroid | Done (pre-existing) | – |
| C04 | TPMS (Schwarz P/D, Neovius) | Done | marching squares on the implicit; cell size calibrated to density (test within 12 %) |
| C05 | Voronoi | Done | deterministic seed; reproducibility test |
| C06 | Branching | Not implemented | – |
| C07 | Gradient | Done | = C02 linear/wall-distance |
| C08 | Topology-optimised | Not implemented | needs an optimiser |
| C09 | Curved infill | Partial | TPMS/equation curves; no curved-layer infill |
| C10 | Lattice | Done | strut sections per layer (cubic + diagonals) |
| C11 | Directional | Done | – |
| C12 | Custom equation | Done | sandboxed parser `expr.rs` (512 chars, 256 nodes, depth 32, no I/O, no loops) |
| C13 | Auxetic | Done | re-entrant honeycomb, density-calibrated |
| C14 | Hybrid | Done | Z bands (`infill_bands`) choose pattern per height |

## D – Surface

| ID | Feature | Status | Notes |
|---|---|---|---|
| D01 | Scarf seams | Done | ramp from `scarf_start·h` to h, overlap at complementary height; volume test within 3 % |
| D02 | Fuzzy skin | Done (pre-existing) | – |
| D03 | Texture displacement | Done | brushed/woven/knurl/ripple, displacement along the normal |
| D04 | Directional textures | Done | brushed angle |
| D05 | Image textures | Done | PNG/JPEG via existing `image` dependency, bilinear; missing file = error |
| D06 | Engraving | Done | negative depth, limited to half the line width |
| D07 | Adaptive ironing | Partial | direction along each top piece's long axis, narrow pieces skipped; flow not adapted |
| D08 | Seam hiding (scored) | Done | weighted visibility/concavity/travel cost |
| D09 | Staggered seams | Done | – |
| D10 | Surface compensation | Done | XY shrink (G04) + hole compensation (G11) |

## E – Supports

| ID | Feature | Status | Notes |
|---|---|---|---|
| E01 | Organic supports | Done (pre-existing tree supports) | – |
| E02 | Non-planar supports | Not implemented | – |
| E03 | Adaptive support density | Done | dense within 3 layers under an interface, sparse below (grid supports) |
| E04 | Breakaway interfaces | Partial (pre-existing interface + Z gap) | – |
| E05 | Floating detection | Done (pre-existing) | – |
| E06 | Auto support painting | Partial (pre-existing paint marks) | – |
| E07 | Hybrid supports | Not implemented | – |
| E08 | Minimal contact | Partial | interface lines twice as far apart and kept off the edges |
| E09 | Bridge-oriented | Done (pre-existing smart bridges) | – |

## F – Multi-material

| ID | Feature | Status | Notes |
|---|---|---|---|
| F01 | Gradient colour / dithering | Blocked | needs a mixing hot end (`MachineCaps::mixing`); no fake dithering offered |
| F02 | Material interlocking | Not implemented | setting exists but has no effect yet; UI does not show it |
| F03 | Flexible–rigid | Partial | via modifiers + tool; no special bonding geometry |
| F04 | Functional placement | Partial | modifiers assign a tool to sparse-infill regions; walls stay T0 |
| F05 | Purge to infill / object | Partial | flush into the new tool's sparse infill, accounted; **no wipe tower**, remainder reported as unflushed |
| F06 | Tool ordering | Done | fewest changes per layer |
| F07 | Per-tool settings | Partial | temperature and flow per tool |
| F08 | Compatibility analysis | Done | known pairs Good/Poor/Support; others "unbekannt" |
| F09 | Multi-nozzle sync | Not implemented | – |

## G – Engineering

| ID | Feature | Status | Notes |
|---|---|---|---|
| G01 | FEA import | Partial | stress CSV import only (no mesh/FEA formats) |
| G02 | Thermal simulation | Partial | lumped convective layer model (indicator, not a simulation) |
| G03 | Warping prediction | Partial | ε·L shrink estimate, risk level |
| G04 | Shrinkage compensation | Done | XY/Z scaling about the part centre |
| G05 | Adhesion analysis | Partial | bond index from interface temperature |
| G06 | Collision prediction | Done | deposit-grid head envelope check for every non-planar point |
| G07 | Auto orientation | Done (suggestions) | – |
| G08 | Centre of gravity | Done | from extruded volume |
| G09 | Target weight | Done | secant solve on infill density |
| G10 | Target strength | Not implemented | needs a validated strength model |
| G11 | Tolerance (hole) compensation | Done | holes grow by `hole_comp` |
| G12 | Failure prediction | Partial | risk indicators (warping, weak interfaces, layer time) |

## H – Motion and G-code

| ID | Feature | Status | Notes |
|---|---|---|---|
| H01 | Arc fitting | Done, gated | G2/G3 only with `caps.arcs` (Klipper `[gcode_arcs]`, Marlin `ARC_SUPPORT`, RRF/Bambu); tolerance on points and chords |
| H02 | Splines | Not implemented | no common firmware target |
| H03 | Dynamic acceleration | Done (heuristic) | by mean segment length, never above machine max or the outer-wall/top value |
| H04 | Volumetric flow limit | Done | per segment, real cross-section |
| H05 | Adaptive pressure advance | Done, gated | needs ≥ 2 user-measured (flow, PA) points; off on Bambu (firmware compensates – no double compensation) |
| H06 | Dynamic cooling | Done | full fan on walls shorter than 20 mm |
| H07 | Collision-aware travel | Done | on layers with per-point Z: no diagonal travel, across at the highest point (+ clearance over higher material) |
| H08 | Thermal ordering | Done | island order |
| H09 | G-code compression | Done | merges collinear moves of one bead (5 µm) |
| H10 | Sandboxed scripting | Partial | sandboxed expressions only (C12); no post-processing scripts |
| H11 | Real-time adaptive | Blocked | needs sensor feedback from firmware |
| H12 | Selective reprinting | Blocked | resuming needs safe Z homing over a printed part; not written to avoid crashing the nozzle |

## I – Flagship deeper versions
I01 (non-planar) = A01 + B04 + G06; I02 (brick) = B02; I03 (arc overhang) = B03; I04–I06 (multi-axis, topology-optimised infill, closed-loop printing) not implemented (see A05, C08, H11).

## Supported machine matrix

| Capability | Klipper | Marlin | RepRapFirmware | Bambu |
|---|---|---|---|---|
| Planar features (A03, A04, A08, A09, B02, B03, C*, D*, E03, G*) | yes | yes | yes | yes |
| Non-planar / conical / curved (A01, A02, B01) | with measured head | with measured head | with measured head | with measured head |
| G2/G3 (H01) | with `[gcode_arcs]` | with `ARC_SUPPORT` | yes | yes |
| Adaptive PA (H05) | `SET_PRESSURE_ADVANCE` | `M900 K` | `M572` | refused |
| Multi-tool (F04–F08) | `T<n>`, `M104/M109 T` | same | same | refused (AMS sequence not written) |
| Sequential (B10) | gantry/carriage values required | same | same | same |
| Belt (B09) | Belt kinematics only | same | same | – |

## Tolerances
Round trip (G-code E vs. model) 0.2 %; arc fit `arc_tolerance` (default 0.02 mm) on points and
chord sagitta; collision threshold 0.1 mm intrusion; compression 0.005 mm; TPMS/Voronoi/auxetic
density within 12 %; scarf volume within 3 %.

## Sources and licences
All algorithms re-implemented from publications; no third-party code copied, no new dependency.
Dolenc & Mäkelä 1994 (cusp height); Ahlers et al. 2019 (non-planar top layers);
Jobard & Lefer 1997 (evenly spaced streamlines); Schoen 1970 / Neovius 1883 (TPMS);
Andrew 1979 (monotone-chain hull); S. McCulloch 2022 (arc overhang concept).

## Performance (slice + G-code, `dev` profile with optimisation, this Mac, single run)

| Case | Time | Moves |
|---|---|---|
| Cube 30 mm, planar (fast path) | 27 ms | 8 644 |
| Cube 30 mm, gap fill + scarf + scored seams | 110 ms | 28 169 |
| Cube 30 mm, Schwarz D infill | 97 ms | 54 899 |
| Cube 30 mm, brick layers (3 walls) | 21 ms | 10 515 |
| Cylinder Ø30, arcs + compression | 92 ms | 39 896 |
| Cone Ø40 × 20, adaptive layers | 81 ms | 28 850 |
| Dome 40 mm, planar | 44 ms | 10 783 |
| Dome 40 mm, non-planar top | 3 045 ms | 30 401 |

The non-planar case is dominated by the deposit-grid collision check (every conformal point
against the head envelope); it runs once in the planner and once in validation.
