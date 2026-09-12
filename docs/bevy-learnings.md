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

### Task 5 (`src/boid.rs`): `SimConfig` must derive `Resource`, or every `Res<SimConfig>` system fails to compile

Task 1's brief (and `src/config.rs` as committed) gives `SimConfig` only
`#[derive(Clone, Debug, PartialEq)]`. But `spawn_boids` (Task 5) takes
`config: Res<SimConfig>`, and the task-5 brief's own test helper does
`.insert_resource(config)` on a bare `SimConfig`. Grepping ahead, this is not
a one-off: task-6, task-7, task-8 and task-9's briefs all also take
`config: Res<SimConfig>` / `config: SimConfig` with no wrapper type anywhere —
so the whole plan assumes `SimConfig: Resource`, and Task 1 simply omitted the
derive.

Verbatim compiler errors seen building `src/boid.rs` against `src/config.rs`
as committed:

```
error[E0277]: `SimConfig` is not a `Resource`
   --> src/boid.rs:73:13
    |
 73 |     config: Res<SimConfig>,
    |             ^^^^^^^^^^^^^^ invalid `Resource`
    |
    = note: consider annotating `SimConfig` with `#[derive(Resource)]`

error[E0609]: no field `boids` on type `bevy::bevy_ecs::change_detection::Res<'_, SimConfig>`
  --> src/boid.rs:78:24
```

Fix applied (in `src/config.rs`, not `src/boid.rs`, since the type lives
there): added `use bevy::ecs::resource::Resource;` and put `Resource` first in
`SimConfig`'s derive list. This does not compromise config.rs's "no Bevy
systems, no platform specifics" design goal — deriving a marker trait adds no
systems and does not change how the struct is constructed on any platform, it
only makes the existing struct usable as `Res<SimConfig>`.

Also confirmed by reading `bevy_ecs_macros-0.19.1/src/resource.rs`:
`#[derive(Resource)]` expands to a full `Component` impl (`Resource: Component`
per `bevy_ecs-0.19.1/src/resource.rs:87`) *plus* the `Resource` marker impl —
so hand-writing `impl Resource for SimConfig {}` to avoid touching `config.rs`
is not a viable shortcut; the derive macro is doing real work
(`derive_component.impl_component`), not just satisfying a marker trait.

### Task 5 (`src/boid.rs`): `Time::<Virtual>::advance_by` is silently overwritten by `TimePlugin`'s `time_system` on the very next `app.update()`

The task-5 brief's integration tests call
`app.world_mut().resource_mut::<Time<Virtual>>().advance_by(Duration::from_secs_f32(0.5))`
then `app.update()`, expecting `integrate_positions`'s `Res<Time>` to see that
delta. It does exist (`bevy_time-0.19.1/src/time.rs:223`), but this does not
work: `TimePlugin` (part of `MinimalPlugins`) registers `time_system` in
`First`, which runs before `Update` on *every* `app.update()` call and
unconditionally does:

```rust
// bevy_time-0.19.1/src/virt.rs:280
pub fn update_virtual_time(current: &mut Time, virt: &mut Time<Virtual>, real: &Time<Real>) {
    let raw_delta = real.delta();
    virt.advance_with_raw_delta(raw_delta);   // overwrites virt.delta from real's delta
    *current = virt.as_generic();             // then overwrites the generic Time resource
}
```

`advance_with_raw_delta` sets `delta` (not additive) from `Time<Real>`'s
wall-clock delta, so whatever was set on `Time<Virtual>` immediately before
`app.update()` is gone before `Update` (and `integrate_positions`) ever runs.
Concretely, in a headless test this made `integrate_positions` see
`delta_secs() == 0.0` every time, so
`integration_moves_a_boid_along_its_velocity` failed with `x = 0`.

Verified fix: `bevy_time`'s own test suite
(`fixed_main_schedule_should_run_with_time_plugin_enabled`,
`bevy_time-0.19.1/src/lib.rs:246`) drives deterministic time by inserting
`TimeUpdateStrategy::ManualDuration(duration)` as a resource and just calling
`app.update()` — that resource is what `time_system` reads to build
`Time<Real>`'s delta, instead of the wall clock. Two further gotchas verified
against `bevy_time-0.19.1/src/real.rs:88-109`:

- `Time::<Real>::update_with_instant` returns *without* advancing on the very
  first call ever (there is no previous instant to diff against — it only
  records a baseline). So the **first** `app.update()` after inserting
  `TimeUpdateStrategy::ManualDuration` always reports `delta == 0`; the
  configured duration only takes effect from the second `app.update()`
  onward. Bevy's own test above accounts for this explicitly ("Frame 0:
  Fixed update should not have run yet").
- `Time::<Virtual>::DEFAULT_MAX_DELTA` is 250ms
  (`bevy_time-0.19.1/src/virt.rs:79`), so a `ManualDuration` larger than that
  (our tests use 0.5s/1.0s) is silently clamped to 250ms by
  `advance_with_raw_delta`. Harmless for assertions that only check "moved at
  all" / "stayed in bounds", but worth knowing before asserting an exact
  distance travelled in a test.

Corrected pattern used in `src/boid.rs`'s tests:

```rust
app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_secs_f32(0.5)));
app.update(); // warm-up: establishes Time<Real>'s baseline instant, delta == 0
app.update(); // delta now reflects the configured duration (clamped to 250ms max)
```

### Task 6 (`src/flocking.rs`): a bare `#[expect(dead_code)]` on `plugin` fails under `-D warnings` because the function is dead in one compilation and live in another

`boid::plugin` (Task 5) is never called by anything, including its own
module's tests, so a single `#[expect(dead_code, reason = "...")]` is
fulfilled in every compilation and stays quiet. `flocking::plugin` looked like
the same situation — nothing outside tests calls it until `SimulationPlugin`
(Task 9) exists — so the same attribute was tried first. It is not the same
situation: this module's *own* tests call `crate::flocking::plugin(&mut app)`
directly (per the task-6 brief's `sim_app` helper), and `cargo test`/`cargo
clippy --tests` compiles the whole file a second time with `--cfg test`.

- Plain `#[expect(dead_code, ...)]`, checked with `cargo clippy --all-targets
  --all-features -- -D warnings`:
  - the **lib** target (no `cfg(test)`, `plugin` genuinely unused) — clean,
    the expectation is fulfilled.
  - the **tests** target (`cfg(test)` on, `plugin` called by `sim_app`) —
    ```
    warning: this lint expectation is unfulfilled
       --> src/flocking.rs:251:10
        |
    251 | #[expect(dead_code, reason = "wired into SimulationPlugin in Task 9")]
        |          ^^^^^^^^^
        = note: `#[warn(unfulfilled_lint_expectations)]` on by default
    ```
    which `-D warnings` promotes to a hard error, failing the exact command
    the brief's own "lint and commit" step runs.

`#[expect]`'s contract only works when an item's liveness is the same in
every compilation of it; `#[cfg(test)]`-callable code is precisely the case
where that assumption breaks. Two fixes were considered: a bare
`#[allow(dead_code)]` (works everywhere, but never tells you when Task 9's
wiring makes it obsolete), or gating the expectation to the build where the
function is actually dead:

```rust
#[cfg_attr(
    not(test),
    expect(dead_code, reason = "wired into SimulationPlugin in Task 9")
)]
pub(crate) fn plugin(app: &mut App) {
```

Verified clean on both targets with this form:
`cargo clippy --all-targets --all-features -- -D warnings` → `Finished` with
no warnings, and `cargo test` still runs `sim_app`'s call to `plugin` in the
`cfg(test)` build. Worth checking on any future `pub(crate) fn plugin` (or
similar) that a task's own tests call directly, rather than reaching for the
Task 5 pattern by default.

### Task 8 (`src/input.rs`): `ButtonInput::press` is a no-op for `just_pressed` when the key is already in `pressed`, and `clear` does not remove it from `pressed`

The task-8 brief's test helper simulates a discrete keypress as:

```rust
fn press(app: &mut App, key: KeyCode) {
    app.world_mut().resource_mut::<ButtonInput<KeyCode>>().press(key);
    app.update();
    app.world_mut().resource_mut::<ButtonInput<KeyCode>>().clear();
}
```

Two of the brief's own tests (`space_toggles_pause`, `g_toggles_the_debug_overlay`)
call `press(&mut app, SAME_KEY)` twice in a row, expecting each call to
register as a fresh `just_pressed` event. It does not — the *first* assertion
after the second press fails. This is not a compile error, it's a logic bug in
the test as given. Verified against
`$R/bevy_input-0.19.1/src/button_input.rs:149`:

```rust
pub fn press(&mut self, input: T) {
    // Returns `true` if the `input` wasn't pressed.
    if self.pressed.insert(input.clone()) {
        self.just_pressed.insert(input);
    }
}
```

`just_pressed` is only set when `pressed.insert` reports the key was *not*
already present. `clear` (`button_input.rs:252`) only empties `just_pressed`
and `just_released` — it never touches `pressed`:

```rust
pub fn clear(&mut self) {
    self.just_pressed.clear();
    self.just_released.clear();
}
```

So after the first `press(app, KeyCode::Space)` + `clear()`, `Space` is still
in the `pressed` set. The second `press(app, KeyCode::Space)` call's
`pressed.insert(Space)` returns `false` (already present), so `just_pressed`
is never populated the second time, and `handle_keyboard`'s
`keys.just_pressed(KeyCode::Space)` sees nothing to toggle on.

Verbatim failure with the brief's original helper:

```
thread 'input::tests::space_toggles_pause' panicked at src/input.rs:121:9:
assertion failed: !app.world().resource::<SimPaused>().0
```

(the failing assertion is the *third* one — after the second press, the
resource is still `true` from the first toggle, because the second press
never registered.)

Fix applied: swap the trailing `clear()` for `reset(key)`
(`button_input.rs`, clears `pressed` + `just_pressed` + `just_released` for
one input), so each `press()` call fully simulates an independent tap:

```rust
fn press(app: &mut App, key: KeyCode) {
    app.world_mut().resource_mut::<ButtonInput<KeyCode>>().press(key);
    app.update();
    app.world_mut().resource_mut::<ButtonInput<KeyCode>>().reset(key);
}
```

All four of the brief's tests pass unchanged otherwise. Worth checking on any
future headless keyboard/mouse test that presses the *same* input more than
once without an intervening `release`/`reset`: `clear()` alone is not enough.

### Task 9 (`src/lib.rs`): `WindowResolution` has no `From<(f32, f32)>`; the brief's `resolution: resolution.into()` does not compile

The task-9 brief's `run()` builds the window resolution as:

```rust
let resolution = (config.width, config.height); // (f32, f32)
// ...
Window {
    resolution: resolution.into(),
    // ...
}
```

`SimConfig::width`/`height` are `f32` (logical pixels), so this needs
`From<(f32, f32)> for WindowResolution`. It does not exist. Verified against
`bevy_window-0.19.1/src/window.rs:1044-1062`: the only tuple/array/vector
`From` impls are `From<(u32, u32)>`, `From<[u32; 2]>` and `From<UVec2>` (all
physical-pixel, integer). Verbatim error:

```
error[E0277]: the trait bound `WindowResolution: From<(f32, f32)>` is not satisfied
  --> src/lib.rs:97:40
   |
97 |                 resolution: resolution.into(),
   |                                        ^^^^ the trait `From<(f32, f32)>` is not implemented for `WindowResolution`
```

Fix: build the `WindowResolution` directly with its `(u32, u32)`-physical-pixel
constructor instead of relying on a tuple conversion:

```rust
let resolution = bevy::window::WindowResolution::new(config.width as u32, config.height as u32);
```

`WindowResolution` is not re-exported through `bevy::prelude`; it must be
named via `bevy::window::WindowResolution` (`bevy_window` is re-exported at
crate root as `bevy::window`, confirmed against the same file).

### Task 9 (`tests/simulation.rs`): `TimeUpdateStrategy::FixedTimesteps(1)` behaves exactly as documented, including the same first-frame zero-delta gotcha as `ManualDuration`

The task-9 brief predicted a possible need for a warm-up `app.update()` before
the first counted `tick()`, by analogy with Task 5's `ManualDuration` finding.
Verified against `bevy_time-0.19.1/src/lib.rs:120-122` (doc comment) and
`real.rs:96-104` (implementation):

- `time_system`'s `FixedTimesteps(factor)` arm calls
  `real_time.update_with_duration(fixed_time.timestep() * factor)`, i.e. with
  `factor = 1` it advances `Time<Real>` by exactly one fixed timestep every
  frame — matching the doc comment ("a call to `App::update` will always run
  the fixed loop exactly n times") — no clamping surprises like
  `ManualDuration`'s 250ms `Time<Virtual>::DEFAULT_MAX_DELTA` cap, since one
  fixed timestep (e.g. 16.67ms at 60Hz) is far under that ceiling.
- `update_with_duration` still routes through `update_with_instant`
  (`real.rs:88-95`), whose very first call on any `Time<Real>` only records a
  baseline `last_update`/`first_update` instant and returns without calling
  `advance_by` — so the first `app.update()` after inserting
  `TimeUpdateStrategy::FixedTimesteps(1)` reports a zero delta regardless of
  the strategy, exactly like `ManualDuration`.

In this codebase that first zero-delta frame is free: `headless()` already
needs one `app.update()` to run `Startup` (spawning the boids) before any
test can query them, so that same call absorbs the zero-delta frame and
`tick()` (which just calls `app.update()` in a loop) drives exactly one fixed
tick plus one `Update` per call from then on, with no separate warm-up logic
needed inside `tick()` itself.

### Task 9 (`src/config.rs`): `perception_radius: 45.0` was too small for the headless integration tests' reduced-population scenarios to flock reliably

`tests/simulation.rs`'s `headings_converge_over_time` (400 boids, a
600x600 arena, seed 19) failed with the Task-1 default `perception_radius:
45.0`: `after < before * 0.85` measured `0.848` vs a required `0.786`
(`before * 0.85`), i.e. only an 8% variance reduction over 600 ticks instead
of the required 15%.

This is not a flocking-rule bug — `separation`/`alignment`/`cohesion` are
each covered by passing pure-function unit tests in `src/flocking.rs`, and
the full production defaults (1500 boids, 1280x720) already converge well
(measured ratio ~0.77 at the same tick count). The problem is specific to the
test's much smaller population: at `perception_radius: 45.0` each boid in a
400-boid population only has ~2-6 neighbours on average (measured with a
disposable diagnostic test against `SpatialGrid`/`for_each_candidate`
directly), too few for the flock to reach a shared heading quickly — a
classic under-connected-neighbourhood failure mode in Reynolds-style boids,
not a weight-sign or force-magnitude bug (`max_force` sweeps from 400 up to
3200 made no measurable difference to convergence speed, ruling out the
steering-force clamp as the bottleneck).

Fix: raised the default `perception_radius` from `45.0` to `70.0` in
`SimConfig::default()`. `separation_radius` (20.0) stays well inside it, so
`SimConfig::validate()`'s `separation_radius <= perception_radius` invariant
holds. Re-measured with the wider radius: the exact failing test's ratio
drops to `0.66` (order of magnitude more headroom than the `0.85` bar), and
the full suite (`cargo test`) passes, including every other test that reads
`SimConfig::default()` without overriding `perception_radius`. No test in the
suite asserts the literal value `45.0`.

### Task 13 correction (`src/config.rs`): the Task 9 entry above is wrong -- `perception_radius: 70.0` treated a margin-ratio bug as a neighbour-count bug

This is not a Bevy API fact; it corrects a design-decision entry recorded
above, per this file's own "record the correction" rule.

The real defect diagnosed in Task 13: `headings_converge_over_time` used
`boids: 400` in a `600x600` box with the default `edge_margin: 120.0`. That
margin band covers 120/300 = 40% of each half-axis, so edge steering (not
flocking) dominated the interior on some seeds -- an independent reviewer's
convergence matrix (3 seeds, both `r=45` and `r=70`, both the `600x600` test
box and production's `1280x720`) confirmed this directly: fixing only the
margin-to-box ratio (scaling `edge_margin` to production's 120/1280 = 9.4%)
made the exact failing seed pass at `r=45`, with `perception_radius`
untouched. Raising `perception_radius` to `70.0` had incidentally masked the
margin bug (more neighbours partially compensates for a shrunken usable
interior) rather than fixing it, and using a *different* box/margin
combination than Task 9's original failing case for the "prod-scale" and
"r=70" comparison rows meant the entry above never isolated which variable
actually mattered.

Worse, `perception_radius: 70.0` was independently the wrong direction for a
second, unrelated reason surfaced in Task 13: the three steering rules had
incommensurate units (`separation` returned `Σoffset/d²`, dimensionally
`1/length`, while `alignment`/`cohesion` returned `length` and
`length/time`), so `separation_weight` could not actually balance against
the other two -- separation lost by roughly 170:1 regardless of its weight.
A *wider* `perception_radius` gives every boid more neighbours pulling it
toward cohesion/alignment, which made the user-visible symptom (boids
clumping and overlapping) measurably worse, not better. Task 13 fixed the
units bug (all three rules now return a Reynolds-form desired-velocity-minus-
current-velocity, bounded by `~2*max_speed`) and reverted `perception_radius`
to `45.0`; see `task-13-report.md` for the tuned `separation_radius`/weight
values and the anti-overlap test that pins the fix.

Lesson for next time: when a test fails only in a shrunk/rescaled test
fixture and passes at production scale, suspect the fixture's *other*
scaled-down parameters (here, `edge_margin` not being rescaled with the box)
before reaching for a production-default change -- and re-measure any such
change across multiple seeds, not the one seed that was failing.
