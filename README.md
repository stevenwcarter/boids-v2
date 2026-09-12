# boid-flocking-v2

A small, self-contained 2D boids flocking simulation built with
[Bevy](https://bevyengine.org) 0.19. Boids steer by three classic Reynolds
rules — separation, alignment, cohesion — plus edge avoidance and a
mouse-driven attract/repel force, and every tunable is a command-line flag
rather than a compile-time constant. It runs as a native desktop window today;
the simulation logic is also built to be portable to WebAssembly later without
a rewrite (see "WebAssembly readiness" below), though no wasm build exists yet
and the windowed app has not been visually verified in this environment.

## Running

```sh
cargo run
```

Builds and runs a standalone debug binary.

```sh
cargo run --features dev
```

Enables the `dev` feature, which turns on `bevy/dynamic_linking`. Bevy is
linked as a shared library instead of being statically compiled into the
binary, which gives the fastest incremental link during iteration. The
resulting binary is **not standalone**: it depends on the dynamic library
being present alongside it and cannot be copied elsewhere or distributed on
its own. Use this only for local iteration, never for a release artifact.

```sh
cargo run --release
```

Full optimization, `lto = "thin"`, `codegen-units = 1`. This is the
configuration to use for anything resembling a performance measurement.

Any flag from the table below can be appended after `--`, e.g.
`cargo run -- --boids 5000 --seed 42`.

## Controls

| Input | Effect |
| --- | --- |
| Left mouse (hold) | Attract nearby boids toward the cursor |
| Right mouse (hold) | Repel nearby boids from the cursor |
| `Space` | Toggle pause |
| `.` (period) | While paused, advance exactly one fixed simulation tick |
| `G` | Toggle the gizmo debug overlay (perception/separation radii, velocity vectors, grid cells, edge margin band) |

Pausing stops `Time<Virtual>`, which zeroes the frame delta both schedules
read: the fixed-tick steering schedule stops accumulating ticks, and per-frame
position integration stops moving anything, so a paused flock is genuinely
frozen. Rendering and input keep running regardless — the pointer, the gizmo
toggle and single-stepping all still work — which is what makes single-stepping
next to the debug overlay useful. Single-stepping advances `Time<Virtual>` by
exactly one fixed tick for one frame, so both steering and position
integration move by exactly one tick's worth before freezing again.

## Configuration

Every flag has a default; none are required. This table is transcribed
directly from `cargo run -- --help` (Bevy 0.19.1, this crate at the commit
that added this README) — if it ever looks stale, regenerate it from
`--help` rather than trusting this file.

| Flag | Default | Meaning |
| --- | --- | --- |
| `--boids <N>` | `1500` | Number of boids to simulate |
| `--width <PX>` | `1280` | Window width in pixels |
| `--height <PX>` | `720` | Window height in pixels |
| `--max-speed <U/S>` | `220` | Maximum speed, world units per second |
| `--min-speed <U/S>` | `80` | Minimum speed, world units per second. Boids never stop |
| `--max-force <U/S²>` | `400` | Maximum steering force per tick, world units per second squared |
| `--perception-radius <U>` | `45` | Neighbours within this distance influence a boid |
| `--separation-radius <U>` | `40` | Neighbours within this distance are actively avoided |
| `--separation-weight <F>` | `2` | Weight of the separation rule |
| `--alignment-weight <F>` | `1` | Weight of the alignment rule |
| `--cohesion-weight <F>` | `0.6` | Weight of the cohesion rule |
| `--edge-margin <U>` | `120` | Width of the band along each edge in which boids turn back |
| `--edge-turn-strength <F>` | `400` | Turn-back force at the wall |
| `--pointer-radius <U>` | `200` | Radius of the mouse pointer's influence |
| `--pointer-strength <F>` | `600` | Strength of the mouse pointer's attract/repel force |
| `--tick-hz <HZ>` | `60` | Fixed simulation rate in Hertz |
| `--boid-size <U>` | `7` | Height of a boid's triangle in world units |
| `--palette-steps <N>` | `16` | Number of discrete colours in the speed ramp |
| `--background <HEX>` | `#0b0e14` | Background colour as RRGGBB hex; `#` and `0x` prefixes are accepted |
| `--seed <U64>` | *(none — clock-derived at startup)* | RNG seed. Same seed ⇒ same initial flock and steering dynamics (see "Determinism" below) |
| `--vsync <BOOL>` | `true` | Cap the frame rate to the display refresh rate (`true`/`false`) |

The seed actually used is printed to stdout on every run (`seed: …`), so a
run without `--seed` can still be reproduced afterward — subject to the
"Determinism" caveat below. `SimConfig::validate()` rejects a handful of
nonsensical combinations before the window opens — e.g. `--separation-radius`
greater than `--perception-radius`, `--min-speed` greater than `--max-speed`,
zero `--boids`, or a non-finite value — with a message on stderr and exit code
2, rather than panicking inside a running system.

### Determinism

The seed pins the initial flock (spawn positions, headings, speeds) and the
steering dynamics: `tests/simulation.rs`'s headless tests, which pace ticks
explicitly rather than from a wall clock, are bit-for-bit reproducible for a
given seed. **The windowed binary is not**: position integration
(`integrate_positions` in `src/boid.rs`) runs every rendered frame against the
velocity last computed at the fixed tick rate, so a frame that straddles a
tick boundary integrates the whole frame at the post-tick velocity. The
resulting error is proportional to frame time, negligible frame-to-frame but
accumulating — with `--vsync false`, where frame times vary continuously, two
windowed runs with the same seed will visibly diverge within seconds.
Interpolating rendered position instead of integrating it directly would
remove this, at the cost of a larger scheduling change; see the design spec's
"Why the split" section for the full reasoning.

## Build configuration

Two things in this repo's build setup are easy to misread as accidents:

- **`[profile.dev.package."*"] opt-level = 3` in `Cargo.toml`.** Only this
  crate's own code compiles at `opt-level = 1`; every dependency — Bevy
  included — compiles at full optimization even in a debug build. That makes
  the *first* build noticeably slower, but every build after that gives
  near-release runtime performance for iterative dev work, since Bevy itself
  is doing the heavy lifting each frame.
- **The mold linker config lives in `.cargo/config.toml`, not
  `Cargo.toml`.** Cargo silently ignores a `[target.*]` linker table placed in
  `Cargo.toml` — it only takes effect from `.cargo/config.toml`. (The sibling
  project `bouncing-balls-bevy` has this table in its `Cargo.toml` and has
  therefore never actually used mold, with no warning of any kind. See
  `docs/bevy-learnings.md`.)

## WebAssembly readiness

There is no wasm build pipeline in this project — no `trunk`, no
`wasm-bindgen` glue, no `index.html`. WASM is instead a constraint that shaped
dependency choices and architecture up front, so that a later wasm target
requires no rewrite of the simulation:

- **`2d`-only Bevy feature profile.** `default-features = false, features =
  ["2d"]` keeps `bevy_pbr`, `bevy_ui`, `bevy_text` and `bevy_audio` out of the
  dependency graph and out of the eventual wasm bundle.
- **No asset files.** The mesh is a procedural `Triangle2d`, and the colour
  palette is built from `ColorMaterial` handles at startup — no `AssetServer`
  round-trip is needed in a browser.
- **Explicitly seeded RNG.** All randomness goes through a `ChaCha8Rng` seeded
  from `--seed` (or the wall clock natively); nothing calls `thread_rng()`,
  which would pull in `getrandom` in a way that does not build for
  `wasm32-unknown-unknown` without extra configuration.
- **`clap` and the `dev` feature are gated off wasm.** `clap` is behind
  `cfg(not(target_family = "wasm"))` because a browser has no `argv`, and
  `bevy/dynamic_linking` (behind the `dev` feature) does not exist on wasm.

**What a future wasm build will still need:** `getrandom` cannot actually be
kept out of a Bevy dependency graph. `ahash` (via `winit`) and `uuid` (via
`bevy_asset`) both pull it in regardless of anything this crate does. So a
`wasm32-unknown-unknown` build will need

```sh
RUSTFLAGS='--cfg getrandom_backend="wasm_js"'
```

set at build time, purely to satisfy Bevy's own transitive dependencies. What
this crate controls is not adding a *second* `getrandom` edge or a second
`rand_core` of its own — verified with `cargo tree -p rand@0.10 --depth 1 -e
normal`. See the design spec's "Invariants this design depends on" section for
the full detail.

## Further reading

- [Design spec](docs/superpowers/specs/2026-09-12-boids-flocking-design.md) —
  architecture, scheduling, the full CLI surface, and the invariants this
  design depends on.
- [`docs/bevy-learnings.md`](docs/bevy-learnings.md) — a running log of
  verified Bevy 0.19 API facts and gotchas found while building this project.
