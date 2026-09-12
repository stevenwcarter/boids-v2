//! The flocking rules, as pure functions over plain data.
//!
//! Keeping these free of ECS types means each rule can be asserted in
//! isolation, which is where the actual behaviour of the simulation lives.

use bevy::math::Vec2;

use crate::spatial::Agent;

/// Which way the mouse pointer pushes boids.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PointerMode {
    Attract,
    Repel,
}

/// Push away from neighbours that are too close.
///
/// Weighted by inverse distance so a very near neighbour dominates. Unweighted
/// separation lets a dense flock collapse into a single point, because a
/// hundred distant neighbours out-vote the one that is about to be collided
/// with.
pub fn separation(pos: Vec2, neighbours: &[Agent], separation_radius: f32) -> Vec2 {
    let mut force = Vec2::ZERO;
    for other in neighbours {
        let offset = pos - other.pos;
        let distance = offset.length();
        if distance > 0.0 && distance < separation_radius {
            force += offset / (distance * distance);
        }
    }
    force
}

/// Steer toward the average heading of the neighbours.
pub fn alignment(vel: Vec2, neighbours: &[Agent]) -> Vec2 {
    if neighbours.is_empty() {
        return Vec2::ZERO;
    }
    let average: Vec2 = neighbours.iter().map(|a| a.vel).sum::<Vec2>() / neighbours.len() as f32;
    average - vel
}

/// Steer toward the centroid of the neighbours.
pub fn cohesion(pos: Vec2, neighbours: &[Agent]) -> Vec2 {
    if neighbours.is_empty() {
        return Vec2::ZERO;
    }
    let centroid: Vec2 = neighbours.iter().map(|a| a.pos).sum::<Vec2>() / neighbours.len() as f32;
    centroid - pos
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
        let force = separation(me, &[n(1, Vec2::new(5.0, 0.0), Vec2::ZERO)], 20.0);
        assert!(force.x < 0.0, "should push away along -X, got {force:?}");
    }

    #[test]
    fn separation_is_stronger_for_nearer_neighbors() {
        let near = separation(Vec2::ZERO, &[n(1, Vec2::new(2.0, 0.0), Vec2::ZERO)], 20.0);
        let far = separation(Vec2::ZERO, &[n(1, Vec2::new(18.0, 0.0), Vec2::ZERO)], 20.0);
        assert!(
            near.length() > far.length(),
            "inverse-distance weighting is what stops the flock collapsing to a point; \
             near={near:?} far={far:?}"
        );
    }

    /// `separation_is_stronger_for_nearer_neighbors` only checks monotonicity,
    /// which any decreasing falloff satisfies. Pin the exact magnitude so the
    /// exponent itself (inverse-distance, not inverse-square) can't drift:
    /// `force += offset / (distance * distance)` for a single neighbour
    /// reduces to `1.0 / distance`.
    #[test]
    fn separation_magnitude_is_pinned_to_inverse_distance() {
        let force = separation(Vec2::ZERO, &[n(1, Vec2::new(4.0, 0.0), Vec2::ZERO)], 20.0);
        assert!(
            (force.length() - 0.25).abs() < 1e-5,
            "expected magnitude 1/distance = 0.25, got {force:?}"
        );
    }

    #[test]
    fn separation_ignores_neighbors_beyond_the_separation_radius() {
        let force = separation(Vec2::ZERO, &[n(1, Vec2::new(50.0, 0.0), Vec2::ZERO)], 20.0);
        assert_eq!(force, Vec2::ZERO);
    }

    #[test]
    fn separation_of_no_neighbors_is_zero_and_finite() {
        let force = separation(Vec2::ZERO, &[], 20.0);
        assert_eq!(force, Vec2::ZERO);
        assert!(force.is_finite());
    }

    #[test]
    fn separation_handles_a_coincident_neighbor_without_nan() {
        let force = separation(Vec2::ZERO, &[n(1, Vec2::ZERO, Vec2::ZERO)], 20.0);
        assert!(force.is_finite(), "coincident neighbour produced {force:?}");
    }

    #[test]
    fn alignment_steers_toward_the_average_neighbor_heading() {
        let neighbours = [
            n(1, Vec2::new(10.0, 0.0), Vec2::new(100.0, 0.0)),
            n(2, Vec2::new(0.0, 10.0), Vec2::new(100.0, 0.0)),
        ];
        let force = alignment(Vec2::new(0.0, 100.0), &neighbours);
        assert!(force.x > 0.0, "should steer toward +X, got {force:?}");
    }

    #[test]
    fn alignment_of_no_neighbors_is_zero() {
        assert_eq!(alignment(Vec2::new(1.0, 0.0), &[]), Vec2::ZERO);
    }

    /// With `vel = (0, 100)` and a neighbour average of `(100, 0)`, both the
    /// correct `average - vel` and a buggy bare `average` give `x > 0`, so a
    /// sign-only check can't distinguish them. Assert the exact vector.
    #[test]
    fn alignment_subtracts_current_velocity_from_the_average() {
        let neighbours = [n(1, Vec2::ZERO, Vec2::new(100.0, 0.0))];
        let force = alignment(Vec2::new(0.0, 100.0), &neighbours);
        assert!((force.x - 100.0).abs() < 1e-5, "got {force:?}");
        assert!((force.y - (-100.0)).abs() < 1e-5, "got {force:?}");
    }

    #[test]
    fn cohesion_steers_toward_the_neighbor_centroid() {
        let neighbours = [
            n(1, Vec2::new(20.0, 0.0), Vec2::ZERO),
            n(2, Vec2::new(30.0, 0.0), Vec2::ZERO),
        ];
        let force = cohesion(Vec2::ZERO, &neighbours);
        assert!(force.x > 0.0, "should steer toward +X, got {force:?}");
    }

    #[test]
    fn cohesion_of_no_neighbors_is_zero() {
        assert_eq!(cohesion(Vec2::ZERO, &[]), Vec2::ZERO);
    }

    #[test]
    fn cohesion_at_the_centroid_is_zero() {
        let neighbours = [
            n(1, Vec2::new(-10.0, 0.0), Vec2::ZERO),
            n(2, Vec2::new(10.0, 0.0), Vec2::ZERO),
        ];
        let force = cohesion(Vec2::ZERO, &neighbours);
        assert!(force.length() < 1e-5, "expected ~zero, got {force:?}");
    }

    /// Both existing cohesion tests use `pos = Vec2::ZERO`, where
    /// `centroid - 0 == centroid` hides a dropped `- pos`. Use a non-zero pos
    /// and assert the exact expected vector.
    #[test]
    fn cohesion_subtracts_position_from_the_centroid() {
        let neighbours = [
            n(1, Vec2::new(15.0, 5.0), Vec2::ZERO),
            n(2, Vec2::new(25.0, 5.0), Vec2::ZERO),
        ];
        let force = cohesion(Vec2::new(5.0, 5.0), &neighbours);
        assert!((force.x - 15.0).abs() < 1e-5, "got {force:?}");
        assert!(force.y.abs() < 1e-5, "got {force:?}");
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
}
