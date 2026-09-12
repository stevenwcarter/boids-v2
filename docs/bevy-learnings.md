# Bevy 0.19 learnings

A running log of concrete, **verified** facts about Bevy 0.19.1 discovered while
building this project. This file is harvested at the end of the project into a
`bevy-developer` agent and a `bevy-knowledge` skill, so:

- **Only write things you have verified.** Cite the source: a path under
  `~/.cargo/registry/src/*/bevy_*-0.19.1/`, an official example, or a compiler
  error you actually saw. Do not record recollections.
- **Record the correction, not just the fact.** "X is actually Y, I expected Z"
  is far more useful downstream than "X is Y".
- Append; do not rewrite other people's entries.

Registry root used below, abbreviated as `$R`:
`~/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f`

---

## Verified during design (2026-09-12)

### Feature profiles replaced the old à-la-carte feature list

`default = ["2d", "3d", "ui", "audio"]` (`$R/../bevy-0.19.1/Cargo.toml`).

- `2d = ["default_app", "default_platform", "2d_bevy_render", "scene", "picking"]`
- `default_platform` is where `bevy_winit`, `x11`, `wayland`, `webgl2`,
  `multi_threaded` and `default_font` live.
- **`ui` is no longer implied by `2d` or `3d`.** A 2D app that wants any
  `Text`/`Node` UI must add `"ui"` explicitly. This is a 0.18→0.19 breaking
  change and the most likely thing to bite when porting.
- `audio` is likewise no longer implied by the defaults.

So `default-features = false, features = ["2d"]` is a legitimate, well-supported
configuration — not a fragile hand-rolled feature set.

### Resources are components now, but you still don't derive `Component`

0.19 stores resources as components on singleton entities. Despite that,
`#[derive(Resource)]` **no longer also derives `Component`**, and deriving both
on the same type is the documented migration error. Derive `Resource` alone.

### Required components, verified syntax

`#[require(...)]` takes bare type names, and also supports an initialiser
expression with `=` or a value-style path:

```rust
// $R/bevy_sprite-0.19.1/src/sprite.rs:16
#[require(Transform, Visibility, VisibilityClass, Anchor)]
pub struct Sprite { /* ... */ }

// $R/bevy_camera-0.19.1/src/components.rs:11
#[require(
    Camera,
    Projection::Orthographic(OrthographicProjection::default_2d()),
    Frustum = OrthographicProjection::default_2d().compute_frustum(/* ... */),
)]
pub struct Camera2d;
```

### `Mesh2d` requires only `Transform` at the type level

`$R/bevy_mesh-0.19.1/src/components.rs:44` is just `#[require(Transform)]`.

`Visibility` and `VisibilityClass` are **not** in that attribute — they are
registered at runtime by a plugin:

```rust
// $R/bevy_camera-0.19.1/src/visibility/mod.rs:502
.register_required_components::<Mesh2d, Visibility>()
.register_required_components::<Mesh2d, VisibilityClass>()
```

Consequence: reading the `#[require]` attribute alone under-reports what a
component pulls in. Grep for `register_required_components::<YourType` too.
Practical upshot for us: spawning `Mesh2d` under `DefaultPlugins` gets
visibility automatically, but a `MinimalPlugins` test app does **not** register
it, and that is fine because nothing renders there.

### Verified signatures (do not guess these)

| Item | Signature | Source |
| --- | --- | --- |
| `Time::<Fixed>::from_hz` | `fn from_hz(hz: f64) -> Self` | `bevy_time/src/fixed.rs:105` |
| `Time::<Fixed>::timestep` | `fn timestep(&self) -> Duration` | `bevy_time/src/fixed.rs:~112` |
| `Time::<Fixed>::accumulate_overstep` | `fn accumulate_overstep(&mut self, delta: Duration)` — doc-comment says "provided for use in tests" | `bevy_time/src/fixed.rs:~186` |
| `Camera::viewport_to_world_2d` | `fn viewport_to_world_2d(&self, camera_transform: &GlobalTransform, viewport_position: Vec2) -> Result<Vec2, ViewportConversionError>` | `bevy_camera/src/camera.rs:709` |
| `Query::par_iter_mut` | `fn par_iter_mut(&mut self) -> QueryParIter<'_, 's, D, F>` | `bevy_ecs/src/system/query.rs:1302` |
| `Gizmos::circle_2d` | `fn circle_2d(&mut self, isometry: impl Into<Isometry2d>, radius: f32, color: impl Into<Color>)` | `bevy_gizmos/src/circles.rs:167` |
| `Gizmos::rect_2d` | `fn rect_2d(&mut self, isometry: impl Into<Isometry2d>, size: Vec2, color: impl Into<Color>)` | `bevy_gizmos/src/gizmos.rs:902` |
| `Gizmos::line_2d` | `fn line_2d(&mut self, start: Vec2, end: Vec2, color: impl Into<Color>)` | `bevy_gizmos/src/gizmos.rs:726` |
| `World::run_schedule` | `fn run_schedule(&mut self, label: impl ScheduleLabel)` | `bevy_ecs/src/world/mod.rs:3922` |

**`viewport_to_world_2d` returns `Result`, not `Option`.** Easy to get wrong;
it changed from `Option` in an earlier release.

**2D gizmo positional args are `impl Into<Isometry2d>`, not `Vec2`.** A bare
`Vec2` does convert, so `gizmos.circle_2d(pos, r, color)` compiles — but
`Isometry2d::new(pos, rot)` is what you need the moment rotation matters.

### `MinimalPlugins` contents (for headless tests)

`$R/bevy_internal-0.19.1/src/default_plugins.rs:163`:
`TaskPoolPlugin`, `FrameCountPlugin`, `TimePlugin`, `ScheduleRunnerPlugin`.

`TimePlugin` is included, so `Time<Fixed>` exists in a `MinimalPlugins` app.
`Fixed`, `Virtual`, `Real`, `Time` are all in `bevy_time::prelude`
(`bevy_time/src/lib.rs:38`).

### `getrandom` cannot be kept out of a Bevy graph

Verified with `cargo tree -i`:

- `getrandom 0.3` ← `ahash` ← `winit` ← `bevy_winit`
- `getrandom 0.4` ← `uuid` ← `bevy_asset`, `bevy_a11y`, `accesskit`

So "no getrandom" is not an achievable goal for a Bevy app, and a future
`wasm32-unknown-unknown` build will need
`RUSTFLAGS=--cfg getrandom_backend="wasm_js"` regardless of what the app does.

What *is* controllable is not adding another one. `rand 0.10.2` with
`default-features = false, features = ["std"]` depends on `rand_core 0.10.1`
alone, and `rand_chacha 0.10.0` depends on `ppv-lite86` + the same
`rand_core 0.10.1`. Pairing `rand` and `rand_chacha` at matching majors is what
guarantees a single `rand_core`.

### Cargo: a `[target.*]` linker table in `Cargo.toml` is silently ignored

It only takes effect in `.cargo/config.toml`. The sibling project
`~/src/bevy/bouncing-balls-bevy` has one in its `Cargo.toml` and has therefore
never actually been using mold, with no warning of any kind.

---

## Discovered during implementation

<!-- Implementers: append below. Include the compiler error verbatim where relevant. -->

### Task 2 (`src/spatial.rs`): `rand` 0.10's `random_range` needs `RngExt` in scope, not just `Rng`

The task-2 brief's test module imported `use rand::{Rng, SeedableRng};` and called
`rng.random_range(...)`. That does not compile: in `rand` 0.10.2,
`rand::Rng` is a re-export of `rand_core::Rng` (`$R/rand-0.10.2/src/lib.rs:59`),
which only has `next_u32`/`next_u64`/`fill_bytes`
(`$R/rand_core-0.10.1/src/lib.rs:49`). `random_range` lives on a *different*
trait, `RngExt` (`$R/rand-0.10.2/src/rng.rs:56` — `pub trait RngExt: Rng`,
blanket-implemented for every `Rng` at line 321), and its own doc comment says
plainly: "This trait must usually be brought into scope via `use rand::RngExt;`
or `use rand::prelude::*;`". Correction applied: `use rand::{RngExt, SeedableRng};`
(dropping the now-unused `Rng` import, which would otherwise trip
`unused_imports` under `-D warnings`).

Verbatim compiler error reproduced with the brief's original import:

```
error[E0599]: no method named `random_range` found for struct `ChaCha8Rng` in the current scope
   --> src/spatial.rs:291:25
    |
291 |                     rng.random_range(-half.y..half.y),
    |                         ^^^^^^^^^^^^
    |
    = help: items from traits can only be used if the trait is in scope
help: trait `RngExt` which provides `random_range` is implemented but not in scope; perhaps you want to import it
    |
130 +     use rand::RngExt;
    |
```

Verified against `Cargo.lock`: this project pins `rand 0.10.2` / `rand_core
0.10.1` / `rand_chacha 0.10.0`, matching the registry copies cited above.
