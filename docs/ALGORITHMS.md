# Algorithms

Advanced slicing algorithms (A01–I06) are described per ID in
[SLICER_ADVANCED_LEDGER.md](SLICER_ADVANCED_LEDGER.md). This file covers the platform modules.

## Mesh repair (`slicer::meshfix`)
* **Welding**: hash grid with cell = tolerance, 27-cell neighbourhood search.
* **Edge classification**: undirected edge → uses; 1 use = boundary, >2 = non-manifold,
  2 uses in the same direction = flipped.
* **Orientation**: BFS over manifold edges flipping neighbours that run a shared edge the same
  way; each component is reversed if its signed volume (Σ v0·(v1×v2)/6) is negative.
* **Holes**: directed boundary edges chained into loops; a repeated vertex splits off a
  sub-loop (holes touching at a vertex are separate). Filled by ear clipping in the plane of
  the Newell normal; fallback centroid fan.
* **Self-intersections**: BVH overlapping pairs + exact triangle–triangle test
  (`kernel::bvh`, `kernel::intersect`), pairs sharing a vertex skipped.
* **Wall thickness**: ray from each triangle centroid along the inward normal, nearest other hit.

## Volumetric (`slicer::voxel`)
* **SDF**: grid samples of BVH closest-point distance, sign by 3-ray parity vote; trilinear
  interpolation. Error bound ≈ cell size near edges and corners.
* **Hollowing**: cavity(i) = ⋂_{|z_j−z_i|≤t} offset(slice_j, −√(t²−Δz²)) – Minkowski erosion
  of the stack by a ball of radius t, closed at the bottom and the top.
* **Pockets**: holes in layer i covered ≥ 90 % by layer i+1, tracked downwards while open.

## Physics (`slicer::physics`)
* **Fast**: lumped capacitance per layer, τ = ρ c h / h_conv.
* **Standard**: explicit 1D finite differences, one node per layer, Dirichlet bed, Robin
  (convective) top; stable step dt ≤ 0.25 Δz²/α and ≤ 0.5 ρcΔz/h.
* **Bridge sag**: δ = 5 q L⁴ / (384 E I), q = ρ g w h, I = w h³/12.
* **Shrink**: ε = α (T_g − T_bed).

## Optimisation (`slicer::optimize`)
Latin hypercube over (layer height, walls, density, speed multiplier), deterministic xorshift
seed; every sample sliced and written to G-code; constraints filtered; non-dominated sorting
(Deb et al. 2002, NSGA-II ranking) on (time, cost, −strength index, layer height).
Strength index = wall share + (1 − wall share)·ρ^1.5 (Gibson & Ashby, cellular solids).

## MSLA (`slicer::resin`)
* **Masks**: even–odd scanline fill at aa×aa subsamples per pixel → 8-bit coverage.
* **Islands**: a shape of layer i with zero overlap with layer i−1.
* **Cavities**: holes linked across consecutive layers by overlap (union–find); closed on top
  if ≥ 90 % covered by the next layer; starting on layer 0 → suction cup, covered below →
  trapped resin.
* **Archive**: ZIP with stored entries, CRC-32 (IEEE), PNG via the `image` crate.
