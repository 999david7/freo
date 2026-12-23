# Transient heat conduction in Live-Simulation

**Scope** — one homogeneous, isotropic solid with constant conductivity, density and specific heat. Loads and ambient temperatures are constant in time. The solver is numerically verified on the reference problems below. No experimental validation or certification is claimed. A successful solve checks the algebraic residual and global power balance. It cannot certify mesh or time accuracy for your part.

## Run a study

1. Open [the supplied wall](../examples/thermal_wall.swprt) to run a configured study, or open a closed part in a build of SolidWork containing this change. In **Live-Simulation** choose **+ → Instationäre Wärmeleitung**. Double-clicking the study or choosing **Zeitverlauf** opens its settings.
2. Select a material, initial temperature in °C, step size in seconds and number of steps. A uniform **Volumenquelle** in W/m³ adds power throughout the occupied mesh. Negative values remove heat. Choose **Übernehmen** to commit all changes as one undoable edit.
3. Pick faces for **Temperatur** (°C), **Konvektion** (W/(m² K) and ambient °C), **Wärmestrom** (total W over all chosen faces) or **Wärmefluss** (W/mm²). Positive applied power enters the part. Other faces are insulated. A transient insulated body needs no thermostat. In the interactive workspace, a source or a face condition starts the worker.
4. Inspect the final surface temperature and heat flux at the indicated end time. The report plots the volume mean, with a value at each accepted step on hover. The HTML report gives the step table. The numerical CSV gives final nodal values, time and flux components. Check warnings and compare at least two mesh settings and two time steps at the same end time.
5. Save the part to retain the study. An older reader cannot solve the new study kind. Existing studies omit the new optional block. Results are session data unless exported.

### Reproduce from a terminal

From the SolidWork repository, use a new filename for the example. It builds a real extruded 20 × 10 × 10 mm part with one convective face and a uniform 2 W total heat source. The example runs each mesh three times.

```sh
cargo build --locked --bins --example heatbench
target/debug/examples/heatbench target/wall.swprt
target/debug/solidwork-cli --json heat target/wall.swprt study=1 fidelity=0.35 -o target/nodes.csv > target/history.json
cargo test --locked --test transient_heat --test thermal_workflow -- --nocapture
```

The command defaults to the active study and fidelity 0.35. Specify a unique study ID and a fidelity from 0 to 1 to reproduce a particular resolution. Changing fidelity changes the mesh budget. The CAD slider is session state. The CLI accepts native part files only. The JSON result includes the input file SHA-256, full study including the material snapshot, solver and schema versions, architecture, mesh counts and dimensions, signed powers, temperatures, residuals, iteration counts, warnings and elapsed time. Compare numerical history separately from run time. A nonzero exit indicates failure. A failed solve leaves any prior CSV untouched. Check the exit code before reading results.

For Rust callers, use `freo::sim::run::run_blocking(&SimInput)` or `spawn` with regenerated topology, a `Study` and fidelity. Check regeneration errors before passing the topology. For mesh-level work use `freo::sim::transient::solve` with a `Mesh` built by the mesh module, `ThermalIn`, `TimeInput`, one initial temperature per node, a cancellation/progress handle and an observer. The observer sees one scalar diagnostic record per accepted step. The final field is returned only on success.

## Formulation and units

The governing equation is ρc ∂T/∂t − ∇·(k∇T) = qᵥ. A film removes h(T − T∞) per unit area. Celsius differences equal kelvin differences. Internal coordinates are mm, time is s, and power is W. Convert k from W/(m K) by 10⁻³, h from W/(m² K) by 10⁻⁶, and volumetric capacity ρc and volumetric source qᵥ from per m³ by 10⁻⁹. Input surface flux already uses W/mm². Multiply computed flux in W/mm² by 10³ for kW/m².

On each affine 27-node, tensor-product quadratic Lagrange brick, form

- Cᵢⱼ = ∫ ρc NᵢNⱼ dV, the consistent capacity matrix
- Kᵢⱼ = ∫ k ∇Nᵢ·∇Nⱼ dV, the conduction matrix
- Hᵢⱼ = ∫ h NᵢNⱼ dA, the film matrix
- fᵢ = ∫ Nᵢqᵥ dV + ∫ Nᵢqᵢₙ dA + ∫ NᵢhT∞ dA.

Three Gauss points along each axis integrate the constant-property volume terms exactly up to roundoff. CAD surface terms use the existing clipped face integration for aligned triangles or subdivided projection for oblique triangles. Mesh occupancy approximates the tessellated solid. Source power uses occupied volume, not exact CAD volume.

Backward Euler solves (C/Δt + K + H) ΔT = f − (K + H)Tⁿ. Eliminate prescribed corrections, including the first-step jump from the initial field to the imposed temperatures. Later prescribed corrections vanish. The free system is symmetric positive definite for positive capacity and finite positive Δt with valid film integrals. The existing sparse system uses reusable faer Cholesky up to 65,000 free coordinates and diagonal-preconditioned CG above that threshold. A zero right-hand side needs no solve. The code reevaluates conduction in temperature differences to preserve the uniform state.

Recover reactions on constrained rows of CΔT/Δt + (K + H)Tⁿ⁺¹ − f. Storage integrates the temperature change with the volume shape integrals. The volume mean uses the same integrals. Report nodal extrema, not continuous interior extrema. Evaluate −k∇T at element nodes and average contributions from incident bricks. Surface colors and probes interpolate nodal data and use FP32 for display only. All solver and CSV calculations use FP64.

### Acceptance and limitations

- Each free solve requires recomputed relative residual ≤ 10⁻¹⁰. The summary gives total iterations and the worst step residual. Solver failure stops the study.
- Each step checks ε = Pᵥ + Pface + Pthermostat − Pfilm − Pstorage. Require |ε| ≤ 10⁻⁹ W + 10⁻⁷ S, where S sums absolute nodal storage contributions, applied nodal powers and net powers before reactions. This engineering guard allows summation error and cancellation. The absolute floor limits its usefulness at nanowatt scales. It is a global check. It cannot detect all compensating local errors.
- Each study stores the selected catalog record's source, grade, density, k and c. Only complete records are offered. Check the material's actual temperature range, product form and uncertainty against its source. Catalog metadata has not been independently audited. No assumed uncertainty bands are supplied.
- The GUI provides a uniform initial temperature. The low-level API also accepts nodal initial data. Constant steps are limited to 10,000. Only the final field and scalar history are retained. Cancellation is cooperative and may wait for a sparse factorization or mesh operation to return.
- Implicit stability does not ensure accuracy or monotonicity. Abrupt prescribed temperatures can produce spatial overshoot, especially with a consistent capacity matrix and a coarse mesh. Resolve diffusion lengths and repeat with smaller Δt and finer cells. Below-absolute-zero and nonfinite nodal temperatures fail the solve. No phase change, radiation, contact resistance, evolving properties, independently assigned component materials or transient mechanical feedback.
- The welded polygon check requires each edge exactly twice in opposite directions and positive total signed volume. This is conservative for T-junctions and does not prove absence of self-intersections or resolution of thin features. Face references must resolve and map to the mesh. Assemblies use the existing bonded approximation. No assembly-level transient verification is claimed.

## Verification matrix

The synthetic mesh tests use consistent mm–W–s coefficients. They do not assign those values to actual materials.

| Reference | Observable and acceptance | Evidence |
|---|---|---|
| Insulated cosine mode, length 1, diffusivity 1 | T = 20 + 10 cos(πx) exp(−π²t). At t = 0.1 and 24 axial elements, require orders 0.90–1.07 and final end error below 0.03 K | 8, 16, 32, 64 steps gave 0.215834, 0.110602, 0.056002, 0.028180 K. Mean drift below 2 × 10⁻¹¹ K |
| Spatial refinement | Compare the Q2 field against the continuum single-step solution with cosine amplitude 10/(1 + 0.1π²). Sample 32 midpoints per element. Require RMS order 2.8–3.2 and final error below 3 × 10⁻⁵ K | 4, 8, 16, 32 elements gave 9.932 × 10⁻³, 1.240 × 10⁻³, 1.549 × 10⁻⁴, 1.936 × 10⁻⁵ K |
| Independent insulated bodies | T − T₀ = qᵥt/(ρc) for heating, zero and cooling. Error below 10⁻¹¹ K and storage error below 10⁻¹¹ W | transient_heat, exact_insulated_heating_including_disconnected_regions |
| Prescribed wall temperature jump | Match the separate steady solver and exact flux within 10⁻⁹ in internal units. Integrated thermostat energy within 10⁻⁹ J of 2.5 J | transient_heat, imposed_jump_and_long_time_limit_agree_with_steady_wall |
| 1 W CAD wall with convective end | Long-time temperature within 10⁻⁸ K of 30 + 10(20 − x)/k for x in mm and k in W/(m K). Flux within 10⁻⁸ kW/m² of 10 | thermal_workflow, face_power_and_convection_have_correct_units_and_long_time_limit |
| Native part, worker and CLI | Exact JSON history agreement on the same build. Check source in W, volume conversion, final CSV, old studies, undo and superseded results | thermal_workflow |
| Failure paths | Reject invalid time, capacity, temperature, sources, missing properties, unsupported version, wrong loads, conflicting or missing references. Cancel after one accepted step | transient_heat and thermal_workflow |
| Sparse solver comparison | Solve the same insulated axial mode with 24 axial elements, then refine only the cross section to enter PCG. Require maximum difference below 10⁻⁷ K and residual ≤ 10⁻¹⁰ | 69,629 nodes, 11 PCG iterations, 6.710 × 10⁻¹¹ relative residual, 2.039 × 10⁻¹² K maximum difference |
| Supplied heated slab | Compare volume mean at 10 s against a 64-term eigenfunction solution. Require errors below 0.009 K at Δt = 0.5 s and 0.0045 K at 0.25 s, with ratio 1.95–2.05 | Analytical 22.71283547 °C. With 468 bricks the respective numerical means are 22.70469956 and 22.70875944 °C |

For the supplied wall, the x = 0 face is insulated and the x = L face exchanges heat with the initial-temperature ambient. On 0 ≤ x/L ≤ 1, use cosine modes with β tan β = hL/k. The mean rise is the sum of

```text
(qᵥ L²/k) (sin β / β)² (1 − exp(−β² k t/(ρc L²))) / [β² (1/2 + sin(2β)/(4β))]
```

over positive roots. The reference test computes the roots by bisection and uses SI values independently of the FEM conversions. This benchmark also shows why the small linear residual and energy balance cannot replace a time refinement study.

## Local performance and reproducibility • 2026-12-21

On arm64 macOS, rustc 1.100.0, optimized dev profile, the command `/usr/bin/time -l target/debug/examples/heatbench` ran three repetitions at each resolution. Timings cover meshing, boundary mapping, solving 20 steps, field recovery, display sampling and nodal table creation after regeneration. Peak resident memory for the six-run process was 110,624,768 bytes. Other local build activity may affect elapsed times.

| Fidelity | Bricks | Nodes | Median seconds | Max absolute imbalance (W) | Mean at 10 s (°C) |
|---|---:|---:|---:|---:|---:|
| 0 | 468 | 4,563 | 0.0601 | 5.107 × 10⁻¹⁴ | 22.7046995615 |
| 0.35 | 1,539 | 14,079 | 0.3754 | 8.527 × 10⁻¹⁴ | 22.7046995695 |

The package version changed from 1.4.0-beta.1.4 to 1.4.0-beta.1.5 during concurrent local work. The original targeted test run used the former. The latter built all binaries and the example, and produced the timings above. At fidelity 0.35, both builds produced a byte-identical nodal CSV and identical JSON study and numerical history for the supplied part. Only version, runtime and output path differed. This comparison does not imply bitwise portability across CPUs or compilers.
