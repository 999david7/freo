# Performance benchmarks

Measured 2026-12-15 on an Apple M5 (10 cores), `dev` profile of this repo (optimised with
debug info), single run each, wall clock. Advanced-slicing timings are in
SLICER_ADVANCED_LEDGER.md.

| Operation | Input | Time |
|---|---|---|
| Mesh analysis (incl. self-intersection test) | dome, 26 240 triangles | 82 ms |
| Mesh repair | same | 175 ms |
| Wall thickness | same | 16 ms |
| Signed distance field, 0.5 mm cells (parallel) | same | 337 ms |
| Hollowing, t = 2 mm | 200 layers, 40 × 40 mm | 12 ms |
| Optimiser, 16 candidates sliced + G-code (parallel) | 20 mm cube | 53 ms |
| Thermal, Standard level | 200 layers × 10 s | 2 ms |
| Resin slicing + checks | 20 mm cube, 400 layers | 1 ms |
| Resin masks 1440 × 2560, aa 4 (parallel) | 400 layers | 611 ms |
| SL1 archive (masks + PNG + ZIP) | 400 layers | 1381 ms |
| CLI `resin` end to end | spur gear m1 z20, 440 layers | 1.1 s |

Benchmarks were run from a temporary test file that is not part of the repository; rerun by
timing the functions above.
