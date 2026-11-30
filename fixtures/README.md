# Fixtures

`malformed/` — a seed corpus of broken heightmap files (empty, magic-only, truncated, absurd
dimensions, offsets past EOF, wrong colour type). `crates/jd-terrain/tests/malformed.rs` feeds every
file to the importer and requires a structured error (`E_FORMAT_CORRUPT` / `E_FORMAT_UNSUPPORTED` /
`E_INPUT_INVALID`) — never a panic, never a silently empty field. Add a file here whenever a real
broken input is found in the wild; the test picks it up by extension. Not malformed, so not here: colour
PNGs (imported as 16-bit luminance by design).

`tiny-grid.fbx` — a 5×5 terrain grid from our own writer (`jd export mesh --step 64` on a 256² world, 8.6 KB): the seed
of the `fbx_mesh` fuzz corpus in CI, so libFuzzer starts past the header instead of from an empty corpus.

`malformed/polygon-index-min.fbx` — the first thing that seed found (2026-10-21): a polygon index of `i32::MIN`, which overflowed the `-i - 1` decode in `jd-terrain::fbx`; `fbx.rs` keeps it as a regression test (a structured error, never a panic).

`lod-tree.fbx` — a tree in three levels of detail from Blender 5.3 (`scripts/blender/make_lod_tree.py`, 19 KB): meshes `Tree_LOD0` (51 faces), `Tree_LOD1` (23) and `Tree_LOD2` (13), trunk foot at the origin, +Y up. `jd-terrain::fbx` reads LOD 0 alone and counts three LODs; the Unity and Unreal headless checks import it as a scattered tree with its LODs.
