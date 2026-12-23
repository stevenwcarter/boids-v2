//! Headless integration tests: no window, no GPU, safe in CI.

use bevy::prelude::*;
use bevy::time::TimeUpdateStrategy;
use boid_flocking_v2::SimulationPlugin;
use boid_flocking_v2::boid::{Boid, SimPaused, StepOnce, Velocity, WorldBounds};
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

/// Average, over every boid with at least one perceived neighbour, of the
/// cosine similarity between its own heading and its neighbours' average
/// heading: `1.0` means every boid moves exactly with its neighbours, `0.0`
/// means no local coherence at all.
///
/// This is a *local* coherence measure, not the population's global circular
/// variance. That distinction is deliberate: see `headings_converge_over_time`
/// for why a global metric is the wrong tool here.
fn local_alignment(app: &mut App, perception_radius: f32) -> f32 {
    let mut query = app
        .world_mut()
        .query_filtered::<(&Transform, &Velocity), With<Boid>>();
    let boids: Vec<(Vec2, Vec2)> = query
        .iter(app.world())
        .map(|(t, v)| (t.translation.truncate(), v.0))
        .collect();
    assert!(!boids.is_empty());

    let perception_sq = perception_radius * perception_radius;
    let mut total = 0.0_f32;
    let mut count = 0_usize;
    for (i, &(pos, vel)) in boids.iter().enumerate() {
        let mut sum = Vec2::ZERO;
        let mut neighbours = 0_usize;
        for (j, &(other_pos, other_vel)) in boids.iter().enumerate() {
            if i != j && pos.distance_squared(other_pos) <= perception_sq {
                sum += other_vel;
                neighbours += 1;
            }
        }
        if neighbours == 0 {
            continue;
        }
        let mine = vel.normalize_or_zero();
        let theirs = (sum / neighbours as f32).normalize_or_zero();
        total += mine.dot(theirs);
        count += 1;
    }
    assert!(count > 0, "no boid had any neighbour at all");
    total / count as f32
}

/// Nearest-neighbour distance for every boid, plus the fraction of boids
/// whose nearest neighbour is closer than `threshold`.
fn nearest_neighbor_stats(app: &mut App, threshold: f32) -> (f32, f32) {
    let mut query = app.world_mut().query_filtered::<&Transform, With<Boid>>();
    let positions: Vec<Vec2> = query
        .iter(app.world())
        .map(|t| t.translation.truncate())
        .collect();
    assert!(!positions.is_empty());

    let nearest: Vec<f32> = positions
        .iter()
        .enumerate()
        .map(|(i, &pos)| {
            positions
                .iter()
                .enumerate()
                .filter(|&(j, _)| j != i)
                .map(|(_, &other)| pos.distance(other))
                .fold(f32::INFINITY, f32::min)
        })
        .collect();

    let mean = nearest.iter().sum::<f32>() / nearest.len() as f32;
    let too_close = nearest.iter().filter(|&&d| d < threshold).count();
    let overlap_fraction = too_close as f32 / nearest.len() as f32;
    (mean, overlap_fraction)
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
///
/// This used to assert on the *global* circular variance of every boid's
/// heading (`1.0 - |mean(normalized velocities)|`), at a reduced population
/// (400 boids in a 600x600 box) chosen to make them "concentrate... so they
/// can see each other". That box's `edge_margin: 120.0` default covers 40% of
/// each axis, so edge steering -- not flocking -- dominated the interior, and
/// the test only passed by accident on some seeds.
///
/// Using the production box and boid count instead
/// (`SimConfig::default()`: 1500 boids, 1280x720, `edge_margin: 120.0` is a
/// representative 9.4% of the width) fixes the margin confound, but measuring
/// the same *global* metric there is still unreliable across seeds with the
/// Reynolds-form steering this project now uses: over 15 seeds at 600 ticks,
/// the global variance ratio ranged from 0.66 to 0.98, i.e. it does not
/// reliably clear any fixed bar. Driving the run out to 6000 ticks doesn't
/// fix this -- global variance was observed to *oscillate* (e.g. one seed's
/// ratio went 0.97 -> 0.55 -> 0.44 -> 0.89 across checkpoints), because a
/// population this size naturally settles into a handful of
/// locally-coherent sub-flocks heading in different directions. That is
/// correct emergent flocking behaviour, not a bug, and no amount of tuning
/// or additional ticks makes a *global* single-heading consensus reliable to
/// assert on.
///
/// So this test asserts the *local* claim the alignment rule actually makes:
/// each boid's heading agrees with its own neighbours', measured as
/// [`local_alignment`]. That is robust: measured at production scale
/// (`SimConfig::default()`, `perception_radius: 45.0`) over the same 15
/// seeds, `before` (right after spawn) was in `[-0.015, 0.038]` and `after`
/// 600 ticks was in `[0.845, 0.928]` -- every seed, no exceptions. Disabling
/// alignment entirely (`alignment_weight: 0.0`) drops `after` to `[0.05,
/// 0.10]` on the same seeds, confirming the metric actually exercises the
/// rule. Re-measured against the anti-overlap retune in
/// `boids_do_not_overlap_at_steady_state` (`separation_radius: 40.0`,
/// `cohesion_weight: 0.6`), `after` shifted slightly to `[0.861, 0.938]`
/// over the same 15 seeds -- comfortably clear of the `0.7` bar below, so
/// that retune did not trade alignment away for less overlap.
#[test]
fn headings_converge_over_time() {
    let config = SimConfig {
        seed: 19,
        ..Default::default()
    };
    let perception_radius = config.perception_radius;
    let mut app = headless(config);

    let before = local_alignment(&mut app, perception_radius);
    tick(&mut app, 600);
    let after = local_alignment(&mut app, perception_radius);

    assert!(
        before < 0.1,
        "expected near-zero local coherence right after spawn, got {before}"
    );
    assert!(
        after > 0.7,
        "boids did not converge with their neighbours' heading: local \
         alignment only reached {after}"
    );
}

/// The user's reported complaint, encoded as a test: at production density,
/// boids must not pile up on top of each other.
///
/// ## What this measures, and why
///
/// For each seed: settle for `OVERLAP_SETTLE_TICKS`, then sample the fraction
/// of boids whose nearest neighbour is closer than `boid_size` every
/// `OVERLAP_SAMPLE_INTERVAL` ticks, `OVERLAP_SAMPLES` times, and average.
/// The assertion is on the mean of those per-seed averages.
///
/// Two earlier versions asserted on a single instant (tick 600) -- first for
/// one seed, then on the worst of these 15 seeds with a `< 0.07` bar. Both
/// were measuring noise. With the tuning unchanged, the instantaneous
/// fraction for one seed swings by a factor of three within 200 ticks (seed
/// 31: 3.6% at tick 500, 8.9% at 600, 11.9% at 640), and at tick 600, 11 of
/// 60 seeds outside this list sit above 7% (median 4.8%, max 13.0%). The
/// simulation is chaotic, so last-bit float differences between platforms
/// pick different trajectories: the worst-of-15 snapshot was recorded as
/// 5.73% where it was tuned and is 8.9% on aarch64 macOS for the same commit,
/// same `Cargo.lock`, same seeds. The run is deterministic per platform, so
/// that test was not flaky -- it passed or failed permanently depending on
/// the machine.
///
/// ## What this does and does not pin
///
/// Measured on aarch64 macOS with this exact statistic, over three disjoint
/// 15-seed sets (19-33, 40-54, 100-114):
///
/// | config                                   | pooled mean      |
/// |------------------------------------------|------------------|
/// | defaults                                 | 4.7% - 5.2%      |
/// | `separation_radius: 35.0`                | 5.0% - 5.9%      |
/// | `cohesion_weight: 0.8`                   | 5.5% - 5.9%      |
/// | both of the above (the pre-retune pair)  | 6.0% - 7.1%      |
/// | `separation_weight: 1.5`                 | 6.3% - 6.9%      |
/// | `separation_weight: 1.0`                 | 20.2% - 22.3%    |
///
/// So this is a guard against separation actually failing (the last row, or
/// the incommensurate-units bug in CLAUDE.md invariant 8), which lands far
/// past the bar on every seed set. It does **not** pin the fine tuning of
/// `separation_radius`/`cohesion_weight`: those rows overlap the defaults'
/// own seed-set spread, and no bar on this statistic separates them without
/// reintroducing the platform lottery. An earlier doc comment here claimed
/// reverting any one tuned constant pushed the worst case to 8.7%-14.4%;
/// per-seed averages of 7.6%-9.9% occur under the defaults too, so that was
/// the same noise. Judge fine tuning by sweeping many seeds, not by this test.
///
/// The `0.08` bar is roughly 1.5x the defaults' highest measured pooled mean
/// (5.2%), leaving room for cross-platform trajectory differences, and well
/// under half of what a real separation failure produces.
const OVERLAP_TEST_SEEDS: &[u64] = &[19, 20, 21, 22, 23, 24, 25, 26, 27, 28, 29, 30, 31, 32, 33];
const OVERLAP_SETTLE_TICKS: usize = 400;
const OVERLAP_SAMPLE_INTERVAL: usize = 20;
const OVERLAP_SAMPLES: usize = 21;

#[test]
fn boids_do_not_overlap_at_steady_state() {
    let boid_size = SimConfig::default().boid_size;
    let mut per_seed: Vec<(u64, f32)> = Vec::with_capacity(OVERLAP_TEST_SEEDS.len());

    for &seed in OVERLAP_TEST_SEEDS {
        let config = SimConfig {
            seed,
            ..Default::default()
        };
        let mut app = headless(config);
        tick(&mut app, OVERLAP_SETTLE_TICKS);

        let mut overlap_sum = 0.0_f32;
        let mut nearest_sum = 0.0_f32;
        for sample in 0..OVERLAP_SAMPLES {
            if sample > 0 {
                tick(&mut app, OVERLAP_SAMPLE_INTERVAL);
            }
            let (mean_nearest, overlap_fraction) = nearest_neighbor_stats(&mut app, boid_size);
            overlap_sum += overlap_fraction;
            nearest_sum += mean_nearest;
        }
        let mean_nearest = nearest_sum / OVERLAP_SAMPLES as f32;

        assert!(
            mean_nearest >= boid_size,
            "seed {seed}: boids are packed tighter than their own size on \
             average: mean nearest-neighbour distance {mean_nearest} < \
             boid_size {boid_size}"
        );

        per_seed.push((seed, overlap_sum / OVERLAP_SAMPLES as f32));
    }

    let pooled = per_seed.iter().map(|&(_, f)| f).sum::<f32>() / per_seed.len() as f32;
    let breakdown: Vec<String> = per_seed
        .iter()
        .map(|&(seed, f)| format!("{seed}: {:.1}%", f * 100.0))
        .collect();
    assert!(
        pooled < 0.08,
        "too many boids are overlapping a neighbour: time-averaged over \
         {OVERLAP_SAMPLES} samples and {} seeds, {:.1}% have a nearest \
         neighbour closer than boid_size {boid_size}; transient near-misses \
         are fine, this many is persistent clumping (per seed: {})",
        per_seed.len(),
        pooled * 100.0,
        breakdown.join(", "),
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

/// The regression test for the pause bug fixed alongside this test: before
/// the fix, `integrate_positions` was registered in `Update` with no run
/// condition of its own, so pausing only stopped `FixedUpdate` (steering)
/// while position integration kept consuming the last-computed velocities
/// every frame -- 220 world units of drift (exactly `max_speed`) over 60
/// paused frames, pinning every boid against the edge clamp within a few
/// seconds. Pause now works through `Time<Virtual>` (see
/// `boid::sync_pause_state`), which zeroes the frame delta `integrate_positions`
/// reads, so this asserts no motion **at all**, not merely reduced motion.
#[test]
fn pausing_stops_all_position_motion() {
    let mut app = headless(SimConfig {
        boids: 50,
        seed: 5,
        ..Default::default()
    });
    app.world_mut().resource_mut::<SimPaused>().0 = true;

    let snapshot = |app: &mut App| -> Vec<[f32; 3]> {
        let mut query = app.world_mut().query_filtered::<&Transform, With<Boid>>();
        query
            .iter(app.world())
            .map(|t| [t.translation.x, t.translation.y, t.translation.z])
            .collect()
    };

    let before = snapshot(&mut app);
    tick(&mut app, 60);
    let after = snapshot(&mut app);

    assert_eq!(
        before, after,
        "no boid's Transform should change at all while paused"
    );
}

/// Single-stepping a paused simulation must move every boid by exactly one
/// fixed tick's worth of motion (velocity after that tick's steering, times
/// one fixed timestep), then freeze again -- not leave positions untouched
/// (single-step would be meaningless) and not resume free-running motion.
#[test]
fn single_step_advances_positions_by_exactly_one_tick_then_freezes_again() {
    let mut app = headless(SimConfig {
        boids: 50,
        seed: 5,
        ..Default::default()
    });
    let timestep_secs = app
        .world()
        .resource::<Time<Fixed>>()
        .timestep()
        .as_secs_f32();
    let half = app.world().resource::<WorldBounds>().0 / 2.0;
    app.world_mut().resource_mut::<SimPaused>().0 = true;

    let snapshot = |app: &mut App| -> Vec<(Vec3, Vec2)> {
        let mut query = app
            .world_mut()
            .query_filtered::<(&Transform, &Velocity), With<Boid>>();
        query
            .iter(app.world())
            .map(|(t, v)| (t.translation, v.0))
            .collect()
    };

    // A frozen frame while paused, before ever stepping: nothing moves.
    let before = snapshot(&mut app);
    tick(&mut app, 1);
    assert_eq!(snapshot(&mut app), before, "a paused frame moved a boid");

    // Single-step: exactly one tick of steering, then exactly one tick's
    // worth of position integration.
    app.world_mut().resource_mut::<StepOnce>().0 = true;
    tick(&mut app, 1);
    let after_step = snapshot(&mut app);

    assert_ne!(
        after_step, before,
        "a single step must actually move something"
    );
    for ((before_pos, _), (after_pos, after_vel)) in before.iter().zip(after_step.iter()) {
        // Match `integrate_positions`'s own edge clamp exactly, so a boid
        // that happens to integrate past the world bounds on this one tick
        // doesn't produce a false failure here.
        let mut expected = *before_pos + (*after_vel * timestep_secs).extend(0.0);
        expected.x = expected.x.clamp(-half.x, half.x);
        expected.y = expected.y.clamp(-half.y, half.y);
        assert!(
            (expected - *after_pos).length() < 1e-3,
            "expected {expected:?}, got {after_pos:?} (one tick of velocity {after_vel:?} times {timestep_secs}s)"
        );
    }

    // Frozen again: the step must not repeat, and the simulation must not
    // resume free-running motion.
    tick(&mut app, 5);
    assert_eq!(
        snapshot(&mut app),
        after_step,
        "the simulation must be paused again after a single step"
    );
}

/// Unpausing must let both steering and position integration resume.
#[test]
fn unpausing_resumes_motion() {
    let mut app = headless(SimConfig {
        boids: 50,
        seed: 5,
        ..Default::default()
    });
    app.world_mut().resource_mut::<SimPaused>().0 = true;
    tick(&mut app, 10);

    let snapshot = |app: &mut App| -> Vec<[f32; 2]> {
        let mut query = app.world_mut().query_filtered::<&Transform, With<Boid>>();
        query
            .iter(app.world())
            .map(|t| [t.translation.x, t.translation.y])
            .collect()
    };
    let paused_positions = snapshot(&mut app);

    app.world_mut().resource_mut::<SimPaused>().0 = false;
    tick(&mut app, 10);
    let resumed_positions = snapshot(&mut app);

    assert_ne!(
        paused_positions, resumed_positions,
        "motion should resume once unpaused"
    );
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
