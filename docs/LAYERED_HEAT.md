# Steady heat conduction through multiple CAD bodies

**Verification status** — Numerical comparisons with closed-form solutions. No experimental validation or certification. The study is a three-dimensional, steady Fourier conduction solve for 2–32 rectangular bodies with constant isotropic conductivity. Each adjacent pair must share its entire cross section and have ideal thermal contact. Side loads can produce a three-dimensional field.

## Run the workflow

1. Open [the steel and copper example](../examples/layered_wall.swprt) and choose **Live-Simulation**. To start from another part, create separate solid bodies that form a stack along X, Y or Z. Choose **+ → Wärmeleitung in Schichten**. A union removes the internal material boundary.
2. Open **Schichten**. Check the body numbers and persistent IDs, select each material, and enter an optional constant volumetric source in W/m³. Positive values add heat. The catalog source and material grade are available on hover. Check **Ideal und vollflächig** only if a shared interface temperature is appropriate. Choose **Übernehmen**. The settings commit together and can be undone.
3. Pick **exterior** faces. Apply **Temperatur** in °C, **Konvektion** in W/(m² K) with ambient °C, **Wärmestrom** in W total over the selected faces or **Wärmefluss** in W/mm². Positive input adds heat. All other surfaces are insulated. Supply a temperature or positive film coefficient to set an absolute reference.
4. Inspect the temperature and nodal mean heat flux. Open **Simulationsbericht** to compare temperatures and powers at each interface. Each pair of powers is ordered by increasing coordinate. The first is leaving the low-coordinate layer, the second entering the high-coordinate layer. Both are positive along the indicated axis. In **Simulate**, compare interface temperature, power and mismatch across mesh settings. Review the warnings and refine before using a result.
5. Save the part to persist the study and its material snapshots. After adding or deleting bodies, use **Körperzuordnung aktualisieren**, review the assignments and confirm contact again. A new body starts with a catalog default. Check all assigned values, applicability ranges and face references after edits.

Only native multibody parts are supported. The assembly union used for other studies cannot supply the separate material regions. The workflow excludes gaps, overlap, partial contact, inclined interfaces, finite thermal contact resistance, phase change, radiation and transient storage. A failed geometry or material check produces no new field. Legacy studies omit the optional layers block. A reader must support the new study kind to load this study.

## Reproduce locally

Run from the SolidWork source tree with the locked dependencies available locally. Use a fresh path for the optional generated part. The example runs each grid three times and checks both powers and temperature before writing the file.

```sh
cargo build --locked --offline --bins --example layerbench --example heatbench
target/debug/examples/heatbench
target/debug/examples/layerbench target/check-wall.swprt
target/debug/solidwork-cli --json heat examples/layered_wall.swprt study=1 fidelity=0.35 -o target/nodes.csv > target/report.json
cargo test --locked --offline --test layered_heat -- --nocapture
```

The CLI defaults to the active study and fidelity 0.35. The JSON includes the file digest, run version, exact study, material snapshots, region volumes, mesh counts, interface area, mean temperature, one-sided powers, algebraic residual, iteration count, external powers, imbalance, warnings and elapsed time. The CSV contains x, y, z in mm, T in °C and the magnitude of the nodal mean flux in kW/m². Shared-node averaging smooths tangential jumps. Use the independent one-sided integrations for normal power. A successful command returns zero. Avoid interpreting an older CSV after an error.

Rust callers capture `freo::sim::layers::Bodies::capture(&model)` from the same regenerated part as `SimInput.topo`. Pass it to `run_with_bodies` or `spawn_with_bodies` in `freo::sim::run`. A bare display topology lacks material ownership. Each study stores per-body properties and provenance by ID. The first body has ID 0, and later IDs come from their creating features. Reordering the material records changes no assignments.

## Formulation and numerical safeguards

The equations are **q = −k ∇T** and **∇·q = s**. A film has outward flux h(T − T∞). Perfect contact enforces common T through shared degrees of freedom and continuity of normal flux in the weak form. The material coefficient is evaluated inside each element, including the prescribed-temperature lift, free-node stiffness and reaction recovery. A block is integrated once for each material region. All blocks use 27-node tensor-product quadratic bricks and 3 × 3 × 3 Gauss integration. A constant volume load uses the tensor product of [1, 4, 1]/6 times the element power. The steady solve uses only conductivity from the thermal material snapshot.

Internal length is mm. Multiply k in W/(m K) by 10⁻³, film h by 10⁻⁶ and source s by 10⁻⁹. For the display multiply W/mm² by 10³ to obtain kW/m². The solver uses f64 and renders f32. It subtracts a reference temperature, then uses sparse Cholesky up to 65,000 free coordinates and Jacobi-preconditioned conjugate gradients above that threshold. The linear solve targets a recomputed relative residual of 10⁻¹⁰. Invalid temperatures, nonfinite output or failed linear solves stop the run.

- Each disjoint body shell is checked for closure, orientation, planar box faces and positive signed volume matching its bounding box. The geometry tolerance is 10⁻⁹ times the largest part dimension in mm with a 1 mm floor. The CAD kernel has its own welding tolerance.
- Start at the requested grid density and increase the axial cell count until every layer spans a positive integer number of cells. The plane tolerance is 10⁻⁸ cell. Limits are 600 axial cells and 60,000 elements. A thin or incommensurate layer can fail at a particular setting. No mixture law is used. Each body is voxelized independently and checked against its full expected interval. Missing cells and multiple owners fail. Values within roundoff of grid planes are normalized in grid coordinates before ray testing.
- Integrate each side of an interface separately using the element gradient and its local k. A tensor Simpson rule integrates the Q2 trace and its normal derivative on each rectangular face. Temperature is area-averaged. Mismatch above 10⁻⁶ × (1 W + |P₁| + |P₂|) raises a refinement warning. One-sided gradient recovery need not balance exactly on a general coarse mesh.
- The global imbalance is applied power plus generated power plus thermostat reaction minus outward convection. The acceptance limit is 10⁻⁷ × (1 W + Σ|P_applied| + Σ|P_source| + |P_thermostat| + |P_film|). The sums cover nodal loads. Balance and residual alone do not measure error in the field.

## Analytical verification

The fixture has area A = 10⁻⁴ m², steel thickness 0.01 m with k₁ = 15 W/(m K), copper thickness 0.02 m with k₂ = 401 W/(m K) and ends at 100 and 20 °C. With insulated sides, **P = A(100 − 20)/(L₁/k₁ + L₂/k₂)** gives 11.1647331787 W. **Tᵢ = 100 − P L₁/(A k₁)** gives 25.5684454756 °C. The exact solution is piecewise linear. Reproducing it on multiple conforming grids checks material placement and integration. It does not establish a general spatial convergence rate.

| Check in tests/layered_heat.rs | Reference and acceptance |
|---|---|
| Series stack, material list reversed | Every node and mean interface T within 10⁻⁷ °C, each side within 10⁻⁷ W, imbalance below 10⁻⁸ W. Compare 18 × 5 × 5 and 24 × 8 × 8. |
| Source in steel, insulated left, right film at 20 °C and h = 1000 | 2 MW/m³ produces 2 W. Right surface 40 °C. Copper rises linearly toward the interface. Steel adds s(L₁² − x²)/(2k₁). Nodal tolerance 10⁻⁷ °C, two powers and film within 10⁻⁸ W. |
| Opposite direction | 3 W on the right or 0.03 W/mm² gives −3 W along X and a 120 °C interface. Power tolerance 10⁻⁸ W. |
| Parallel conduction | Through the 10 mm transverse span, the common 8 K/mm gradient gives 120 and 3208 kW/m² away from shared nodes. Flux tolerance 10⁻⁵ kW/m², normal power below 10⁻⁷ W. |
| Steel–copper–steel | Rotate the stack onto X, Y and Z. Both interfaces must match the three resistances in series within 10⁻⁷ W per side. |
| Invalid inputs and CAD workflow | Reject gaps, overlaps, thin and unresolved layers, reversed shells, mismatched sections, absent IDs, unconfirmed contacts, stale topology, interior loads and invalid data. Check worker invalidation, new-study settings, JSON parity and every exported CSV value. |

### Oblique exterior face on the existing single-material mesh

A 10 mm long wedge falls from 10 to 6.3 mm over 10 mm, with a 10 mm extrusion. CAD volume is 815 mm³. Its inclined face receives 0.02 W/mm² over 10√(10² + 3.7²) mm². The test integrates the absolute difference between the linear height and each voxel column. This symmetric difference detects errors that cancel in the total volume. It must decrease at each refinement and remain below 70 mm² times the grid spacing. Power tolerance is 10⁻⁹ W.

| Grid | Mesh volume (mm³) | Symmetric difference (mm³) | Integrated power (W) |
|---|---:|---:|---:|
| 5³ | 800 | 54.70810811 | 2.132510257889 |
| 10³ | 810 | 27.27837838 | 2.132510257889 |
| 20³ | 815 | 12.94594595 | 2.132510257889 |
| 40³ | 814.375 | 6.59577703 | 2.132510257889 |

## Local performance and regression record

SolidWork 1.4.0-beta.1.5 on arm64 macOS, 2026-12-21. The final example executables were linked with rustc against the same optimized Cargo-built library used in the regression run. Wall times include meshing, solution and display sampling after regeneration. Other local compilation was running. These observations are workload-specific.

| Grid | Nodes | Linear solver | Run times (s) | Absolute imbalance (W) |
|---|---:|---|---|---:|
| 18 × 5 × 5 | 4,477 | Cholesky | 0.0557, 0.0535, 0.0502 | 8.51 × 10⁻¹³ |
| 24 × 8 × 8 | 14,161 | Cholesky | 0.3238, 0.3145, 0.3253 | 4.58 × 10⁻¹² |
| 45 × 15 × 15 | 87,451 | PCG, 121 iterations | 1.8667 | 9.34 × 10⁻¹⁰ |

The six direct runs together peaked at 85,327,872 bytes RSS. The separate CLI run at fidelity 0.72 peaked at 110,723,072 bytes RSS and had a relative residual of 4.99 × 10⁻¹¹. Its larger one-sided absolute power error was 1.04 × 10⁻⁹ W. At fidelity 0.35 the maximum absolute temperature error over all 14,161 exported nodes was below 2 × 10⁻¹² K. The expected power and temperature were computed independently from the series formula. Reproduce the large check with the same CLI command and `fidelity=0.72`.

The selected library and integration suites passed 420 tests, including nine in layered_heat. The native app loaded the saved part and rendered the temperature field, setup dialog and power report in a local harness. The worker and headless command produced identical nodal values for the same saved study. The installed application was left unchanged.

```sh
cargo test --locked --offline --lib --test transient_heat --test thermal_workflow \
  --test simulation --test simulation_accuracy --test bonded_assembly \
  --test cli --test apps --test mechanism --test layered_heat
```
