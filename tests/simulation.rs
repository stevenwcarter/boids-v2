//! Headless integration tests: no window, no GPU, safe in CI.

use bevy::prelude::*;
use bevy::time::TimeUpdateStrategy;
use boid_flocking_v2::SimulationPlugin;
use boid_flocking_v2::boid::{Boid, Velocity, WorldBounds};
use boid_flocking_v2::config::SimConfig;

/// Build a headless app and run its `Startup` schedule.
///
/// `TimeUpdateStrategy::FixedTimesteps(1)` (`bevy_time-0.19.1/src/lib.rs`)
/// makes every `app.update()` run the fixed loop exactly once, with no
/// wall-clock dependence. Like `TimeUpdateStrategy::ManualDuration`, its
/// first-ever application reports a zero `Time<Real>` delta because
/// `Time::<Real>::update_with_instant` only records a baseline instant on the
/// very first call (`bevy_time-0.19.1/src/real.rs:96-104`) — so the warm-up
/// `app.update()` below both runs `Startup` and absorbs that zero-delta
/// frame, keeping every `tick()` count below exact.
fn headless(config: SimConfig) -> App {
    let mut app = App::new();
    app.add_plugins(MinimalPlugins)
        .add_plugins(SimulationPlugin::new(config))
        .insert_resource(TimeUpdateStrategy::FixedTimesteps(1));
    app.update(); // warm-up: runs Startup, establishes Time<Real>'s baseline instant
    app
}

/// Drive `times` whole frames: one fixed tick plus one `Update` each.
fn tick(app: &mut App, times: usize) {
    for _ in 0..times {
        app.update();
    }
}

/// Circular variance of the headings: 0 means perfectly aligned, 1 means
/// uniformly scattered.
fn heading_variance(app: &mut App) -> f32 {
    let mut query = app.world_mut().query_filtered::<&Velocity, With<Boid>>();
    let headings: Vec<Vec2> = query
        .iter(app.world())
        .map(|v| v.0.normalize_or_zero())
        .collect();
    assert!(!headings.is_empty());
    let mean: Vec2 = headings.iter().copied().sum::<Vec2>() / headings.len() as f32;
    1.0 - mean.length()
}

#[test]
fn spawns_the_configured_number_of_boids() {
    let mut app = headless(SimConfig {
        boids: 120,
        seed: 7,
        ..Default::default()
    });
    let count = app.world_mut().query::<&Boid>().iter(app.world()).count();
    assert_eq!(count, 120);
}

#[test]
fn no_position_or_velocity_becomes_nan_after_a_long_run() {
    let mut app = headless(SimConfig {
        boids: 300,
        seed: 11,
        ..Default::default()
    });
    tick(&mut app, 600);

    let mut query = app
        .world_mut()
        .query_filtered::<(&Transform, &Velocity), With<Boid>>();
    for (transform, velocity) in query.iter(app.world()) {
        assert!(
            transform.translation.is_finite(),
            "position {:?}",
            transform.translation
        );
        assert!(velocity.0.is_finite(), "velocity {:?}", velocity.0);
    }
}

#[test]
fn every_boid_stays_within_the_world_bounds() {
    let mut app = headless(SimConfig {
        boids: 300,
        seed: 13,
        ..Default::default()
    });
    tick(&mut app, 600);

    let half = app.world().resource::<WorldBounds>().0 / 2.0;
    let mut query = app.world_mut().query_filtered::<&Transform, With<Boid>>();
    for transform in query.iter(app.world()) {
        let p = transform.translation.truncate();
        // Steering keeps them in; the integration clamp is the backstop.
        assert!(p.x.abs() <= half.x + 1.0, "x = {} exceeded {}", p.x, half.x);
        assert!(p.y.abs() <= half.y + 1.0, "y = {} exceeded {}", p.y, half.y);
    }
}

#[test]
fn speed_stays_within_the_configured_range() {
    let config = SimConfig {
        boids: 300,
        seed: 17,
        ..Default::default()
    };
    let (min, max) = (config.min_speed, config.max_speed);
    let mut app = headless(config);
    tick(&mut app, 600);

    let mut query = app.world_mut().query_filtered::<&Velocity, With<Boid>>();
    for velocity in query.iter(app.world()) {
        let speed = velocity.0.length();
        assert!(
            speed >= min - 1e-2 && speed <= max + 1e-2,
            "speed {speed} outside [{min}, {max}]"
        );
    }
}

/// The behavioural test: the flock must actually flock.
#[test]
fn headings_converge_over_time() {
    let mut app = headless(SimConfig {
        boids: 400,
        seed: 19,
        // Concentrate them so they can see each other.
        width: 600.0,
        height: 600.0,
        ..Default::default()
    });

    let before = heading_variance(&mut app);
    tick(&mut app, 600);
    let after = heading_variance(&mut app);

    assert!(
        after < before * 0.85,
        "headings did not converge: variance went from {before} to {after}"
    );
}

#[test]
fn the_same_seed_produces_an_identical_simulation() {
    let config = SimConfig {
        boids: 150,
        seed: 23,
        ..Default::default()
    };
    let snapshot = |app: &mut App| -> Vec<[f32; 4]> {
        let mut query = app
            .world_mut()
            .query_filtered::<(&Transform, &Velocity), With<Boid>>();
        query
            .iter(app.world())
            .map(|(t, v)| [t.translation.x, t.translation.y, v.0.x, v.0.y])
            .collect()
    };

    let mut a = headless(config.clone());
    let mut b = headless(config);
    tick(&mut a, 120);
    tick(&mut b, 120);

    assert_eq!(snapshot(&mut a), snapshot(&mut b));
}

#[test]
fn different_seeds_produce_different_simulations() {
    let mut a = headless(SimConfig {
        boids: 150,
        seed: 1,
        ..Default::default()
    });
    let mut b = headless(SimConfig {
        boids: 150,
        seed: 2,
        ..Default::default()
    });
    tick(&mut a, 120);
    tick(&mut b, 120);

    let snapshot = |app: &mut App| -> Vec<[f32; 2]> {
        let mut query = app.world_mut().query_filtered::<&Transform, With<Boid>>();
        query
            .iter(app.world())
            .map(|t| [t.translation.x, t.translation.y])
            .collect()
    };
    assert_ne!(snapshot(&mut a), snapshot(&mut b));
}
