# Boids Flocking Simulation — Design

**Date:** 2026-09-12
**Status:** Approved
**Engine:** Bevy 0.19.1

## Purpose

A small, self-contained 2D boids flocking simulation. It runs as a native
desktop window today and is built so the same simulation code can be compiled
to WebAssembly and embedded in a small canvas on a web page later, without
rewriting the simulation.

Every tunable is a command-line parameter with a sensible default, so the
behaviour can be explored without recompiling.

## Non-goals

- No WASM build pipeline in this project. WASM is a *constraint on dependency
  choice and architecture*, not a deliverable. No `trunk`, no `wasm-bindgen`
  glue, no `index.html`.
- No 3D, no audio, no asset files, no UI framework, no on-screen HUD text.
- No save/load, no networking, no scenes serialised to disk.
- No runtime settings panel (egui or otherwise). Configuration is CLI-only.

## Success criteria

1. `cargo run` opens a window showing boids that visibly flock: they form
   groups, align headings, avoid crowding, and turn away from the edges.
2. `cargo run -- --boids 5000` still runs at 60 fps on the development machine.
3. `cargo run -- --help` lists every tunable with its default.
4. `cargo test` passes with no window and no GPU (headless CI-safe).
5. `cargo tree -p rand@0.10 --depth 1` shows `rand_core` only — this crate's
   own randomness adds no `getrandom` edge and exactly one `rand_core`.
6. `cargo clippy --all-targets -- -D warnings` and `cargo fmt --all --check`
   are clean.
7. Two runs with the same `--seed` reproduce the same initial flock and the
   same steering dynamics tick-for-tick. The windowed binary's exact on-screen
   trajectories additionally depend on frame pacing (see "Why the split"
   below), so only a fixed-pacing headless run — as `tests/simulation.rs` uses
   — is bit-for-bit reproducible.

---

## Dependency and build configuration

### Bevy features

Bevy 0.19 introduced feature *profiles*. The default is
`["2d", "3d", "ui", "audio"]`. This project takes only `2d`:

```toml
bevy = { version = "0.19.1", default-features = false, features = ["2d"] }
```

`2d` expands to `default_app + default_platform + 2d_bevy_render + scene +
picking`, which brings in `bevy_sprite`, `bevy_gizmos`, `bevy_camera`,
`bevy_color`, `bevy_mesh`, `bevy_window`, `bevy_winit`, `webgl2`, `x11`,
`wayland` and `multi_threaded`. That is everything this project needs.

Dropping `3d`, `ui` and `audio` removes `bevy_pbr`, `bevy_ui`, `bevy_text`,
the default font and `bevy_audio` from the build. This is why there is no
on-screen HUD: in 0.19 the `ui` feature is no longer implied by `2d`, and
adding it back for an FPS counter would pull `bevy_ui` + `bevy_text` +
`default_font` into the eventual WASM bundle.

### Randomness — WASM safety

`rand`'s default entropy source pulls in `getrandom`, which does not build for
`wasm32-unknown-unknown` without the `wasm_js` backend and an explicit
`RUSTFLAGS` opt-in. The simulation therefore never uses `thread_rng()`.

```toml
rand = { version = "0.10", default-features = false, features = ["std"] }
rand_chacha = "0.10"
```

`rand_chacha` is version-locked in lockstep with `rand` (0.10 pairs with 0.10),
so there is no risk of two incompatible `rand_core` versions in the graph —
which is the usual way a seeded-RNG crate goes wrong. It is used once at
startup to place boids, so its speed relative to xoshiro is irrelevant.

All randomness comes from an explicitly seeded `ChaCha8Rng`. When
`--seed` is not supplied, the seed is derived from the wall clock behind
`#[cfg(not(target_family = "wasm"))]`; on WASM a fixed constant is used. The
seed actually used is logged at startup.

**Verified against the real graph, not assumed:** `getrandom` *is* present in
a Bevy 0.19.1 build regardless of what this crate does — `ahash` pulls
`getrandom 0.3` in via `winit`, and `uuid` pulls `getrandom 0.4` in via
`bevy_asset` and `bevy_a11y`. That is Bevy's dependency, not ours, and it
cannot be removed. Consequently a future WASM build will need
`RUSTFLAGS=--cfg getrandom_backend="wasm_js"` no matter how this crate handles
randomness.

What this crate controls, and what is therefore the actual invariant, is that
**our own randomness adds no further `getrandom` edge and no second
`rand_core`**. Verified:

```
$ cargo tree -p rand@0.10.2 --depth 1 -e normal
rand v0.10.2
└── rand_core v0.10.1

$ cargo tree -p rand_chacha@0.10.0 --depth 1 -e normal
rand_chacha v0.10.0
├── ppv-lite86 v0.2.21
└── rand_core v0.10.1
```

One `rand_core`, no `getrandom`. See "Invariants this design depends on".

**Note on `rand` 0.10 API:** the `Rng::gen_range` method was renamed to
`Rng::random_range` in `rand` 0.9. The implementer must verify the exact
0.10 method names against the compiled crate rather than from memory.

### CLI

`clap` is gated off WASM, because a browser has no `argv`:

```toml
[target.'cfg(not(target_family = "wasm"))'.dependencies]
clap = { version = "4", features = ["derive"] }
```

`SimConfig` itself lives in `config.rs` and depends on nothing platform
specific. `cli.rs` is a thin `clap`-derive layer that produces a `SimConfig`.
A future WASM entry point reads `URLSearchParams` and produces the same
`SimConfig`; nothing else changes.

### Profiles and linking

Per the user's instruction — long up-front compile, fast dev iteration after:

```toml
[profile.dev]
opt-level = 1

[profile.dev.package."*"]
opt-level = 3

[profile.release]
opt-level = 3
lto = "thin"
codegen-units = 1
```

`.cargo/config.toml` wires up mold:

```toml
[target.x86_64-unknown-linux-gnu]
linker = "clang"
rustflags = ["-C", "link-arg=-fuse-ld=/usr/bin/mold"]
```

> The sibling project `bouncing-balls-bevy` has this same `[target.*]` table in
> its `Cargo.toml`, where Cargo ignores it entirely. It only takes effect in
> `.cargo/config.toml`. This project places it correctly.

An opt-in `dev` feature enables Bevy's dynamic linking for the fastest
incremental link, gated so it can never reach a WASM build:

```toml
[features]
default = []
dev = ["bevy/dynamic_linking"]
```

`cargo run` produces a standalone binary; `cargo run --features dev` is the
tight inner loop.

Edition is `2024` in `Cargo.toml` and in `rustfmt.toml`, matching.

---

## Module structure

A library crate plus a thin binary. The library exists so integration tests
can construct a headless `App`; a binary-only crate cannot be imported by
`tests/`.

```
src/
  main.rs      Parse CLI, call boid_flocking::run(config). Nothing else.
  lib.rs       pub fn run(SimConfig), pub struct SimulationPlugin, re-exports.
  config.rs    SimConfig, Default, validate(). Plain data, no Bevy systems.
  cli.rs       clap derive -> SimConfig.  #[cfg(not(target_family = "wasm"))]
  spatial.rs   SpatialGrid. Pure; no Bevy ECS types.
  flocking.rs  Pure steering functions + the steering system.
  boid.rs      Boid components and spawning.
  render.rs    Mesh/material palette, heading rotation, speed -> colour.
  input.rs     Pointer attract/repel, pause/step, gizmo toggle.
  debug.rs     Gizmo overlay.
tests/
  simulation.rs  Headless MinimalPlugins integration tests.
```

Each gameplay module exposes `pub(crate) fn plugin(app: &mut App)` — the free
function form, not a unit struct implementing `Plugin`. `SimulationPlugin`
composes them. `main.rs` stays trivial so that everything the binary does is
reachable from a test.

---

## Components and resources

Components:

```rust
/// Marker for a flocking agent. Required components pull in the rest.
#[derive(Component)]
#[require(Velocity, PaletteIndex, Transform, Visibility)]
pub struct Boid;

/// Linear velocity in world units per second.
#[derive(Component, Default, Deref, DerefMut)]
pub struct Velocity(pub Vec2);

/// Index into the colour palette this boid currently uses.
/// Cached so the material is only reassigned when the bucket changes.
#[derive(Component, Default)]
pub struct PaletteIndex(pub usize);
```

`#[require(...)]` is Bevy's required-components mechanism; it replaces the
bundle pattern removed in 0.15.

Resources (in 0.19 a `Resource` is stored as a component on a singleton
entity, and `#[derive(Resource)]` no longer also derives `Component`):

```rust
#[derive(Resource, Clone, Debug)] pub struct SimConfig { /* all tunables */ }
#[derive(Resource)]               pub struct Grid(pub SpatialGrid);
#[derive(Resource)]               pub struct BoidAssets { mesh, palette }
#[derive(Resource, Default)]      pub struct WorldBounds(pub Vec2);
#[derive(Resource, Default)]      pub struct SimPaused(pub bool);
#[derive(Resource, Default)]      pub struct StepOnce(pub bool);
#[derive(Resource, Default)]      pub struct DebugOverlay(pub bool);
#[derive(Resource)]               pub struct SimRng(pub ChaCha8Rng);
#[derive(Resource, Default)]      pub struct Pointer { pos: Option<Vec2>, mode: PointerMode }
```

`Grid` deliberately has no `Default`: a `SpatialGrid` cannot exist without
known bounds and a perception radius, so it is inserted during startup with
`insert_resource` once `SimConfig` and the initial `WorldBounds` are known,
never with `init_resource`.

`WorldBounds` is a resource synced each frame from the primary window rather
than a compile-time constant. Native window resizing therefore works, and a
future WASM build can drive it from the canvas size with no other change.

---

## Scheduling

```rust
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub enum SimSet {
    BuildGrid,
    Steer,
    EndTick,
}

#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub enum FrameSet {
    Input,
    Integrate,
    Present,
}
```

**`FixedUpdate`** — runs at `--tick-hz` (default 60), configured with
`Time::<Fixed>::from_hz()`. The `SimSet` chain is additionally gated by
`.run_if(not(sim_paused).or(step_requested))`, which is what keeps
`flocking.rs`'s own unit tests (built without the `Time<Virtual>` wiring
below) meaningful; in the production app, pausing `Time<Virtual>` (see
"Input" below) stops the schedule from accumulating ticks at all before that
condition is ever evaluated.

1. `SimSet::BuildGrid` — clear and refill the spatial grid.
2. `SimSet::Steer` — compute steering, write `Velocity`.
3. `SimSet::EndTick` — consume a single-step request, so it cannot affect
   whether `BuildGrid`/`Steer` ran this tick.

`(BuildGrid, Steer, EndTick).chain()`.

**`Update`** — runs every frame.

1. `FrameSet::Input` — pointer position and mode, pause/step keys, gizmo key,
   `WorldBounds` sync from the window.
2. `FrameSet::Integrate` — `transform.translation += velocity * delta_secs`,
   then a hard clamp to `WorldBounds` as a safety net.
3. `FrameSet::Present` — rotate to heading, reassign palette index, draw
   gizmos when the overlay is on.

Ordered `Input -> Integrate -> Present` with `.chain()`.

### Why the split

Running everything in `FixedUpdate` at 60 Hz produces visible stepping on a
high-refresh-rate display. Running everything in `Update` makes the flocking
behaviour depend on frame rate — the same binary behaves differently at 30 fps
in a browser and 165 fps native, because the steering forces are integrated
with a variable `dt`.

Splitting them costs nothing: expensive, behaviour-defining work (grid rebuild
and steering) is framerate-independent at a fixed 60 Hz, while cheap
presentation work (position integration, rotation, colour) runs every frame
for smooth motion. Position integration uses the frame `delta_secs` against a
velocity that only changes at 60 Hz, which is standard fixed-logic /
variable-render — **but it is not drift-free.** A frame that straddles a
fixed-tick boundary integrates the *whole* frame at the post-tick velocity, so
the exact trajectory depends on how frame boundaries happen to interleave with
tick boundaries. The error is proportional to `frame_time * (velocity change
per tick)`: measured at production scale (1280×720, 2 simulated seconds, same
seed and total tick count) it reached roughly 155 world units of divergence
between runs paced at 1 vs. 2 ticks per frame. With `--vsync false`, where
frame times vary continuously, two same-seed windowed runs will visibly
diverge within seconds as a result. Moving integration into `FixedUpdate` with
render-side interpolation would remove this, at the cost of a larger
scheduling change that is out of scope here — see success criterion 7 and
README's "Determinism" section for what the seed actually guarantees given
this.

---

## Spatial grid

`SpatialGrid` is a uniform bucket grid, deliberately free of Bevy ECS types so
it can be unit-tested as pure data.

```rust
pub struct SpatialGrid {
    cell_size: f32,
    bounds: Vec2,
    cols: usize,
    rows: usize,
    cells: Vec<Vec<Agent>>,
}

/// A copy of the state neighbours need. Copies, not queries — see below.
#[derive(Clone, Copy)]
pub struct Agent {
    pub entity: Entity,
    pub pos: Vec2,
    pub vel: Vec2,
}

impl SpatialGrid {
    /// `cell_size` is derived from `perception_radius`, never passed in.
    pub fn new(bounds: Vec2, perception_radius: f32) -> Self;
    pub fn clear(&mut self);
    pub fn insert(&mut self, agent: Agent);
    /// Visits every agent in the 3x3 cell block around `pos`.
    /// May yield agents beyond `perception_radius`; callers filter by distance.
    pub fn for_each_candidate(&self, pos: Vec2, f: impl FnMut(&Agent));
}
```

The grid stores **copies** of position and velocity rather than being queried
alongside the ECS. This is what makes the steering pass a clean
`par_iter_mut`: each boid mutates only its own `Velocity` while reading an
immutable `&SpatialGrid`, so there is no aliasing between a mutable query and
reads of other entities' components. On WASM, where `multi_threaded` is off,
`par_iter_mut` degrades to serial iteration and remains correct.

`cells` is reused across ticks — `clear()` empties the inner `Vec`s without
freeing them, so a steady-state tick performs no allocation.

### The correctness invariant

A 3×3 cell scan finds every agent within `perception_radius` **only if**
`cell_size >= perception_radius`. `SpatialGrid::new` therefore derives
`cell_size` from `perception_radius` rather than accepting it as a parameter,
making the invariant unrepresentable in the API.

That is not sufficient on its own, so it is also pinned by a test: a property
test generates random agent populations and radii and asserts that the set of
neighbours found via the grid is exactly the set found by a naive O(n²) scan.
A naive `naive_neighbors` helper exists **solely** as that test oracle and is
`#[cfg(test)]`.

---

## Steering

Each rule is a pure function taking the boid's own state, a slice or iterator
of neighbours, and the relevant config values, returning a `Vec2` steering
force. The Bevy system is a thin loop that calls them and integrates.

```rust
pub fn separation(pos: Vec2, neighbours: &[Agent], separation_radius: f32, vel: Vec2, max_speed: f32) -> Vec2;
pub fn alignment(vel: Vec2, neighbours: &[Agent], max_speed: f32) -> Vec2;
pub fn cohesion(pos: Vec2, neighbours: &[Agent], vel: Vec2, max_speed: f32) -> Vec2;
pub fn edge_steer(pos: Vec2, bounds: Vec2, margin: f32, strength: f32) -> Vec2;
pub fn pointer_force(pos: Vec2, pointer: Vec2, radius: f32, strength: f32, mode: PointerMode) -> Vec2;
```

`separation`, `alignment` and `cohesion` each take `vel`/`max_speed` because
they return a Reynolds-form *desired velocity minus current velocity*, not a
raw positional or 1/distance push — see "The three steering rules must stay
in commensurate units" under "Invariants this design depends on" below for
why that parameter shape is load-bearing, not incidental.

Per tick, per boid:

```
neighbours = grid candidates within perception_radius, excluding self
accel  = separation * separation_weight
       + alignment  * alignment_weight
       + cohesion   * cohesion_weight
       + edge_steer
       + pointer_force
accel  = accel.clamp_length_max(max_force)
vel   += accel * fixed_delta_secs
vel    = clamp_speed(vel, min_speed, max_speed)
```

`clamp_speed` also guards the degenerate case: a boid whose velocity has
collapsed to exactly zero is given `min_speed` in an arbitrary but
deterministic direction rather than producing `NaN` from `normalize()`.

**Separation** accumulates each neighbour's push weighted by inverse-*square*
distance, so a very close neighbour dominates the *direction* of the
accumulated push far more than one at the edge of the separation radius — a
plain inverse-distance weighting lets a near and a far neighbour pulling in
opposite directions cancel out, which inverse-square weighting does not. The
accumulated direction is then normalized and scaled to `max_speed` before
subtracting `vel` (the Reynolds form above), which is what stops boids from
clumping into a single point.

**Edge steering** applies a force proportional to how far inside the margin
band the boid is — zero at the margin, `edge_turn_strength` at the wall —
independently per axis. Boids bank away smoothly instead of ricocheting.

---

## Rendering

One shared `Triangle2d` mesh, sized from `--boid-size`, pointing along `+Y`.

The heading system sets
`transform.rotation = Quat::from_rotation_z(vel.to_angle() - FRAC_PI_2)`,
because `Vec2::to_angle()` is measured from `+X` while the triangle mesh points
along `+Y`.

Colour maps **speed to hue**: a palette of `--palette-steps` (default 16)
`ColorMaterial` handles is built once at startup across a hue ramp from cool
to warm. Each frame, a boid's normalised speed within `[min_speed, max_speed]`
selects a bucket index.

The material is only reassigned when the bucket index actually changes,
tracked by the `PaletteIndex` component. Writing `MeshMaterial2d` every frame
for every boid would mark all 1500 entities changed on every frame and defeat
Bevy's change detection in the render extraction path.

Sharing one mesh handle and 16 material handles means the whole flock renders
in roughly 16 draw calls regardless of boid count.

No asset files. Everything is procedural, so the eventual WASM bundle is code
only and there is no `AssetServer` round-trip in the browser.

---

## Input

- **Left mouse held** — attract: boids within `--pointer-radius` are pulled
  toward the cursor with `--pointer-strength`.
- **Right mouse held** — repel: same magnitude, opposite direction.
- **Space** — toggle pause.
- **Period** — while paused, advance exactly one fixed tick.
- **G** — toggle the debug gizmo overlay.

Cursor position is converted with `Camera::viewport_to_world_2d`. When the
cursor is outside the window the pointer force is simply absent.

Pause is enforced through `Time<Virtual>`: `SimPaused` is mirrored onto
`Time<Virtual>`'s own pause flag every frame, before `TimeSystems` computes
that frame's delta. A paused `Time<Virtual>` reports a zero delta both for the
generic `Time` resource (which position integration reads) and for itself
(which `run_fixed_main_schedule` accumulates into `Time<Fixed>`'s overstep, so
a paused simulation never runs a `FixedUpdate` tick at all) — one mechanism
stops both schedules. Single-stepping forces that frame's `Time<Virtual>`
delta to exactly one fixed timestep instead (in
`RunFixedMainLoopSystems::BeforeFixedMainLoop`, after `TimeSystems` has
already computed the paused zero delta), so `FixedUpdate` runs exactly once
and position integration advances by exactly one tick's worth of motion.
Rendering and input keep running throughout, unaffected by either — which is
the point of pausing next to a gizmo overlay.

An earlier version of this design gated `integrate_positions` directly with a
`run_if` on the same pause/step state. That does not work: `RunFixedMainLoop`
(and the `StepOnce`-clearing system inside it) runs before `Update` within a
frame, so by the time `Update`'s run condition was evaluated, a single-step
request had already been consumed — steering would run but nothing would
move. See `docs/bevy-learnings.md` for the full diagnosis. `flocking.rs`'s
`SimSet` chain keeps its own `run_if` on this same state regardless, which is
what its unit tests (built without the `Time<Virtual>` wiring above) exercise
directly.

## Debug overlay

When enabled, `bevy_gizmos` draws:

- the perception radius and separation radius of the first boid,
- a velocity vector on every boid,
- the spatial grid cell boundaries,
- the edge margin band.

Gizmos are included in the `2d` feature profile; this adds no dependency.

---

## CLI surface

All flags have defaults; none are required.

| Flag | Default | Meaning |
| --- | --- | --- |
| `--boids <N>` | 1500 | Number of boids |
| `--width <PX>` | 1280 | Window width |
| `--height <PX>` | 720 | Window height |
| `--max-speed <U/S>` | 220.0 | Speed clamp, upper |
| `--min-speed <U/S>` | 80.0 | Speed clamp, lower |
| `--max-force <U/S²>` | 400.0 | Per-tick steering clamp |
| `--perception-radius <U>` | 45.0 | Neighbour search radius |
| `--separation-radius <U>` | 40.0 | Crowding radius |
| `--separation-weight <F>` | 2.0 | Rule weight |
| `--alignment-weight <F>` | 1.0 | Rule weight |
| `--cohesion-weight <F>` | 0.6 | Rule weight |
| `--edge-margin <U>` | 120.0 | Width of the turn-back band |
| `--edge-turn-strength <F>` | 400.0 | Force at the wall |
| `--pointer-radius <U>` | 200.0 | Mouse influence radius |
| `--pointer-strength <F>` | 600.0 | Mouse force magnitude |
| `--tick-hz <HZ>` | 60.0 | Fixed simulation rate |
| `--boid-size <U>` | 7.0 | Triangle height |
| `--palette-steps <N>` | 16 | Speed-colour buckets |
| `--background <HEX>` | `#0b0e14` | Clear colour |
| `--seed <U64>` | clock-derived | RNG seed |
| `--vsync <BOOL>` | true | Present mode |

`--separation-radius`, `--separation-weight`, and `--cohesion-weight` have
been retuned twice since this spec's original values (`20.0`, `1.6`, `0.9`):
once during implementation (Task 13) after fixing the steering rules to
return commensurate units, and again after a 15-seed worst-case anti-overlap
measurement showed the first retune still overlapped on some seeds — see
"Invariants this design depends on" below and `docs/bevy-learnings.md` for
the full history. **This table has already drifted from the shipped defaults
at least once; always verify it against `src/config.rs`'s `Default` impl (or
`cargo run -- --help`) rather than trusting it.**

`SimConfig::validate()` returns `Result<(), ConfigError>` and rejects:

- `boids == 0`
- `separation_radius > perception_radius`
- `min_speed > max_speed`
- any non-finite float
- non-positive `perception_radius`, `tick_hz`, `boid_size`, `width`, `height`
- `palette_steps == 0`
- `edge_margin` greater than half the smaller window dimension

Validation runs in `main` before the `App` is built, so a bad configuration
exits with a clear message rather than panicking inside a system.

---

## Testing strategy

### Pure unit tests

`spatial.rs`

- Cell index arithmetic at boundaries, corners, and outside `bounds`.
- `clear()` empties without reallocating.
- **Property test:** for random populations, grid neighbours ≡ naive
  neighbours. This is the load-bearing test for the `cell_size >=
  perception_radius` invariant.

`flocking.rs`

- Separation: two boids closer than `separation_radius` produce forces pushing
  them apart; a nearer neighbour produces a larger force than a farther one.
- Alignment: neighbours all moving `+X` produce a force with positive `x`.
- Cohesion: a neighbour cluster offset to `+X` produces a force toward it.
- Empty neighbour set produces `Vec2::ZERO` for all three rules, no `NaN`.
- `edge_steer` is zero in the interior, non-zero and inward-pointing inside the
  margin, and strongest at the wall.
- `pointer_force` attracts, repels, and is zero beyond `pointer_radius`.
- `clamp_speed` respects both bounds and does not produce `NaN` from a zero
  vector.
- Total force is clamped to `max_force`.

`config.rs` — defaults are valid; every `validate()` rejection case.

`cli.rs` — `Command::debug_assert()`; parsing with no arguments yields
`SimConfig::default()`; each flag parses; unknown flags error.

### Headless integration tests

`tests/simulation.rs` builds
`App::new().add_plugins(MinimalPlugins).add_plugins(SimulationPlugin)` — no
window, no GPU, safe in CI.

- Spawning produces exactly `--boids` entities carrying `Boid`.
- After 600 fixed ticks: no position or velocity is `NaN` or infinite.
- After 600 fixed ticks: every boid is inside `WorldBounds`.
- Every boid's speed stays within `[min_speed, max_speed]`.
- **Flocking actually happens:** starting from random headings with cohesion
  and alignment enabled, the circular variance of headings after 600 ticks is
  materially lower than at tick 0. Seeded, so this is deterministic.
- **Determinism:** two apps built with the same seed produce bitwise-identical
  positions after N ticks.

`MinimalPlugins` does not include `Time::<Fixed>`'s driver in the same way the
full app does; the tests advance the fixed timestep explicitly rather than
relying on wall-clock time, so they are fast and deterministic.

---

## Invariants this design depends on

Listed explicitly so that a later change touching one of these can find who
relies on it.

1. **`SpatialGrid` cell size ≥ perception radius.** The 3×3 scan is otherwise
   incomplete. Enforced by construction *and* by the grid-vs-naive property
   test. Anyone changing how `cell_size` is derived must keep that test green.
2. **The steering pass reads only `SpatialGrid`, never other entities'
   components.** This is what permits `par_iter_mut`. A change that reaches
   into the ECS for neighbour data breaks parallelism and will either fail
   Bevy's aliasing checks or silently serialise.
3. **This crate's randomness contributes no `getrandom` edge and exactly one
   `rand_core`.** `getrandom` is unavoidably present via Bevy's own `ahash`
   and `uuid`, so the check is not "is it in the graph" but "did we add it".
   Verified by `cargo tree -p rand@0.10 --depth 1 -e normal` showing
   `rand_core` alone. Any new dependency, and any switch away from
   `rand_chacha`, must be re-checked — two `rand_core` majors in one graph is
   the classic way seeded RNG silently stops compiling.
4. **No dependency requires an asset file at runtime.** The WASM bundle is
   code only. Adding a font, texture or sound reintroduces an `AssetServer`
   fetch in the browser.
5. **`clap` and `bevy/dynamic_linking` are gated off WASM.** Neither can build
   for `wasm32-unknown-unknown`.
6. **Palette material assignment is change-detection-gated.** Unconditional
   `MeshMaterial2d` writes mark every boid changed every frame. Anyone
   simplifying the colour system must preserve the `PaletteIndex` guard.
7. **The triangle mesh points along `+Y`.** The heading rotation subtracts
   `FRAC_PI_2` to compensate. Changing the mesh orientation requires changing
   the rotation.
8. **The three steering rules must stay in commensurate units.** `separation`,
   `alignment` and `cohesion` are combined as a single weighted sum
   (`accel = separation * separation_weight + alignment * alignment_weight +
   cohesion * cohesion_weight`), so each rule must return the same kind of
   quantity — currently a Reynolds-form desired-velocity-minus-current-velocity,
   bounded by roughly `2 * max_speed`. This invariant was not identified when
   this spec was written; it was discovered during implementation (Task 13)
   after an earlier form — `separation` returning a `1/length` quantity while
   `alignment`/`cohesion` returned velocity/position quantities — let
   `separation_weight` lose to the other two rules by roughly 170:1 regardless
   of its value, and boids overlapped at steady state as a result. See
   `docs/bevy-learnings.md`'s "Steering rules must be commensurate" entry for
   the full diagnosis. Anyone adding a new steering rule, or changing an
   existing one's return value, must keep it in this same velocity frame.

---

## Deliverables

1. The application as described above.
2. `docs/bevy-learnings.md` — an in-repo running log of concrete Bevy 0.19 API
   facts, gotchas and corrections discovered during implementation. It lives in
   the repository rather than a scratch directory so that every implementing
   subagent can append to it.
3. `~/.claude/agents/bevy-developer.md` — an implementation-time agent that
   writes clippy-clean, idiomatic Bevy 0.19 code, harvested from (2).
4. `~/.claude/skills/bevy-knowledge/SKILL.md` — general Bevy knowledge for both
   implementers and architects, also harvested from (2).
5. `README.md` — what it is, how to run it, the full flag table.
6. `CLAUDE.md` — project conventions for future sessions.
