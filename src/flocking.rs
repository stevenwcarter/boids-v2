//! The flocking rules, as pure functions over plain data.
//!
//! Keeping these free of ECS types means each rule can be asserted in
//! isolation, which is where the actual behaviour of the simulation lives.

use bevy::math::Vec2;

use crate::spatial::{Agent, SpatialGrid};

/// Which way the mouse pointer pushes boids.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PointerMode {
    Attract,
    Repel,
}

/// Push away from neighbours that are too close.
///
/// Weighted by inverse-square distance so a very near neighbour dominates the
/// *direction* of the accumulated push — unweighted separation lets a dense
/// flock collapse into a single point, because a hundred distant neighbours
/// out-vote the one that is about to be collided with.
///
/// Returns a desired **velocity change** (Reynolds steering form), not a raw
/// positional push: the accumulated push direction is normalized and scaled
/// to `max_speed`, then `vel` is subtracted off. That keeps this rule's
/// output in the same units (and the same rough magnitude, bounded by
/// `2 * max_speed`) as [`alignment`] and [`cohesion`], so `separation_weight`,
/// `alignment_weight` and `cohesion_weight` are directly comparable ratios
/// instead of trying to balance a `1/length` quantity against two
/// `length`/`length/time` ones.
pub fn separation(
    pos: Vec2,
    neighbours: &[Agent],
    separation_radius: f32,
    vel: Vec2,
    max_speed: f32,
) -> Vec2 {
    let mut accumulated = Vec2::ZERO;
    for other in neighbours {
        let offset = pos - other.pos;
        let distance = offset.length();
        if distance > 0.0 && distance < separation_radius {
            accumulated += offset / (distance * distance);
        }
    }
    // No neighbour inside the radius (or their pushes exactly cancelled):
    // there is nothing to steer away from. Also guards the normalize below.
    if accumulated == Vec2::ZERO {
        return Vec2::ZERO;
    }
    let desired = accumulated.normalize() * max_speed;
    desired - vel
}

/// Steer toward the average heading of the neighbours.
///
/// Reynolds form: the desired velocity is the average neighbour heading at
/// `max_speed`, and the returned steering is `desired - vel`.
pub fn alignment(vel: Vec2, neighbours: &[Agent], max_speed: f32) -> Vec2 {
    if neighbours.is_empty() {
        return Vec2::ZERO;
    }
    let average: Vec2 = neighbours.iter().map(|a| a.vel).sum::<Vec2>() / neighbours.len() as f32;
    let desired = average.normalize_or_zero() * max_speed;
    desired - vel
}

/// Steer toward the centroid of the neighbours.
///
/// Reynolds form: the desired velocity points from `pos` toward the centroid
/// at `max_speed`, and the returned steering is `desired - vel`.
pub fn cohesion(pos: Vec2, neighbours: &[Agent], vel: Vec2, max_speed: f32) -> Vec2 {
    if neighbours.is_empty() {
        return Vec2::ZERO;
    }
    let centroid: Vec2 = neighbours.iter().map(|a| a.pos).sum::<Vec2>() / neighbours.len() as f32;
    let to_centroid = centroid - pos;
    // Already at the centroid: no direction to normalize, and no cohesion
    // pull needed either.
    if to_centroid == Vec2::ZERO {
        return Vec2::ZERO;
    }
    let desired = to_centroid.normalize() * max_speed;
    desired - vel
}

/// Turn back toward the middle when inside the margin band along any wall.
///
/// Ramps linearly from zero at the inner edge of the band to `strength` at the
/// wall, and keeps growing past the wall so a boid that has somehow escaped is
/// always brought home. Applied per axis, so a boid in a corner gets both.
pub fn edge_steer(pos: Vec2, bounds: Vec2, margin: f32, strength: f32) -> Vec2 {
    if margin <= 0.0 {
        return Vec2::ZERO;
    }
    let half = bounds / 2.0;
    let mut force = Vec2::ZERO;

    let left = -half.x + margin;
    let right = half.x - margin;
    if pos.x < left {
        force.x = (left - pos.x) / margin * strength;
    } else if pos.x > right {
        force.x = -(pos.x - right) / margin * strength;
    }

    let bottom = -half.y + margin;
    let top = half.y - margin;
    if pos.y < bottom {
        force.y = (bottom - pos.y) / margin * strength;
    } else if pos.y > top {
        force.y = -(pos.y - top) / margin * strength;
    }

    force
}

/// Attract toward, or repel from, the mouse pointer.
///
/// Falls off linearly to zero at `radius`.
pub fn pointer_force(
    pos: Vec2,
    pointer: Vec2,
    radius: f32,
    strength: f32,
    mode: PointerMode,
) -> Vec2 {
    if radius <= 0.0 {
        return Vec2::ZERO;
    }
    let offset = pointer - pos;
    let distance = offset.length();
    if distance <= 0.0 || distance >= radius {
        return Vec2::ZERO;
    }
    let falloff = 1.0 - distance / radius;
    let direction = offset / distance;
    let signed = match mode {
        PointerMode::Attract => direction,
        PointerMode::Repel => -direction,
    };
    signed * strength * falloff
}

/// Hold speed inside `[min, max]` without changing direction.
///
/// A boid whose velocity has collapsed to exactly zero is restarted along `+X`
/// rather than producing `NaN` from normalising a zero vector. The direction is
/// arbitrary but deterministic, which matters for the reproducibility of a
/// seeded run.
pub fn clamp_speed(vel: Vec2, min: f32, max: f32) -> Vec2 {
    let speed = vel.length();
    if speed <= 0.0 || !speed.is_finite() {
        return Vec2::new(min, 0.0);
    }
    if speed < min {
        return vel / speed * min;
    }
    if speed > max {
        return vel / speed * max;
    }
    vel
}

use bevy::prelude::*;

use crate::boid::{Boid, Grid, Pointer, SimPaused, StepOnce, Velocity, WorldBounds};
use crate::config::SimConfig;

/// Ordering for the fixed-rate simulation stages.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub enum SimSet {
    BuildGrid,
    Steer,
    EndTick,
}

/// True when the simulation should advance this tick: running freely, or
/// single-stepping a paused simulation.
///
/// Deliberately read-only. Bevy evaluates a run condition attached to a tuple
/// of chained sets once per set, not once per tick, so a condition that
/// *consumed* `StepOnce` here would clear the flag while gating `BuildGrid`
/// and then see it already gone when gating `Steer` -- the grid would rebuild
/// but nothing would steer. Because nothing mutates `StepOnce` until
/// [`clear_step_request`] runs in [`SimSet::EndTick`], evaluating this
/// condition more than once in a tick is harmless: every evaluation sees the
/// same inputs and returns the same answer.
pub fn simulation_should_run(paused: Res<SimPaused>, step: Res<StepOnce>) -> bool {
    !paused.0 || step.0
}

/// Consume the single-step request at the end of a tick that used it.
///
/// Runs last, in [`SimSet::EndTick`], so it can never affect whether
/// `BuildGrid` or `Steer` ran this tick -- it only clears the flag before
/// [`simulation_should_run`] is asked again on the next tick.
pub fn clear_step_request(mut step: ResMut<StepOnce>) {
    step.0 = false;
}

/// Refill the spatial grid from the current boid transforms and velocities.
pub fn build_grid(
    mut grid: ResMut<Grid>,
    bounds: Res<WorldBounds>,
    config: Res<SimConfig>,
    boids: Query<(Entity, &Transform, &Velocity), With<Boid>>,
) {
    // Rebuild from scratch if the window changed size, otherwise just clear.
    if grid.0.bounds() != bounds.0 || grid.0.cell_size() != config.perception_radius.max(1.0) {
        grid.0 = SpatialGrid::new(bounds.0, config.perception_radius);
    } else {
        grid.0.clear();
    }

    for (entity, transform, velocity) in &boids {
        grid.0.insert(Agent {
            entity,
            pos: transform.translation.truncate(),
            vel: velocity.0,
        });
    }
}

/// Apply the flocking rules and update every boid's velocity.
///
/// Reads neighbour state exclusively from the immutable [`Grid`] rather than
/// from the query, which is what makes `par_iter_mut` sound here: each task
/// mutates only its own `Velocity`.
pub fn steer_boids(
    time: Res<Time<Fixed>>,
    grid: Res<Grid>,
    bounds: Res<WorldBounds>,
    config: Res<SimConfig>,
    pointer: Res<Pointer>,
    mut boids: Query<(Entity, &Transform, &mut Velocity), With<Boid>>,
) {
    let dt = time.timestep().as_secs_f32();
    let grid = &grid.0;
    let config = &*config;
    let bounds = bounds.0;
    let pointer_state = (pointer.world_pos, pointer.mode);
    let perception_sq = config.perception_radius * config.perception_radius;

    boids
        .par_iter_mut()
        .for_each(|(entity, transform, mut velocity)| {
            let pos = transform.translation.truncate();

            let mut neighbours: Vec<Agent> = Vec::new();
            grid.for_each_candidate(pos, |candidate| {
                if candidate.entity != entity
                    && pos.distance_squared(candidate.pos) <= perception_sq
                {
                    neighbours.push(*candidate);
                }
            });

            let mut acceleration = separation(
                pos,
                &neighbours,
                config.separation_radius,
                velocity.0,
                config.max_speed,
            ) * config.separation_weight
                + alignment(velocity.0, &neighbours, config.max_speed) * config.alignment_weight
                + cohesion(pos, &neighbours, velocity.0, config.max_speed) * config.cohesion_weight
                + edge_steer(pos, bounds, config.edge_margin, config.edge_turn_strength);

            if let (Some(cursor), Some(mode)) = pointer_state {
                acceleration += pointer_force(
                    pos,
                    cursor,
                    config.pointer_radius,
                    config.pointer_strength,
                    mode,
                );
            }

            let acceleration = acceleration.clamp_length_max(config.max_force);
            let updated = velocity.0 + acceleration * dt;
            velocity.0 = clamp_speed(updated, config.min_speed, config.max_speed);
        });
}

/// Registers the fixed-rate grid-build and steering systems, gated so the
/// whole chain is a no-op while paused (except for a single-stepped tick).
pub(crate) fn plugin(app: &mut App) {
    app.configure_sets(
        FixedUpdate,
        (SimSet::BuildGrid, SimSet::Steer, SimSet::EndTick)
            .chain()
            .run_if(simulation_should_run),
    )
    .add_systems(
        FixedUpdate,
        (
            build_grid.in_set(SimSet::BuildGrid),
            steer_boids.in_set(SimSet::Steer),
            clear_step_request.in_set(SimSet::EndTick),
        ),
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::ecs::entity::Entity;
    use bevy::math::Vec2;

    fn n(index: u32, pos: Vec2, vel: Vec2) -> Agent {
        Agent {
            entity: Entity::from_raw_u32(index).unwrap(),
            pos,
            vel,
        }
    }

    #[test]
    fn separation_pushes_away_from_a_close_neighbor() {
        let me = Vec2::ZERO;
        let force = separation(
            me,
            &[n(1, Vec2::new(5.0, 0.0), Vec2::ZERO)],
            20.0,
            Vec2::ZERO,
            200.0,
        );
        assert!(force.x < 0.0, "should push away along -X, got {force:?}");
    }

    /// A single neighbour only sets the *direction* of the accumulated push,
    /// which normalizes away distance entirely — so "nearer is stronger" can
    /// no longer be observed with one neighbour the way the pre-Reynolds
    /// magnitude could. It is still observable when two neighbours pull in
    /// *opposite* directions: unweighted (or inverse-distance) summation
    /// would let a far neighbour cancel a near one, while inverse-square
    /// weighting lets the near neighbour dominate the resulting direction.
    #[test]
    fn separation_direction_is_dominated_by_the_nearer_neighbor() {
        // Near neighbour at distance 2 to +X, far neighbour at distance 18 to
        // -X, both inside the radius. Inverse-*distance* weighting would sum
        // to exactly zero here (unit push of -1 and +1 along X cancel);
        // inverse-*square* weighting does not (-0.5 and +0.0556), so the
        // near neighbour wins the direction.
        let neighbours = [
            n(1, Vec2::new(2.0, 0.0), Vec2::ZERO),
            n(2, Vec2::new(-18.0, 0.0), Vec2::ZERO),
        ];
        let force = separation(Vec2::ZERO, &neighbours, 20.0, Vec2::ZERO, 200.0);
        assert!(
            force.x < 0.0,
            "the near neighbour (at +2) should dominate the direction, \
             pushing away along -X; got {force:?}"
        );
    }

    /// Pins the Reynolds form directly: the accumulated inverse-square push
    /// is normalized and scaled to `max_speed`, not left at its raw
    /// magnitude, and `vel` is subtracted off exactly like `alignment` and
    /// `cohesion`. A single neighbour at distance 4 along +X gives an
    /// accumulated vector along -X, so the desired velocity is
    /// `(-max_speed, 0)` regardless of the exact distance, as long as the
    /// neighbour is inside the separation radius.
    #[test]
    fn separation_desired_velocity_is_normalized_to_max_speed_then_minus_vel() {
        let force = separation(
            Vec2::ZERO,
            &[n(1, Vec2::new(4.0, 0.0), Vec2::ZERO)],
            20.0,
            Vec2::new(30.0, -10.0),
            200.0,
        );
        let expected = Vec2::new(-200.0 - 30.0, 0.0 - (-10.0));
        assert!(
            (force - expected).length() < 1e-4,
            "expected {expected:?}, got {force:?}"
        );
    }

    #[test]
    fn separation_ignores_neighbors_beyond_the_separation_radius() {
        let force = separation(
            Vec2::ZERO,
            &[n(1, Vec2::new(50.0, 0.0), Vec2::ZERO)],
            20.0,
            Vec2::new(5.0, 5.0),
            200.0,
        );
        assert_eq!(force, Vec2::ZERO);
    }

    #[test]
    fn separation_of_no_neighbors_is_zero_and_finite() {
        let force = separation(Vec2::ZERO, &[], 20.0, Vec2::new(5.0, 5.0), 200.0);
        assert_eq!(force, Vec2::ZERO);
        assert!(force.is_finite());
    }

    #[test]
    fn separation_handles_a_coincident_neighbor_without_nan() {
        let force = separation(
            Vec2::ZERO,
            &[n(1, Vec2::ZERO, Vec2::ZERO)],
            20.0,
            Vec2::new(5.0, 5.0),
            200.0,
        );
        assert!(force.is_finite(), "coincident neighbour produced {force:?}");
    }

    #[test]
    fn alignment_steers_toward_the_average_neighbor_heading() {
        let neighbours = [
            n(1, Vec2::new(10.0, 0.0), Vec2::new(100.0, 0.0)),
            n(2, Vec2::new(0.0, 10.0), Vec2::new(100.0, 0.0)),
        ];
        let force = alignment(Vec2::new(0.0, 100.0), &neighbours, 200.0);
        assert!(force.x > 0.0, "should steer toward +X, got {force:?}");
    }

    #[test]
    fn alignment_of_no_neighbors_is_zero() {
        assert_eq!(alignment(Vec2::new(1.0, 0.0), &[], 200.0), Vec2::ZERO);
    }

    /// With `vel = (0, 100)` and a neighbour average of `(150, 0)`, both the
    /// correct `desired - vel` and a buggy bare `desired` give `x > 0`, so a
    /// sign-only check can't distinguish them. Assert the exact vector. The
    /// neighbour's speed (150) is chosen equal to `max_speed` so
    /// normalizing and rescaling reproduces it exactly, isolating the
    /// `- vel` term the test is pinning.
    #[test]
    fn alignment_subtracts_current_velocity_from_the_desired_velocity() {
        let neighbours = [n(1, Vec2::ZERO, Vec2::new(150.0, 0.0))];
        let force = alignment(Vec2::new(0.0, 100.0), &neighbours, 150.0);
        assert!((force.x - 150.0).abs() < 1e-5, "got {force:?}");
        assert!((force.y - (-100.0)).abs() < 1e-5, "got {force:?}");
    }

    #[test]
    fn cohesion_steers_toward_the_neighbor_centroid() {
        let neighbours = [
            n(1, Vec2::new(20.0, 0.0), Vec2::ZERO),
            n(2, Vec2::new(30.0, 0.0), Vec2::ZERO),
        ];
        let force = cohesion(Vec2::ZERO, &neighbours, Vec2::ZERO, 200.0);
        assert!(force.x > 0.0, "should steer toward +X, got {force:?}");
    }

    #[test]
    fn cohesion_of_no_neighbors_is_zero() {
        assert_eq!(
            cohesion(Vec2::ZERO, &[], Vec2::new(5.0, -5.0), 200.0),
            Vec2::ZERO
        );
    }

    /// A non-zero `vel` proves this is an explicit early return (no cohesion
    /// pull is needed when already at the centroid), not merely a `desired -
    /// vel` that happens to cancel: a bare `Vec2::ZERO - vel` would equal
    /// `-vel`, not zero, once `vel` is non-zero.
    #[test]
    fn cohesion_at_the_centroid_is_zero() {
        let neighbours = [
            n(1, Vec2::new(-10.0, 0.0), Vec2::ZERO),
            n(2, Vec2::new(10.0, 0.0), Vec2::ZERO),
        ];
        let force = cohesion(Vec2::ZERO, &neighbours, Vec2::new(50.0, -30.0), 200.0);
        assert_eq!(
            force,
            Vec2::ZERO,
            "no direction to normalize and no pull needed, regardless of vel"
        );
    }

    /// Both existing cohesion tests use `pos = Vec2::ZERO`, where
    /// `centroid - 0 == centroid` hides a dropped `- pos`. Use a non-zero pos
    /// and assert the exact expected vector, including the `- vel` term.
    #[test]
    fn cohesion_subtracts_position_from_the_centroid() {
        let neighbours = [
            n(1, Vec2::new(15.0, 5.0), Vec2::ZERO),
            n(2, Vec2::new(25.0, 5.0), Vec2::ZERO),
        ];
        let force = cohesion(
            Vec2::new(5.0, 5.0),
            &neighbours,
            Vec2::new(0.0, 100.0),
            150.0,
        );
        assert!((force.x - 150.0).abs() < 1e-5, "got {force:?}");
        assert!((force.y - (-100.0)).abs() < 1e-5, "got {force:?}");
    }

    const BOUNDS: Vec2 = Vec2::new(1000.0, 800.0);

    #[test]
    fn edge_steer_is_zero_in_the_interior() {
        assert_eq!(edge_steer(Vec2::ZERO, BOUNDS, 120.0, 400.0), Vec2::ZERO);
    }

    #[test]
    fn edge_steer_with_a_non_positive_margin_is_disabled() {
        assert_eq!(
            edge_steer(Vec2::new(495.0, 0.0), BOUNDS, 0.0, 400.0),
            Vec2::ZERO
        );
    }

    #[test]
    fn edge_steer_pushes_inward_near_each_wall() {
        let s = 400.0;
        let m = 120.0;
        assert!(
            edge_steer(Vec2::new(460.0, 0.0), BOUNDS, m, s).x < 0.0,
            "right wall pushes -X"
        );
        assert!(
            edge_steer(Vec2::new(-460.0, 0.0), BOUNDS, m, s).x > 0.0,
            "left wall pushes +X"
        );
        assert!(
            edge_steer(Vec2::new(0.0, 360.0), BOUNDS, m, s).y < 0.0,
            "top wall pushes -Y"
        );
        assert!(
            edge_steer(Vec2::new(0.0, -360.0), BOUNDS, m, s).y > 0.0,
            "bottom wall pushes +Y"
        );
    }

    #[test]
    fn edge_steer_grows_toward_the_wall() {
        let inner = edge_steer(Vec2::new(390.0, 0.0), BOUNDS, 120.0, 400.0);
        let outer = edge_steer(Vec2::new(495.0, 0.0), BOUNDS, 120.0, 400.0);
        assert!(
            outer.length() > inner.length(),
            "inner={inner:?} outer={outer:?}"
        );
    }

    #[test]
    fn edge_steer_reaches_full_strength_at_the_wall() {
        let at_wall = edge_steer(Vec2::new(500.0, 0.0), BOUNDS, 120.0, 400.0);
        assert!(
            (at_wall.x + 400.0).abs() < 1e-3,
            "expected -400 at the wall, got {at_wall:?}"
        );
    }

    #[test]
    fn edge_steer_keeps_pushing_beyond_the_wall() {
        let outside = edge_steer(Vec2::new(700.0, 0.0), BOUNDS, 120.0, 400.0);
        assert!(
            outside.x < 0.0,
            "an escaped boid must still be pushed back, got {outside:?}"
        );
    }

    #[test]
    fn pointer_attracts_toward_the_cursor() {
        let force = pointer_force(
            Vec2::ZERO,
            Vec2::new(50.0, 0.0),
            200.0,
            600.0,
            PointerMode::Attract,
        );
        assert!(force.x > 0.0, "got {force:?}");
    }

    #[test]
    fn pointer_repels_away_from_the_cursor() {
        let force = pointer_force(
            Vec2::ZERO,
            Vec2::new(50.0, 0.0),
            200.0,
            600.0,
            PointerMode::Repel,
        );
        assert!(force.x < 0.0, "got {force:?}");
    }

    #[test]
    fn pointer_has_no_effect_beyond_its_radius() {
        let force = pointer_force(
            Vec2::ZERO,
            Vec2::new(500.0, 0.0),
            200.0,
            600.0,
            PointerMode::Attract,
        );
        assert_eq!(force, Vec2::ZERO);
    }

    #[test]
    fn pointer_on_top_of_the_boid_does_not_produce_nan() {
        let force = pointer_force(Vec2::ZERO, Vec2::ZERO, 200.0, 600.0, PointerMode::Repel);
        assert!(force.is_finite(), "got {force:?}");
    }

    #[test]
    fn pointer_force_with_a_non_positive_radius_is_disabled() {
        let force = pointer_force(
            Vec2::ZERO,
            Vec2::new(10.0, 0.0),
            0.0,
            600.0,
            PointerMode::Attract,
        );
        assert_eq!(force, Vec2::ZERO);
    }

    #[test]
    fn clamp_speed_raises_a_slow_boid_to_the_minimum() {
        let v = clamp_speed(Vec2::new(10.0, 0.0), 80.0, 220.0);
        assert!((v.length() - 80.0).abs() < 1e-3, "got {v:?}");
        assert!(v.x > 0.0, "direction must be preserved, got {v:?}");
    }

    #[test]
    fn clamp_speed_caps_a_fast_boid_at_the_maximum() {
        let v = clamp_speed(Vec2::new(1000.0, 0.0), 80.0, 220.0);
        assert!((v.length() - 220.0).abs() < 1e-3, "got {v:?}");
    }

    #[test]
    fn clamp_speed_leaves_an_in_range_boid_alone() {
        let v = Vec2::new(0.0, 150.0);
        assert_eq!(clamp_speed(v, 80.0, 220.0), v);
    }

    #[test]
    fn clamp_speed_of_a_zero_vector_is_finite_and_moving() {
        let v = clamp_speed(Vec2::ZERO, 80.0, 220.0);
        assert!(v.is_finite(), "got {v:?}");
        assert!(
            (v.length() - 80.0).abs() < 1e-3,
            "a stalled boid must be restarted, got {v:?}"
        );
    }

    /// Only the exact-zero path was covered before; NaN propagating into a
    /// live simulation is precisely the failure the `!speed.is_finite()`
    /// guard exists to prevent.
    #[test]
    fn clamp_speed_of_a_nan_velocity_is_finite_and_at_minimum() {
        let v = clamp_speed(Vec2::new(f32::NAN, 0.0), 80.0, 220.0);
        assert!(v.is_finite(), "NaN velocity must not propagate, got {v:?}");
        assert!((v.length() - 80.0).abs() < 1e-3, "got {v:?}");
    }

    #[test]
    fn clamp_speed_of_an_infinite_velocity_is_finite_and_at_minimum() {
        let v = clamp_speed(Vec2::new(f32::INFINITY, 0.0), 80.0, 220.0);
        assert!(
            v.is_finite(),
            "infinite velocity must not propagate, got {v:?}"
        );
        assert!((v.length() - 80.0).abs() < 1e-3, "got {v:?}");
    }

    fn sim_app(config: SimConfig) -> App {
        let bounds = Vec2::new(config.width, config.height);
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .insert_resource(Time::<Fixed>::from_hz(config.tick_hz))
            .insert_resource(WorldBounds(bounds))
            .insert_resource(Grid(SpatialGrid::new(bounds, config.perception_radius)))
            .init_resource::<SimPaused>()
            .init_resource::<StepOnce>()
            .init_resource::<crate::boid::Pointer>()
            .insert_resource(config);
        crate::flocking::plugin(&mut app);
        app
    }

    fn tick(app: &mut App, times: usize) {
        for _ in 0..times {
            app.world_mut().run_schedule(FixedUpdate);
        }
    }

    #[test]
    fn build_grid_indexes_every_boid() {
        let mut app = sim_app(SimConfig::default());
        for i in 0..10 {
            app.world_mut().spawn((
                Boid,
                Velocity(Vec2::X * 100.0),
                Transform::from_xyz(i as f32 * 10.0, 0.0, 0.0),
            ));
        }
        tick(&mut app, 1);
        assert_eq!(app.world().resource::<Grid>().0.len(), 10);
    }

    #[test]
    fn build_grid_does_not_accumulate_across_ticks() {
        let mut app = sim_app(SimConfig::default());
        app.world_mut()
            .spawn((Boid, Velocity(Vec2::X * 100.0), Transform::default()));
        tick(&mut app, 5);
        assert_eq!(
            app.world().resource::<Grid>().0.len(),
            1,
            "the grid must be cleared each tick, not appended to"
        );
    }

    /// `build_grid` rebuilds from scratch, rather than just clearing, when
    /// `WorldBounds` (or the derived cell size) has changed since the last
    /// tick -- otherwise a window resize leaves the grid's column/row layout
    /// stale against the new bounds. Untested before this: a bug here would
    /// only surface as boids failing to find nearby neighbours after a
    /// resize, easy to miss in a visual check.
    #[test]
    fn build_grid_rebuilds_when_world_bounds_change() {
        let mut app = sim_app(SimConfig::default());
        app.world_mut()
            .spawn((Boid, Velocity(Vec2::X * 100.0), Transform::default()));
        tick(&mut app, 1);
        let original_bounds = app.world().resource::<Grid>().0.bounds();

        let new_bounds = Vec2::new(original_bounds.x * 2.0, original_bounds.y * 2.0);
        app.world_mut().resource_mut::<WorldBounds>().0 = new_bounds;
        tick(&mut app, 1);

        assert_eq!(
            app.world().resource::<Grid>().0.bounds(),
            new_bounds,
            "the grid must follow WorldBounds after it changes"
        );
    }

    #[test]
    fn steering_changes_velocity() {
        let mut app = sim_app(SimConfig::default());
        let a = app
            .world_mut()
            .spawn((
                Boid,
                Velocity(Vec2::new(100.0, 0.0)),
                Transform::from_xyz(0.0, 0.0, 0.0),
            ))
            .id();
        app.world_mut().spawn((
            Boid,
            Velocity(Vec2::new(0.0, 100.0)),
            Transform::from_xyz(10.0, 0.0, 0.0),
        ));

        let before = app.world().get::<Velocity>(a).unwrap().0;
        tick(&mut app, 1);
        let after = app.world().get::<Velocity>(a).unwrap().0;
        assert_ne!(before, after, "a boid with a neighbour should be steered");
    }

    #[test]
    fn steering_respects_the_speed_clamp() {
        let config = SimConfig {
            boids: 0,
            ..Default::default()
        };
        let (min, max) = (config.min_speed, config.max_speed);
        let mut app = sim_app(config);
        for i in 0..20 {
            app.world_mut().spawn((
                Boid,
                Velocity(Vec2::new(5000.0, 0.0)),
                Transform::from_xyz(i as f32, 0.0, 0.0),
            ));
        }
        tick(&mut app, 3);
        let mut query = app.world_mut().query_filtered::<&Velocity, With<Boid>>();
        for velocity in query.iter(app.world()) {
            let speed = velocity.0.length();
            assert!(speed <= max + 1e-2, "speed {speed} exceeded max {max}");
            assert!(speed >= min - 1e-2, "speed {speed} below min {min}");
        }
    }

    #[test]
    fn a_lone_boid_in_open_space_keeps_a_finite_velocity() {
        let mut app = sim_app(SimConfig::default());
        let id = app
            .world_mut()
            .spawn((Boid, Velocity(Vec2::new(100.0, 0.0)), Transform::default()))
            .id();
        tick(&mut app, 60);
        let v = app.world().get::<Velocity>(id).unwrap().0;
        assert!(v.is_finite(), "velocity became {v:?}");
    }

    /// `pointer_force` itself has unit tests above, but nothing previously
    /// exercised it through `steer_boids`: no test ever set `Pointer`, so the
    /// `if let (Some(cursor), Some(mode))` branch was dead in the suite
    /// despite being one of the two headline interactions.
    #[test]
    fn steering_pulls_a_boid_toward_an_attracting_cursor() {
        let mut app = sim_app(SimConfig::default());
        let id = app
            .world_mut()
            .spawn((
                Boid,
                Velocity(Vec2::ZERO),
                Transform::from_xyz(50.0, 0.0, 0.0),
            ))
            .id();
        {
            let mut pointer = app.world_mut().resource_mut::<Pointer>();
            pointer.world_pos = Some(Vec2::ZERO);
            pointer.mode = Some(PointerMode::Attract);
        }

        tick(&mut app, 1);
        let velocity = app.world().get::<Velocity>(id).unwrap().0;
        assert!(
            velocity.x < 0.0,
            "an attracting cursor at the origin should pull a boid at +X inward, got {velocity:?}"
        );
    }

    #[test]
    fn steering_pushes_a_boid_away_from_a_repelling_cursor() {
        let mut app = sim_app(SimConfig::default());
        let id = app
            .world_mut()
            .spawn((
                Boid,
                Velocity(Vec2::ZERO),
                Transform::from_xyz(50.0, 0.0, 0.0),
            ))
            .id();
        {
            let mut pointer = app.world_mut().resource_mut::<Pointer>();
            pointer.world_pos = Some(Vec2::ZERO);
            pointer.mode = Some(PointerMode::Repel);
        }

        tick(&mut app, 1);
        let velocity = app.world().get::<Velocity>(id).unwrap().0;
        assert!(
            velocity.x > 0.0,
            "a repelling cursor at the origin should push a boid at +X outward, got {velocity:?}"
        );
    }

    #[test]
    fn pausing_stops_the_simulation() {
        let mut app = sim_app(SimConfig::default());
        let id = app
            .world_mut()
            .spawn((
                Boid,
                Velocity(Vec2::new(100.0, 0.0)),
                Transform::from_xyz(0.0, 0.0, 0.0),
            ))
            .id();
        app.world_mut().spawn((
            Boid,
            Velocity(Vec2::Y * 100.0),
            Transform::from_xyz(10.0, 0.0, 0.0),
        ));
        app.world_mut().resource_mut::<SimPaused>().0 = true;

        let before = app.world().get::<Velocity>(id).unwrap().0;
        tick(&mut app, 10);
        assert_eq!(app.world().get::<Velocity>(id).unwrap().0, before);
    }

    #[test]
    fn single_step_advances_exactly_one_tick_then_re_pauses() {
        let mut app = sim_app(SimConfig::default());
        let id = app
            .world_mut()
            .spawn((
                Boid,
                Velocity(Vec2::new(100.0, 0.0)),
                Transform::from_xyz(0.0, 0.0, 0.0),
            ))
            .id();
        app.world_mut().spawn((
            Boid,
            Velocity(Vec2::Y * 100.0),
            Transform::from_xyz(10.0, 0.0, 0.0),
        ));
        let before = app.world().get::<Velocity>(id).unwrap().0;
        app.world_mut().resource_mut::<SimPaused>().0 = true;
        app.world_mut().resource_mut::<StepOnce>().0 = true;

        tick(&mut app, 1);
        let after_step = app.world().get::<Velocity>(id).unwrap().0;
        assert_ne!(
            after_step, before,
            "the single step must actually steer the boid, not merely consume the request"
        );
        assert!(
            !app.world().resource::<StepOnce>().0,
            "StepOnce must consume itself"
        );

        tick(&mut app, 5);
        assert_eq!(
            app.world().get::<Velocity>(id).unwrap().0,
            after_step,
            "the simulation must be paused again after a single step"
        );
    }
}
