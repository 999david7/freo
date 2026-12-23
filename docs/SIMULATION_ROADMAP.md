# SolidWork CAE roadmap

## Repository baseline • 2026-12-21

Working checkout based on 7f44878 with extensive local changes. Native arm64 macOS, rustc 1.100.0. No new dependencies. Warm locked offline dev build of library and binaries took 0.26 s. Baseline cargo test --lib --test simulation --test simulation_accuracy passed 354 + 16 + 6 tests. The isolated conduction_is_linear_between_two_temperatures test took 0.40 s wall and 139,968,512 bytes peak RSS with /usr/bin/time -l. These are local observations, not performance guarantees.

## Integration decisions

- Keep the existing Cargo workspace and freo::sim module. The existing faer sparse LLT and Jacobi PCG with true residual recomputation, glam FP64 vectors and tensor-product quadrature already meet this slice's needs. nalgebra, ndarray and sprs would introduce parallel representations. Rayon is unnecessary for the sequential time recurrence. Revisit parallel assembly or native solvers after profiling.
- Feature regeneration and B-rep tessellation produce Topology. ModelData.sims owns serializable studies and geometric face references. Assembly studies use a bonded union. Retain the existing Q2 voxel mesh and face quadrature, not the separate voxel8 optimization path. The egui Live-Simulation worker, viewport, probes, CSV and report remain consumers. No new GUI dependency in the numerical module.
- Reuse the sourced engineering material catalog for transient studies. Snapshot the values used, so another machine needs no local catalog edits. Keep legacy steady studies unchanged.
- Layered heat retains the native part’s separate regenerated shells, keyed by body ID. Per-region Q2 blocks share the sparse assembler. This requires explicit ideal contact and full-face geometric agreement. Assembly bonding is never used for this study.
- Prefer a distinct transient study kind so older readers cannot silently treat new problems as steady. The old study schema remains readable.

## Delivery sequence

0. Repository survey and baseline complete.
1. Completed for transient conduction. Reused the Q2 mesh, CAD unit conventions and linear algebra. Added implicit time integration, diagnostics and material checks.
2. Transient heat workflow complete for the [documented reference cases](TRANSIENT_HEAT.md). Headless execution, CAD study settings, final contours, export, numerical verification and benchmarks are implemented. The [steady multibody workflow](LAYERED_HEAT.md) covers aligned stacks with confirmed ideal interfaces. The broader structural and motion scope remains open. Audit existing static, modal, steady, mechanism and flow paths separately before extending their accuracy claims.
3. Structural and motion work next needs modal and dynamic convergence, constraints, then nonlinear material, contact, buckling and fatigue benchmarks.
4. Gate further CFD and aerodynamic work on conservation, grid convergence, supported flow regimes and rejection of unconverged states.
5. Extend thermal models, then electrical, acoustic, fracture and composite verification suites.
6. Verify conservative coupling, then sensitivity and optimization.
7. Connect manufacturing histories through the existing slicer and CAM modules.
8. Profile CPU and memory first. Benchmark Metal with error controls and independent distributed sweeps before domain decomposition.
9. Maintain compatibility fixtures, resource limits, long runs and independent experimental validation throughout.

## Verification inventory

| Capability | Existing evidence | Remaining gap |
|---|---|---|
| Q2 static elasticity | Axial stress, beam deflection, force and moment resultants, inclined rollers and thermal expansion in simulation and simulation_accuracy | Broader mesh studies, stress recovery at discontinuities, independent references |
| Steady thermal | Linear wall, convection balance, harmonic field, disconnected islands | Curved and thin boundary accuracy |
| Layered steady thermal | [Series and parallel walls, source and film, three-axis stack, live worker and CLI](LAYERED_HEAT.md) | Partial or resistive contacts, arbitrary interfaces, uncertainty and measurements |
| Transient thermal | [Formulation and verification matrix](TRANSIENT_HEAT.md) | Physical data, material applicability, non-aligned geometry and multiple material regions |
| Modal | Beam and axial refinement, rigid modes per region | Clustered frequencies and mode-shape correlation |
| D3Q19 flow | Duct gradient, bore and external flow regressions | Regime-specific convergence and conservation gates. No general turbulence validation |
| Real World | Steady radiation, rain, wind transfer, buoyancy and expansion regressions | Independent exposure measurements |
| Mechanisms and assemblies | Loop closure, slider crank, gear ratios, interference, limits and bonded geometry tests | Kinematic evidence does not establish a general dynamic joint-force solver |
| Voxel8 optimization, mould filling, CAM and slicer physics | Separate app and manufacturing paths retained | No new verification claims for those methods |

## Local regression record • 2026-12-21

On 1.4.0-beta.1.4 the command below passed 411 tests, including 12 added for transient heat. This covers the library and listed integration suites, not every target in the workspace. A local rendering harness using the native app and fixture also displayed the solver settings, temperature legend at 10 s and report chart. The installed application was not replaced by this work.

```sh
cargo test --locked --offline --lib --test transient_heat --test thermal_workflow \
  --test simulation --test simulation_accuracy --test bonded_assembly \
  --test cli --test apps --test mechanism
```

## Layered heat progress • 2026-12-21

Reproduced the transient benchmark and its 411-test regression selection. Added the oblique exterior load check on four grids, then implemented body-preserving, conforming Q2 conduction for ideal rectangular stacks. The new tests exercise lost regions, thin and unmatched layers, reversed shells, continuity, one-sided power, temperature fields, native regeneration and identical CLI and CAD outputs. The extended suite passed 420 tests on 1.4.0-beta.1.5. See [the numerical record](LAYERED_HEAT.md).

## Continuation

1. Keep both heat examples and the oblique refinement, interface power, invalid geometry and legacy regression cases as gates. Use the commands in the linked documents.
2. For the structural and mechanism audit, verify reactions, rigid modes and energy for every disconnected component. Add a pendulum time-refinement benchmark before reporting inertial joint forces. Record method-specific acceptance criteria and failure status.
3. Add a reproducible CPU resource budget and cancellation inside long kernels. Checkpoint versioning must bind geometry, study, mesh and solver revision before field reuse. Leave Metal, distributed execution and additional physics behind their own verification gates.
