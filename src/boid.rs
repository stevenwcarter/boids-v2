//! Boid components, the world-state resources they depend on, spawning, and
//! per-frame position integration.

use core::f32::consts::TAU;

use bevy::prelude::*;
use bevy::time::TimeSystems;
use rand::RngExt;
use rand_chacha::ChaCha8Rng;

use crate::config::SimConfig;
use crate::flocking::{PointerMode, clamp_speed};
use crate::spatial::SpatialGrid;

/// A flocking agent.
#[derive(Component, Debug)]
#[require(Velocity, PaletteIndex, Transform, Visibility)]
pub struct Boid;

/// Linear velocity in world units per second.
#[derive(Component, Debug, Default, Clone, Copy, Deref, DerefMut)]
pub struct Velocity(pub Vec2);

/// Which palette bucket this boid's material currently reflects.
///
/// Cached so the material handle is only written when the bucket actually
/// changes. Writing `MeshMaterial2d` unconditionally would mark every boid
/// changed every frame and defeat change detection in render extraction.
#[derive(Component, Debug, Default, Clone, Copy)]
pub struct PaletteIndex(pub usize);

/// The neighbour-search acceleration structure, rebuilt every fixed tick.
///
/// No `Default`: a grid cannot exist without bounds and a perception radius,
/// so this is always `insert_resource`d at startup.
#[derive(Resource)]
pub struct Grid(pub SpatialGrid);

/// Simulation extent, synced from the primary window each frame.
///
/// A resource rather than a constant so window resizing works. This already
/// covers the web build too, with no wasm-specific code: `fit_canvas_to_parent`
/// (`src/lib.rs`) keeps the window's reported size equal to the canvas, and
/// `input::sync_world_bounds` syncs this resource from that size every frame
/// regardless of target.
#[derive(Resource, Debug, Default, Clone, Copy)]
pub struct WorldBounds(pub Vec2);

/// Whether the simulation is paused.
///
/// Neither steering nor position integration reads this directly. Instead
/// [`sync_pause_state`] mirrors it onto `Time<Virtual>`'s own pause flag every
/// frame, before `TimeSystems` computes that frame's delta: a paused
/// `Time<Virtual>` reports a zero delta both for the generic `Time` resource
/// (which [`integrate_positions`] reads) and for itself (which
/// `run_fixed_main_schedule` accumulates into `Time<Fixed>`'s overstep, so a
/// paused simulation never runs a `FixedUpdate` tick at all). One resource,
/// one enforcement point, covering both schedules -- see
/// `docs/bevy-learnings.md` for why a `run_if` gate directly on
/// `integrate_positions` does not work.
///
/// `flocking.rs`'s `SimSet` chain also carries its own `run_if` reading this
/// resource directly; that is what keeps its unit tests (built without
/// `boid::plugin`, and so without the `Time<Virtual>` wiring here) meaningful.
#[derive(Resource, Debug, Default)]
pub struct SimPaused(pub bool);

/// Set for exactly one tick when the user single-steps a paused simulation.
///
/// [`apply_step_request`] forces that one tick's worth of `Time<Virtual>`
/// delta so the fixed schedule runs exactly once and position integration
/// advances by exactly one tick's worth of motion;
/// `flocking::clear_step_request` consumes the flag inside that same tick.
#[derive(Resource, Debug, Default)]
pub struct StepOnce(pub bool);

/// Whether the debug overlay (grid cells, perception radii, ...) is drawn.
#[derive(Resource, Debug, Default)]
pub struct DebugOverlay(pub bool);

/// The one source of randomness. Explicitly seeded, never `thread_rng`.
#[derive(Resource)]
pub struct SimRng(pub ChaCha8Rng);

/// Current mouse pointer state in world space.
#[derive(Resource, Debug, Default)]
pub struct Pointer {
    pub world_pos: Option<Vec2>,
    pub mode: Option<PointerMode>,
}

/// Place every boid at a random position with a random heading.
///
/// Draws from `SimRng` in a fixed order per boid (position, then heading, then
/// speed) so that a given seed always spawns the same flock.
pub fn spawn_boids(
    mut commands: Commands,
    config: Res<SimConfig>,
    bounds: Res<WorldBounds>,
    mut rng: ResMut<SimRng>,
) {
    let half = bounds.0 / 2.0;
    for _ in 0..config.boids {
        let position = Vec2::new(
            rng.0.random_range(-half.x..half.x),
            rng.0.random_range(-half.y..half.y),
        );
        let heading = rng.0.random_range(0.0_f32..TAU);
        let speed = rng.0.random_range(config.min_speed..=config.max_speed);
        let velocity = Vec2::from_angle(heading) * speed;

        commands.spawn((
            Boid,
            Velocity(clamp_speed(velocity, config.min_speed, config.max_speed)),
            Transform::from_translation(position.extend(0.0)),
        ));
    }
}

/// Advance positions by the current velocity, every frame.
///
/// Runs in `Update`, not `FixedUpdate`, so motion is smooth at any refresh
/// rate while the velocities driving it are only recomputed at the fixed rate.
/// The clamp is a safety net: edge steering should keep boids inside long
/// before this fires.
pub fn integrate_positions(
    time: Res<Time>,
    bounds: Res<WorldBounds>,
    mut boids: Query<(&Velocity, &mut Transform), With<Boid>>,
) {
    let delta = time.delta_secs();
    let half = bounds.0 / 2.0;
    for (velocity, mut transform) in &mut boids {
        transform.translation += (velocity.0 * delta).extend(0.0);
        transform.translation.x = transform.translation.x.clamp(-half.x, half.x);
        transform.translation.y = transform.translation.y.clamp(-half.y, half.y);
    }
}

/// Mirror [`SimPaused`] onto `Time<Virtual>`'s own pause flag.
///
/// Runs in `First`, ordered before `TimeSystems`, so a pause requested at any
/// point up to the end of the previous frame is already in effect by the time
/// `time_system` computes this frame's delta -- no one-frame lag between
/// toggling [`SimPaused`] and motion actually stopping.
pub fn sync_pause_state(paused: Res<SimPaused>, mut time: ResMut<Time<Virtual>>) {
    if paused.0 {
        time.pause();
    } else {
        time.unpause();
    }
}

/// While single-stepping, force this frame's `Time<Virtual>` delta to exactly
/// one fixed timestep.
///
/// Runs in `RunFixedMainLoopSystems::BeforeFixedMainLoop`, which is after
/// `First` (so this overrides, rather than is overwritten by,
/// [`sync_pause_state`]'s zero-delta pause) and before `run_fixed_main_schedule`
/// reads `Time::<Virtual>>::delta()` to decide how many fixed ticks to run
/// this frame. Forcing that delta to exactly one timestep makes it accumulate
/// exactly one tick of overstep -- `FixedUpdate` runs exactly once -- and,
/// since `run_fixed_main_schedule` resyncs the generic `Time` resource from
/// `Time<Virtual>` again once it is done, `Update`'s [`integrate_positions`]
/// sees that same one-timestep delta and moves every boid by exactly one
/// tick's worth of motion.
///
/// Only fires while actually paused: [`StepOnce`] carries no such guard of
/// its own (`handle_keyboard` sets it on any Period press), and forcing the
/// delta while running normally would freeze one frame's motion at exactly
/// one timestep instead of the real elapsed time.
pub fn apply_step_request(
    paused: Res<SimPaused>,
    step: Res<StepOnce>,
    fixed: Res<Time<Fixed>>,
    mut time: ResMut<Time<Virtual>>,
) {
    if paused.0 && step.0 {
        time.advance_by(fixed.timestep());
    }
}

/// Registers this module's startup spawn, the resources the rest of the
/// simulation reads and writes, and the `Time<Virtual>` wiring that enforces
/// [`SimPaused`]/[`StepOnce`] (see their doc comments). `Grid` and
/// `WorldBounds` are seeded by the caller before this runs: `Grid` has no
/// meaningful `Default`, while `WorldBounds` derives one but `Vec2::ZERO` is a
/// useless world extent.
pub(crate) fn plugin(app: &mut App) {
    app.init_resource::<SimPaused>()
        .init_resource::<StepOnce>()
        .init_resource::<DebugOverlay>()
        .init_resource::<Pointer>()
        .add_systems(Startup, spawn_boids)
        .add_systems(First, sync_pause_state.before(TimeSystems))
        .add_systems(
            RunFixedMainLoop,
            apply_step_request.in_set(RunFixedMainLoopSystems::BeforeFixedMainLoop),
        );
}

#[cfg(test)]
mod tests {
    use core::time::Duration;

    use bevy::time::TimeUpdateStrategy;
    use rand::SeedableRng;

    use super::*;

    fn test_app(config: SimConfig) -> App {
        let bounds = Vec2::new(config.width, config.height);
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .insert_resource(SimRng(ChaCha8Rng::seed_from_u64(config.seed)))
            .insert_resource(WorldBounds(bounds))
            .insert_resource(Grid(SpatialGrid::new(bounds, config.perception_radius)))
            .insert_resource(config)
            .add_systems(Startup, spawn_boids);
        app.update();
        app
    }

    #[test]
    fn spawns_exactly_the_requested_number_of_boids() {
        let mut app = test_app(SimConfig {
            boids: 37,
            ..Default::default()
        });
        let count = app.world_mut().query::<&Boid>().iter(app.world()).count();
        assert_eq!(count, 37);
    }

    #[test]
    fn every_boid_starts_inside_the_world_bounds() {
        let mut app = test_app(SimConfig {
            boids: 200,
            ..Default::default()
        });
        let bounds = app.world().resource::<WorldBounds>().0;
        let half = bounds / 2.0;
        let mut query = app.world_mut().query::<(&Transform, &Boid)>();
        for (transform, _) in query.iter(app.world()) {
            let p = transform.translation.truncate();
            assert!(
                p.x.abs() <= half.x && p.y.abs() <= half.y,
                "{p:?} outside {bounds:?}"
            );
        }
    }

    #[test]
    fn every_boid_starts_within_the_speed_range() {
        let config = SimConfig {
            boids: 200,
            ..Default::default()
        };
        let (min, max) = (config.min_speed, config.max_speed);
        let mut app = test_app(config);
        let mut query = app.world_mut().query::<&Velocity>();
        for velocity in query.iter(app.world()) {
            let speed = velocity.0.length();
            assert!(
                speed >= min - 1e-3 && speed <= max + 1e-3,
                "speed {speed} outside [{min}, {max}]"
            );
        }
    }

    #[test]
    fn the_same_seed_spawns_the_same_boids() {
        let config = SimConfig {
            boids: 50,
            seed: 99,
            ..Default::default()
        };
        let positions = |app: &mut App| -> Vec<[f32; 2]> {
            let mut query = app.world_mut().query::<(&Transform, &Boid)>();
            let mut out: Vec<[f32; 2]> = query
                .iter(app.world())
                .map(|(t, _)| [t.translation.x, t.translation.y])
                .collect();
            out.sort_by(|a, b| a.partial_cmp(b).unwrap());
            out
        };
        let mut a = test_app(config.clone());
        let mut b = test_app(config);
        assert_eq!(positions(&mut a), positions(&mut b));
    }

    #[test]
    fn the_same_seed_spawns_boids_in_the_same_iteration_order() {
        // Spawn order is deterministic today: the loop draws exactly four
        // RNG values per boid in a fixed order into a single archetype. This
        // test pins that stronger, unsorted property (rather than the
        // sorted-set property above) because Task 9's
        // `the_same_seed_produces_an_identical_simulation` compares
        // `query.iter(..)` output unsorted. If a future refactor (batched
        // spawning, chunking, parallel iteration) ever breaks iteration-order
        // stability, this test should fail here instead of surfacing as a
        // confusing flake in Task 9.
        let config = SimConfig {
            boids: 50,
            seed: 99,
            ..Default::default()
        };
        let positions = |app: &mut App| -> Vec<[f32; 2]> {
            let mut query = app.world_mut().query::<(&Transform, &Boid)>();
            query
                .iter(app.world())
                .map(|(t, _)| [t.translation.x, t.translation.y])
                .collect()
        };
        let mut a = test_app(config.clone());
        let mut b = test_app(config);
        assert_eq!(positions(&mut a), positions(&mut b));
    }

    #[test]
    fn different_seeds_spawn_different_boids() {
        let mut a = test_app(SimConfig {
            boids: 50,
            seed: 1,
            ..Default::default()
        });
        let mut b = test_app(SimConfig {
            boids: 50,
            seed: 2,
            ..Default::default()
        });
        let first = |app: &mut App| -> Vec<[f32; 2]> {
            let mut query = app.world_mut().query::<(&Transform, &Boid)>();
            query
                .iter(app.world())
                .map(|(t, _)| [t.translation.x, t.translation.y])
                .collect()
        };
        assert_ne!(first(&mut a), first(&mut b));
    }

    #[test]
    fn integration_moves_a_boid_along_its_velocity() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .insert_resource(WorldBounds(Vec2::new(1000.0, 1000.0)))
            // Drive frames with a known delta rather than trusting the wall
            // clock. `Time::<Virtual>::advance_by` cannot do this: every
            // `app.update()` runs `TimePlugin`'s `time_system` in `First`,
            // which recomputes `Time<Virtual>` from `Time<Real>`'s wall-clock
            // delta and overwrites whatever was set beforehand.
            // `TimeUpdateStrategy::ManualDuration` is the mechanism `bevy_time`
            // itself uses in its own tests for exactly this (see
            // `fixed_main_schedule_should_run_with_time_plugin_enabled` in
            // `bevy_time-0.19.1/src/lib.rs`).
            .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_secs_f32(
                0.5,
            )))
            .add_systems(Update, integrate_positions);
        let id = app
            .world_mut()
            .spawn((Boid, Velocity(Vec2::new(100.0, 0.0)), Transform::default()))
            .id();

        // `Time<Real>` has no delta until it has a previous instant to
        // measure from, so the very first `update()` always reports zero
        // delta regardless of `TimeUpdateStrategy` (see `Time::<Real>::
        // update_with_instant`); the configured duration only takes effect
        // from the second frame onward.
        app.update();
        app.update();

        let moved = app.world().get::<Transform>(id).unwrap().translation.x;
        assert!(moved > 0.0, "boid did not move: x = {moved}");
    }

    #[test]
    fn integration_clamps_a_boid_to_the_world_bounds() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .insert_resource(WorldBounds(Vec2::new(100.0, 100.0)))
            .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_secs_f32(
                1.0,
            )))
            .add_systems(Update, integrate_positions);
        let id = app
            .world_mut()
            .spawn((
                Boid,
                Velocity(Vec2::new(100_000.0, 0.0)),
                Transform::default(),
            ))
            .id();

        // See the comment in `integration_moves_a_boid_along_its_velocity`:
        // the first `update()` establishes `Time<Real>`'s baseline instant
        // and always reports zero delta, so a second frame is needed for the
        // configured duration to actually apply.
        app.update();
        app.update();

        let x = app.world().get::<Transform>(id).unwrap().translation.x;
        assert!(
            (x - 50.0).abs() < 1e-3,
            "boid not pinned at the clamp boundary: x = {x}"
        );
    }
}
