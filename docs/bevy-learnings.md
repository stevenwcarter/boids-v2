# Bevy 0.19 learnings

A consolidated, **verified** log of concrete facts about Bevy 0.19.1 discovered
while building this project. Harvested into a `bevy-developer` agent
(`~/.claude/agents/bevy-developer.md`) and a `bevy-knowledge` skill
(`~/.claude/skills/bevy-knowledge/SKILL.md`).

- **Only what was verified made it into this file.** Every claim below cites a
  path under `$R` (defined next), an official Bevy example, this project's own
  source/commits, or a compiler error actually seen. Anything that could not be
  traced to one of those was removed during the final consolidation pass
  (Task 11), rather than kept as a plausible-sounding gap-filler.
- **The correction is recorded, not just the final fact**, where a wrong turn
  was informative — most importantly the `perception_radius` story below,
  which cost real time precisely because the first fix (Task 9) treated a
  symptom instead of the two actual root causes (Task 13).

Registry root used below, abbreviated as `$R`:
`~/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f`

---

## Feature profiles replaced the old à-la-carte feature list

`default = ["2d", "3d", "ui", "audio"]` (`$R/bevy-0.19.1/Cargo.toml`).

- `2d = ["default_app", "default_platform", "2d_bevy_render", "scene", "picking"]`
- `default_platform` is where `bevy_winit`, `x11`, `wayland`, `webgl2`,
  `multi_threaded` and `default_font` live.
- **`ui` is no longer implied by `2d` or `3d`.** A 2D app that wants any
  `Text`/`Node` UI must add `"ui"` explicitly. This is a 0.18→0.19 breaking
  change and the most likely thing to bite when porting.
- `audio` is likewise no longer implied by the defaults.

So `default-features = false, features = ["2d"]` is a legitimate, well-supported
configuration — not a fragile hand-rolled feature set. This project ships with
exactly that profile (`Cargo.toml`) and never needed to widen it; `bevy_gizmos`
(used by `src/debug.rs`) is already included in `2d`, at no extra cost.

## Resources are components now, but you still don't derive `Component`

0.19 stores resources as components on singleton entities. Despite that,
`#[derive(Resource)]` **no longer also derives `Component`**, and deriving both
on the same type is the documented migration error. Derive `Resource` alone.

Confirmed by reading `bevy_ecs_macros-0.19.1/src/resource.rs`: the
`#[derive(Resource)]` expansion generates a full `Component` impl internally
(`Resource: Component`, `bevy_ecs-0.19.1/src/resource.rs:87`) *and* the
`Resource` marker impl — so hand-writing `impl Resource for T {}` to dodge the
derive is not a viable shortcut; the derive macro does real work
(`derive_component.impl_component`), not just marker-trait bookkeeping.

## Required components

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

**The attribute under-reports what a component actually pulls in.** `Mesh2d`
requires only `Transform` at the type level
(`$R/bevy_mesh-0.19.1/src/components.rs:44` — just `#[require(Transform)]`).
`Visibility` and `VisibilityClass` are *not* in that attribute; they are
registered at runtime by a plugin instead:

```rust
// $R/bevy_camera-0.19.1/src/visibility/mod.rs:502
.register_required_components::<Mesh2d, Visibility>()
.register_required_components::<Mesh2d, VisibilityClass>()
```

So reading `#[require]` alone is not sufficient — grep for
`register_required_components::<YourType` too. Practical upshot for this
project: spawning `Mesh2d` under `DefaultPlugins` (`src/render.rs`'s
`attach_boid_visuals`) gets visibility automatically, but a `MinimalPlugins`
test app does **not** register it, and that is fine because nothing renders
there.

## Verified signatures (do not guess these)

| Item | Signature | Source |
| --- | --- | --- |
| `Time::<Fixed>::from_hz` | `fn from_hz(hz: f64) -> Self` | `bevy_time-0.19.1/src/fixed.rs:105` |
| `Time::<Fixed>::timestep` | `fn timestep(&self) -> Duration` | `bevy_time-0.19.1/src/fixed.rs:114` |
| `Time::<Fixed>::accumulate_overstep` | `fn accumulate_overstep(&mut self, delta: Duration)` — doc-comment says "provided for use in tests" | `bevy_time-0.19.1/src/fixed.rs:189` |
| `Time::<Real>::update_with_instant` | `fn update_with_instant(&mut self, instant: Instant)` — first call ever only records a baseline, reports zero delta | `bevy_time-0.19.1/src/real.rs:99` |
| `Time::<Real>::update_with_duration` | `fn update_with_duration(&mut self, duration: Duration)` | `bevy_time-0.19.1/src/real.rs:88` |
| `Time::<Virtual>::DEFAULT_MAX_DELTA` | `Duration::from_millis(250)` — silently clamps any larger `ManualDuration` | `bevy_time-0.19.1/src/virt.rs:86` |
| `Camera::viewport_to_world_2d` | `fn viewport_to_world_2d(&self, camera_transform: &GlobalTransform, viewport_position: Vec2) -> Result<Vec2, ViewportConversionError>` | `bevy_camera-0.19.1/src/camera.rs:709` |
| `Query::single` | `fn single(&self) -> Result<ROQueryItem<'_, 's, D>, QuerySingleError>` — `Result`, not `Option` | `bevy_ecs-0.19.1/src/system/query.rs:2097` |
| `Query::par_iter_mut` | `fn par_iter_mut(&mut self) -> QueryParIter<'_, 's, D, F>` | `bevy_ecs-0.19.1/src/system/query.rs:1302` |
| `Gizmos::circle_2d` | `fn circle_2d(&mut self, isometry: impl Into<Isometry2d>, radius: f32, color: impl Into<Color>)` | `bevy_gizmos-0.19.1/src/circles.rs:167` |
| `Gizmos::rect_2d` | `fn rect_2d(&mut self, isometry: impl Into<Isometry2d>, size: Vec2, color: impl Into<Color>)` | `bevy_gizmos-0.19.1/src/gizmos.rs:902` |
| `Gizmos::line_2d` | `fn line_2d(&mut self, start: Vec2, end: Vec2, color: impl Into<Color>)` | `bevy_gizmos-0.19.1/src/gizmos.rs:726` |
| `World::run_schedule` | `fn run_schedule(&mut self, label: impl ScheduleLabel)` | `bevy_ecs-0.19.1/src/world/mod.rs:3922` |
| `WindowResolution::new` | `fn new(physical_width: u32, physical_height: u32) -> Self` — only integer/physical-pixel `From` impls exist (`(u32,u32)`, `[u32;2]`, `UVec2`); **no `From<(f32,f32)>`** | `bevy_window-0.19.1/src/window.rs:923,1044-1062` |
| `ButtonInput::press` | `fn press(&mut self, input: T)` — sets `just_pressed` only if not already in `pressed` | `bevy_input-0.19.1/src/button_input.rs:149` |
| `ButtonInput::clear` | `fn clear(&mut self)` — empties `just_pressed`/`just_released` only; **leaves `pressed` untouched** | `bevy_input-0.19.1/src/button_input.rs:252` |
| `ButtonInput::reset` | `fn reset(&mut self, input: T)` — clears `pressed` + `just_pressed` + `just_released` for one input | `bevy_input-0.19.1/src/button_input.rs:234` |
| `Time<Virtual>::pause`/`unpause`/`is_paused` | `fn pause(&mut self)` / `fn unpause(&mut self)` / `fn is_paused(&self) -> bool` — methods on `Time<Virtual>` specifically, not the generic `Time<T>` | `bevy_time-0.19.1/src/virt.rs:210-227` |
| `Time<T>::advance_by` | `fn advance_by(&mut self, delta: Duration)` — sets `self.delta` directly (not additive to the *current* delta) and adds to `elapsed`; generic, works on `Time<Virtual>`/`Time<Fixed>`/etc, bypasses any pause-state check | `bevy_time-0.19.1/src/time.rs:223` |
| `run_fixed_main_schedule` | `fn run_fixed_main_schedule(world: &mut World)` — reads `Time<Virtual>::delta()`, accumulates into `Time<Fixed>`'s overstep, runs `FixedMain` while `expend()` is true, then resyncs the generic `Time` resource from `Time<Virtual>` again | `bevy_time-0.19.1/src/fixed.rs:243` |
| `RunFixedMainLoopSystems::BeforeFixedMainLoop` | a `SystemSet` in the `RunFixedMainLoop` schedule, ordered before `run_fixed_main_schedule`'s own `FixedMainLoop` set; `RunFixedMainLoop` itself runs after `First`/`PreUpdate` and before `Update` in `MainScheduleOrder`'s default order | `bevy_app-0.19.1/src/main_schedule.rs:225-227,330-335,402-446` |

**`viewport_to_world_2d` and `Query::single` both return `Result`, not
`Option`.** Easy to get wrong from older-Bevy muscle memory; both changed from
`Option` in an earlier release. This project's `track_pointer`
(`src/input.rs`) and `sync_world_bounds`/`draw_debug_overlay` all use
`let Ok(x) = q.single() else { ... }`, never `if let Some`.

**2D gizmo positional args are `impl Into<Isometry2d>`, not `Vec2`.** A bare
`Vec2` does convert, so `gizmos.circle_2d(pos, r, color)` compiles (used as-is
in `src/debug.rs`) — but `Isometry2d::new(pos, rot)` is what you need the
moment rotation matters.

**`ButtonInput::press` + `clear` does not simulate two independent key taps.**
`press` only marks `just_pressed` on the transition into `pressed`; `clear`
never empties `pressed`. A test helper that does `press(key); app.update();
clear();` and then calls itself again on the *same* key will see nothing on
the second call, because the key is still `pressed` from the first tap. Use
`reset(key)` instead of `clear()` in the helper to fully release the key
between simulated taps. (`src/input.rs`'s test module; see the compiler/test
failure transcript further down.)

## `MinimalPlugins` contents (for headless tests)

`$R/bevy_internal-0.19.1/src/default_plugins.rs:163`:
`TaskPoolPlugin`, `FrameCountPlugin`, `TimePlugin`, `ScheduleRunnerPlugin`.

Notably **absent**: `AssetPlugin`, `InputPlugin`, `WindowPlugin`,
`RenderPlugin`. A plugin meant to be paired with `MinimalPlugins` in a headless
test — this project's `SimulationPlugin` — must not register any system that
needs `Assets<T>` or `ButtonInput<T>`; those only exist once `AssetPlugin`/
`InputPlugin` (part of `DefaultPlugins`) are present. `src/lib.rs`'s
`SimulationPlugin::build` deliberately calls only `boid::plugin` and
`flocking::plugin`; `render::plugin`/`input::plugin`/`debug::plugin` are
layered on separately by `run()`, verified by `tests/simulation.rs` pairing
`SimulationPlugin` with bare `MinimalPlugins` and passing.

`TimePlugin` **is** included, so `Time<Fixed>` exists in a `MinimalPlugins`
app. `Fixed`, `Virtual`, `Real`, `Time` are all in `bevy_time::prelude`
(`bevy_time-0.19.1/src/lib.rs:38`).

## Driving deterministic time in a headless test

`TimePlugin`'s `time_system` runs in `First` on **every** `app.update()` call
and unconditionally resyncs `Time<Virtual>` (and the generic `Time`) from
`Time<Real>`'s delta:

```rust
// bevy_time-0.19.1/src/virt.rs:280 (update_virtual_time)
let raw_delta = real.delta();
virt.advance_with_raw_delta(raw_delta);   // overwrites virt.delta from real's delta
*current = virt.as_generic();             // then overwrites the generic Time resource
```

So calling `Time::<Virtual>::advance_by(..)` directly, then `app.update()`,
does **not** work — whatever was set is discarded before `Update` runs, because
`advance_with_raw_delta` *sets* `delta` from `Time<Real>` rather than adding to
it. Concretely, this made `integrate_positions` see `delta_secs() == 0.0` every
time in an early version of `src/boid.rs`'s tests
(`integration_moves_a_boid_along_its_velocity` failed with `x = 0`).

`bevy_time`'s own test suite
(`fixed_main_schedule_should_run_with_time_plugin_enabled`,
`bevy_time-0.19.1/src/lib.rs:248`) shows the two sanctioned mechanisms: insert
a `TimeUpdateStrategy` resource, which `time_system` reads to build
`Time<Real>`'s delta instead of the wall clock (`bevy_time-0.19.1/src/lib.rs:107-182`):

- **`TimeUpdateStrategy::ManualDuration(duration)`** — every `app.update()`
  advances `Time<Real>` by exactly `duration`, clamped by
  `Time::<Virtual>::DEFAULT_MAX_DELTA` (250ms — see the signature table above).
  Fine for assertions that only check "moved at all" / "stayed in bounds"; not
  for asserting an exact distance travelled unless `duration <= 250ms`.
- **`TimeUpdateStrategy::FixedTimesteps(factor)`** — `time_system` calls
  `real_time.update_with_duration(fixed_time.timestep() * factor)`, so with
  `factor = 1` every `app.update()` advances by exactly one fixed timestep and
  the `FixedUpdate` schedule runs exactly once per call, with no clamping
  concern (one timestep, e.g. 16.67ms at 60Hz, is far under 250ms). This is
  what `tests/simulation.rs` uses.

**Both strategies share a first-frame gotcha.** `Time::<Real>::update_with_instant`
returns without advancing on the very first call on any `Time<Real>` (there is
no previous instant to diff against — it only records a baseline,
`bevy_time-0.19.1/src/real.rs:99`), and both `ManualDuration` and
`FixedTimesteps` route through it. So the **first** `app.update()` after
inserting either strategy always reports `delta == 0`; the configured
advancement only takes effect from the second `app.update()` onward. In this
project that first zero-delta frame is free: `headless()`
(`tests/simulation.rs`) already needs one `app.update()` to run `Startup`
(spawning the boids) before anything can be queried, so that same call absorbs
the zero-delta frame and every subsequent `tick()` call drives exactly one
fixed tick, with no separate warm-up logic needed.

Corrected pattern used throughout this project's tests:

```rust
app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_secs_f32(0.5)));
app.update(); // warm-up: establishes Time<Real>'s baseline instant, delta == 0
app.update(); // delta now reflects the configured duration (clamped to 250ms max)
```

## `#[expect(dead_code)]` breaks when a function's liveness differs between `cfg(test)` and not

`#[expect(lint, ...)]`'s contract requires the lint to actually fire in
*every* compilation of the item; `cargo test`/`cargo clippy --tests` compiles
the crate a second time with `--cfg test` on. A `pub(crate) fn plugin` that is
genuinely unused outside tests (fine with a bare `#[expect(dead_code, ...)]`)
becomes a problem the moment that module's *own* tests call it directly:
`unfulfilled_lint_expectations` fires (warn-by-default), which `-D warnings`
promotes to a hard error.

```
warning: this lint expectation is unfulfilled
   --> src/flocking.rs:251:10
    |
251 | #[expect(dead_code, reason = "wired into SimulationPlugin in Task 9")]
    |          ^^^^^^^^^^
    = note: `#[warn(unfulfilled_lint_expectations)]` on by default
```

Fix: gate the expectation to the build where the function is actually dead —
`flocking::plugin`'s own tests call it, `boid::plugin`'s and `render::plugin`'s
do not, so only the former needed this form:

```rust
#[cfg_attr(
    not(test),
    expect(dead_code, reason = "wired into SimulationPlugin in Task 9")
)]
pub(crate) fn plugin(app: &mut App) {
```

Worth checking on any `pub(crate) fn plugin` (or similar) whose own tests call
it directly, rather than reaching for the bare `#[expect]` by default. (Once
`SimulationPlugin` genuinely wired every module's `plugin` fn together, all of
these attributes were removed entirely — see `src/lib.rs`.)

## `getrandom` cannot be kept out of a Bevy dependency graph

Verified with `cargo tree -i`:

- `getrandom 0.3` ← `ahash` ← `winit` ← `bevy_winit`
- `getrandom 0.4` ← `uuid` ← `bevy_asset`, `bevy_a11y`, `accesskit`

So "no getrandom" is not an achievable goal for a Bevy app, and a future
`wasm32-unknown-unknown` build will need
`RUSTFLAGS=--cfg getrandom_backend="wasm_js"` regardless of what the app itself
does.

What *is* controllable is not adding another `rand_core`. `rand 0.10.2` with
`default-features = false, features = ["std"]` depends on `rand_core 0.10.1`
alone, and `rand_chacha 0.10.0` depends on `ppv-lite86` + the same
`rand_core 0.10.1`. Pairing `rand` and `rand_chacha` at matching majors is what
guarantees a single `rand_core` (verified for this project via
`cargo tree -p rand@0.10 --depth 1 -e normal`).

## `rand` 0.10's `random_range` needs `RngExt` in scope, not `Rng`

`rand::Rng` is a re-export of `rand_core::Rng` (`$R/rand-0.10.2/src/lib.rs:59`),
which only has `next_u32`/`next_u64`/`fill_bytes`
(`$R/rand_core-0.10.1/src/lib.rs:49`). `random_range` lives on a *different*
trait, `RngExt` (`$R/rand-0.10.2/src/rng.rs:56` — `pub trait RngExt: Rng`,
blanket-implemented for every `Rng` at line 321), whose own doc comment says:
"This trait must usually be brought into scope via `use rand::RngExt;` or
`use rand::prelude::*;`".

Verbatim compiler error with `use rand::{Rng, SeedableRng};`:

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

Fix: `use rand::{RngExt, SeedableRng};`. Verified against `Cargo.lock`: this
project pins `rand 0.10.2` / `rand_core 0.10.1` / `rand_chacha 0.10.0`,
matching the registry copies cited above. Hit twice independently
(`src/spatial.rs`, then `src/boid.rs`), both times against test code that
predated the fix.

## `#[derive(Resource)]` cannot be skipped even for a "plain data, no Bevy" struct

`SimConfig` (`src/config.rs`) is documented as platform-independent plain
data, but the moment any system takes `Res<SimConfig>` (every steering,
spawning, and rendering system in this crate does), the struct must derive
`Resource`. Missing it fails at the call site, not the definition:

```
error[E0277]: `SimConfig` is not a `Resource`
   --> src/boid.rs:73:13
    |
 73 |     config: Res<SimConfig>,
    |             ^^^^^^^^^^^^^^ invalid `Resource`
    |
    = note: consider annotating `SimConfig` with `#[derive(Resource)]`
```

Deriving `Resource` alone adds no systems and does not change construction on
any platform — it does not compromise a "no Bevy systems, no platform
specifics" design goal for a config struct, it only makes the struct usable as
`Res<T>`.

## Cargo: a `[target.*]` linker table in `Cargo.toml` is silently ignored

It only takes effect in `.cargo/config.toml`. The sibling project
`~/src/bevy/bouncing-balls-bevy` has one in its `Cargo.toml` and has therefore
never actually been using mold, with no warning of any kind. This project's
`.cargo/config.toml` places the linker table correctly.

## `WindowResolution` has no `From<(f32, f32)>`

`SimConfig::width`/`height` are `f32` (logical pixels); building a `Window`'s
`resolution` field via `(config.width, config.height).into()` does not
compile:

```
error[E0277]: the trait bound `WindowResolution: From<(f32, f32)>` is not satisfied
  --> src/lib.rs:97:40
   |
97 |                 resolution: resolution.into(),
   |                                        ^^^^ the trait `From<(f32, f32)>` is not implemented for `WindowResolution`
```

Only integer/physical-pixel `From` impls exist (see the signature table).
Fix: build it directly with the `(u32, u32)` constructor —
`WindowResolution::new(config.width as u32, config.height as u32)` — and note
`WindowResolution` is not re-exported through `bevy::prelude`; it must be
named via `bevy::window::WindowResolution`.

## Steering rules must be commensurate — the project's most expensive bug

**Symptom:** boids visibly overlapped/clumped at steady state no matter how
`separation_weight` was tuned.

**First (wrong) diagnosis, Task 9:** a headless integration test
(`headings_converge_over_time`, 400 boids in a 600×600 box) failed to show
enough heading convergence at `perception_radius: 45.0`. Sweeping
`perception_radius` alone (400 boids/600×600/seed 19: 45→ratio 0.917 fail,
70→0.66, 90→0.64) made the test pass, so the default was raised to `70.0`.

**What was actually wrong, found in Task 13, two independent bugs:**

1. **Test-fixture bug, not a simulation bug.** The failing test's
   `edge_margin: 120.0` was left unscaled against its shrunk `600x600` box —
   120/300 = 40% of each half-axis, versus production's `120/1280` = 9.4% — so
   edge-turn steering, not flocking, dominated the interior on some seeds.
   Fixing only the margin-to-box ratio made the exact failing seed pass with
   `perception_radius` untouched.
2. **The three steering rules returned incommensurate units.** Pre-Task-13
   (commit `8bd7390`, `src/flocking.rs`):
   ```rust
   pub fn separation(pos: Vec2, neighbours: &[Agent], radius: f32) -> Vec2 {
       // force += offset / (distance * distance)  -- dimensionally 1/length
   }
   pub fn alignment(vel: Vec2, neighbours: &[Agent]) -> Vec2 {
       // average - vel  -- length/time (velocity)
   }
   pub fn cohesion(pos: Vec2, neighbours: &[Agent]) -> Vec2 {
       // centroid - pos  -- length (position)
   }
   ```
   `separation` was dimensionally `1/length` while `alignment`/`cohesion` were
   `length/time` and `length`. Weighting three values in different units
   together (`separation * w1 + alignment * w2 + cohesion * w3`) makes the
   weights meaningless regardless of their numbers: with this project's old
   defaults (`separation_radius: 20.0`, `perception_radius: 45.0`,
   `min_speed`/`max_speed`: 80.0/220.0), a near-contact separation term is
   `~1/7 ≈ 0.14` in magnitude, a typical cohesion pull averages roughly a third
   of `perception_radius` (`~15-25`), and alignment between two
   oppositely-headed neighbours can reach `2 * max_speed` (`~440`) — separation
   was losing to the other two rules by roughly two orders of magnitude
   (`docs/bevy-learnings.md`'s own Task 13 note put it at "roughly 170:1")
   *regardless of `separation_weight`*, so no amount of retuning that one knob
   could have fixed the overlap.

   **Fix (commit `50966d8`):** all three rules now compute a desired velocity
   at `max_speed` and return `desired - vel` (Reynolds form), so every rule's
   output lives in velocity units, bounded by roughly `2 * max_speed`, making
   the weights directly comparable ratios. See `src/flocking.rs` for the
   current form.

**Final, verified-correct defaults** (`src/config.rs`, confirmed by the
anti-overlap test below): `perception_radius: 45.0` (reverted — raising it had
only masked the margin bug by giving cohesion more neighbours to pull with, an
independently wrong direction once separation could compete on equal terms),
`separation_radius: 35.0`, `separation_weight: 2.2`, `alignment_weight: 1.0`,
`cohesion_weight: 0.8`.

**Verification, `tests/simulation.rs::boids_do_not_overlap_at_steady_state`**
(1500 boids, 1280×720, seed 41, 600 ticks): mean nearest-neighbour distance
went from `5.48` (below `boid_size` itself) to `17.21`; overlap fraction
(nearest neighbour closer than `boid_size`) from `77.3%` to `2.7%`. Confirmed
the test fails against the reverted pre-Task-13 code
(`mean nearest-neighbour distance 5.4777565 < boid_size 7`), then passes again
restored — see `task-13-report.md` for the full 15-seed tuning sweep and the
`local_alignment` metric that replaced the original global-variance
convergence check (which turned out not to track anything meaningful once
1500 boids settle into several locally-coherent sub-flocks, correct emergent
behaviour that a single global heading average cannot summarise).

**Lesson:** when a test fails only in a shrunk/rescaled fixture and passes at
production scale, suspect the fixture's *other* scaled-down parameters (here,
`edge_margin` not rescaled with the box) before reaching for a production
default change — and re-measure any such change across multiple seeds, not
just the one that was failing. Separately: steering/force-combining code that
sums weighted contributions from different rules needs those contributions in
the same units before the weights mean anything at all; check this before
tuning weights, not after.

**Correction (fix round after Task 13):** the "final, verified-correct
defaults" above and the single-seed verification numbers were not actually
reliable. A separate 15-seed sweep (seeds 19-33) of that exact tuning
(`separation_radius: 35.0`, `separation_weight: 2.2`, `cohesion_weight: 0.8`)
measured overlap fractions from 2.5% up to 11.1% — the single committed test
seed (41, 2.7%) happened to sit near the good end of that range, so "test
green on one seed" did not establish that the tuning reliably prevented
overlap, exactly the failure mode the top-level lesson above already warns
about (measure across multiple seeds, not the one you happened to check).
`tests/simulation.rs::boids_do_not_overlap_at_steady_state` now runs the same
measurement across a fixed 15-seed list and asserts on the worst case. Three
separate sweeps (~800 grid points total) over `separation_weight` x
`separation_radius` x `cohesion_weight` found that `separation_weight`/
`separation_radius` alone plateau around a 6.7% worst-case overlap no matter
how far `separation_weight` is pushed — the Reynolds-form separation push is
bang-bang (full `max_speed` magnitude whenever any neighbour is inside
`separation_radius`, since the accumulated push direction is normalized
before scaling), so over-driving it trades clumping for oscillatory
overshoot rather than removing it. Lowering `cohesion_weight` in the same
sweep (giving separation more room to act before cohesion pulls back) did
help: `separation_weight: 2.0`, `separation_radius: 40.0`, `cohesion_weight:
0.6` brought the worst case across all 15 seeds down to 5.73%, with local
alignment staying in `[0.861, 0.938]` (comfortably above the `0.7`
convergence bar) across the same seeds. No combination found in any of the
three sweeps reliably cleared a 5% worst case — 5.73% is treated as a real
floor set by seed-to-seed spawn variance, not a search that stopped early,
and the test's threshold (`0.07`) is that measured worst case plus a small
margin rather than the originally-hoped-for `0.05`. See
`task-13-fix-report.md` for the full sweep tables.

## Change-detection discipline

`recolour_by_speed` (`src/render.rs`) only writes `MeshMaterial2d` when the
speed bucket actually changes, gated by the `PaletteIndex` component:
writing it unconditionally every frame would mark every boid's material
changed every frame and defeat Bevy's change-detection-based render batching
for the entire flock, silently, with no compiler warning.

## `run_if` on a system in `Update` cannot gate pause consistently with a `FixedUpdate` step request

**Symptom (the project's Critical fix-wave bug):** `integrate_positions` was
registered in `Update` with no run condition at all, so `SimPaused` stopped
`FixedUpdate` steering but not per-frame position integration — 220 world
units of drift (exactly `max_speed`) over 60 paused frames, boids pinned
against the edge clamp within seconds.

**The tempting fix does not work.** Adding `.run_if(simulation_should_run)`
(the same condition gating the `FixedUpdate` `SimSet` chain) directly to
`integrate_positions` breaks single-stepping. Verified in
`bevy_app-0.19.1/src/main_schedule.rs`: `MainScheduleOrder`'s default order is
`First, PreUpdate, RunFixedMainLoop, Update, PostUpdate, Last` — `RunFixedMainLoop`
(which runs `FixedUpdate` zero-or-more times, and where `clear_step_request`
consumes `StepOnce`) always completes *before* `Update` runs in the same
frame. So on a single-step frame, `FixedUpdate` runs and clears `StepOnce`
first, and only then does `Update` evaluate `simulation_should_run` — by which
time `step.0` is already `false`. The boid would steer but never move.

**The correct fix drives both schedules from one clock instead of gating two
systems separately.** `Time<Virtual>` (`bevy_time-0.19.1/src/virt.rs`) is the
resource both schedules already key off of:

- `run_fixed_main_schedule` (`bevy_time-0.19.1/src/fixed.rs:243`) reads
  `Time<Virtual>::delta()` to decide how many `FixedUpdate` ticks to run this
  frame (`world.resource::<Time<Fixed>>().accumulate_overstep(delta)`, then
  `while ...expend() { ... }`), and afterward resyncs the generic `Time`
  resource from `Time<Virtual>` again
  (`*world.resource_mut::<Time>() = world.resource::<Time<Virtual>>().as_generic();`).
- `time_system` (`bevy_time-0.19.1/src/lib.rs:146`, in `First`'s `TimeSystems`
  set) computes `Time<Virtual>`'s delta from `Time<Real>`'s raw delta via the
  private `advance_with_raw_delta`, which zeroes the *effective* delta when
  `Time<Virtual>::is_paused()` is true (`virt.rs:250`) — pausing does not stop
  real time, it scales the virtual delta derived from it to zero.
- Both `run_fixed_main_schedule` and `time_system`'s final resync feed the
  *generic* `Time` resource that `integrate_positions` (`Res<Time>`) reads —
  the same clock, not a second one.

So: `Time<Virtual>::pause()`/`unpause()`/`is_paused()` (all on `Time<Virtual>`
specifically, not the generic `Time<T>`, `virt.rs:210-227`) mirrored from
`SimPaused` **in `First`, ordered `.before(bevy::time::TimeSystems)`** zeroes
the delta both schedules read, with no one-frame lag (ordering before
`TimeSystems` is what lets a pause requested before this `app.update()` call
take effect on this exact frame, since `time_system` reads the flag before
computing delta).

Single-stepping needs a second, differently-timed system: forcing
`Time<Virtual>`'s delta to exactly one `Time::<Fixed>>::timestep()` must
happen *after* `TimeSystems` (so it overrides the zero delta `time_system`
just computed, instead of being immediately clobbered by it) but *before*
`run_fixed_main_schedule` reads it. `RunFixedMainLoopSystems::BeforeFixedMainLoop`
(`bevy_app-0.19.1/src/main_schedule.rs:402`, in the `RunFixedMainLoop`
schedule, which itself runs strictly after `First`) is exactly that hook —
its own doc example is a variable-timestep system that needs to run once
per frame, before the fixed loop consumes the frame's delta. `Time<T>::advance_by`
(`bevy_time-0.19.1/src/time.rs:223`, generic, not `Virtual`-specific) sets
`self.delta` directly and adds to `elapsed` — it bypasses the pause-state
check inside `advance_with_raw_delta` entirely, which is exactly what a
forced override needs.

Net effect verified in `tests/simulation.rs`: pausing stops every boid's
`Transform` from changing at all (not merely "moving less"); single-stepping
moves every boid by exactly one tick's velocity times one fixed timestep,
then the simulation freezes again; unpausing resumes both schedules. A
`world.run_schedule(FixedUpdate)`-based test (bypassing `RunFixedMainLoop`
and `Time<Virtual>` entirely, as `flocking.rs`'s own unit tests do) is
unaffected by any of this and still needs its own `run_if` on the `SimSet`
chain — the two mechanisms are complementary, not redundant, because they
protect two different call paths into the same schedule.

## `js-sys` 0.3.105's `Array`/`Iterator` are generic now, not the old fixed types

Pinned via `Cargo.lock` (already present through `web-sys`/`winit`/`bevy_asset`,
verified with `grep -A2 '^name = "js-sys"' Cargo.lock`): `js-sys 0.3.105`,
`web-sys 0.3.105`, `wasm-bindgen 0.2.128`, `console_error_panic_hook 0.1.7`.
Declaring `js-sys` directly in `Cargo.toml` (needed because `src/web.rs` calls
`.next()` on the `js_sys::Iterator` that `UrlSearchParams::entries()` returns)
cannot introduce a second copy — it resolves to the one already in the lockfile.

Reading `$R/js-sys-0.3.105/src/lib.rs` directly (training-data recall of
js-sys's API is for an older, simpler shape and is wrong here): `Array` and
`Iterator` are now generic — `pub type Array<T = JsValue>` (line 534) and
`pub type Iterator<T = JsValue>` (line 5369) — so `js_sys::Array` /
`js_sys::Iterator` used bare are `Array<JsValue>` / `Iterator<JsValue>` via
the default type parameter, not distinct non-generic types as in older js-sys.
Behind the *default* (non-`js_sys_unstable_apis`) cfg, which this project
never sets, the signatures that matter for query-string parsing are:

- `UrlSearchParams::entries(&self) -> js_sys::Iterator` (`$R/web-sys-0.3.105/src/features/gen_UrlSearchParams.rs:113`)
- `Iterator::next<T: FromWasmAbi>(&self) -> Result<IteratorNext<T>, JsValue>` (`$R/js-sys-0.3.105/src/lib.rs:5376`) — takes `&self`, so the local binding does not need `mut`
- `IteratorNext::done<T>(&self) -> bool` / `IteratorNext::value<T>(&self) -> T` (`$R/js-sys-0.3.105/src/lib.rs:5679,5684`)
- `Array::from(val: &JsValue) -> Array` (`$R/js-sys-0.3.105/src/lib.rs:649`, under `#[cfg(not(js_sys_unstable_apis))]`)
- `Array::get<T>(&self, index: u32) -> T` (`$R/js-sys-0.3.105/src/lib.rs:599`, same cfg) — returns the element directly, not `Option<T>`; `JsValue::as_string(&self) -> Option<String>` (`$R/wasm-bindgen-0.2.128/src/lib.rs:377`) is what turns a missing/non-string element into `None`

## `Window`'s web-only fields, verified against `bevy_window-0.19.1/src/window.rs`

- `canvas: Option<String>` (line 251) — a CSS selector for an existing
  `<canvas>` element; `None` on native, has no effect there.
- `fit_canvas_to_parent: bool` (line 259, defaults to `false`, line ~501) —
  resizes the canvas *backing store* to match its parent every frame. The
  struct's own doc comment warns this becomes a feedback loop (the canvas
  keeps growing) if the parent sizes itself from its children.
- `prevent_default_event_handling: bool` (line 266) — **defaults to `true`**
  (confirmed in `impl Default for Window`, same file), which stops F5,
  Ctrl+R, F12, etc. from reaching the browser while the canvas has focus.
  `src/lib.rs`'s wasm branch of `run()` sets this `false`: a full-tab page
  stealing the reload key is hostile, and `overflow: hidden` on the page
  means there is nothing for Space to scroll anyway. **The flag is broader
  than Bevy's doc comment suggests**: in winit itself (not Bevy) the same
  flag also gates suppression of the `contextmenu` event --
  `winit-0.30.13/src/platform_impl/web/web_sys/canvas.rs:434-441`'s
  `on_context_menu` checks the identical `prevent_default` cell. So setting
  it `false` also re-enables the browser's native right-click menu over the
  canvas; verified live by dispatching a cancelable `contextmenu`
  `PointerEvent` on `#boids` and seeing `defaultPrevented: false`. A page that
  binds an action to right-click (this one binds repel) must call
  `event.preventDefault()` on `contextmenu` itself -- see `web/index.html`.

## Native `cargo clippy` cannot see code gated on `target_family = "wasm"`

`src/web.rs` is declared `#[cfg(target_family = "wasm")] pub mod web;` in
`lib.rs`, so a plain `cargo clippy --all-targets -- -D warnings` on the host
target compiles it out entirely and reports success without ever having
linted a single line of it. The lint only fires once clippy itself targets
wasm:

```
$ RUSTFLAGS='--cfg getrandom_backend="wasm_js"' \
    cargo clippy --target wasm32-unknown-unknown --all-targets -- -D warnings
error: this `if` statement can be collapsed
  --> src/web.rs:59:9
   |
59 | /         if pair.length() == 2 {
60 | |             if let (Some(key), Some(value)) = (pair.get(0).as_string(), pair.get(1).as_string()) {
61 | |                 pairs.push((key, value));
62 | |             }
63 | |         }
   | |_________^
   = note: `-D clippy::collapsible-if` implied by `-D warnings`
```

Fixed with a `let`-chain (stable on edition 2024):
`if pair.length() == 2 && let (Some(key), Some(value)) = (...) { ... }`.
Lesson: any platform-gated module needs its own
`cargo clippy --target <that platform> --all-targets -- -D warnings` pass —
the host-target invocation is not a superset and will not catch it.
