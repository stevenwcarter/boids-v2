//! Procedural visuals: one shared triangle mesh, a small palette of shared
//! materials, and the two per-frame systems that point boids along their
//! heading and colour them by speed.
//!
//! No asset files anywhere — everything is built at startup, so the eventual
//! wasm bundle is code only with no `AssetServer` round-trip in the browser.

use core::f32::consts::FRAC_PI_2;

use bevy::prelude::*;

use crate::boid::{Boid, PaletteIndex, Velocity};
use crate::config::SimConfig;

/// The shared mesh and material handles every boid draws with.
///
/// One mesh and `palette_steps` materials means the whole flock renders in
/// roughly `palette_steps` draw calls, however many boids there are.
#[derive(Resource, Debug)]
pub struct BoidAssets {
    pub mesh: Handle<Mesh>,
    pub palette: Vec<Handle<ColorMaterial>>,
}

/// Map a speed onto a palette bucket.
///
/// Clamps rather than wrapping, so a boid briefly outside the configured range
/// takes the end colour instead of flipping to the opposite end of the ramp.
pub fn speed_bucket(speed: f32, min: f32, max: f32, steps: usize) -> usize {
    if steps <= 1 {
        return 0;
    }
    let span = max - min;
    if !span.is_finite() || span <= 0.0 {
        return 0;
    }
    let normalised = ((speed - min) / span).clamp(0.0, 1.0);
    let index = (normalised * steps as f32) as usize;
    index.min(steps - 1)
}

/// Build the triangle mesh and the cool-to-warm palette, once.
pub fn setup_boid_assets(
    mut commands: Commands,
    config: Res<SimConfig>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<ColorMaterial>>,
) {
    // A slim isoceles triangle pointing along +Y. The heading system relies on
    // that orientation; see `orient_to_heading`.
    let height = config.boid_size;
    let half_width = config.boid_size * 0.38;
    let mesh = meshes.add(Triangle2d::new(
        Vec2::new(0.0, height * 0.5),
        Vec2::new(-half_width, -height * 0.5),
        Vec2::new(half_width, -height * 0.5),
    ));

    let steps = config.palette_steps.max(1);
    let palette = (0..steps)
        .map(|i| {
            let t = if steps == 1 {
                0.0
            } else {
                i as f32 / (steps - 1) as f32
            };
            // 210 degrees (cool blue) through to 25 degrees (warm orange).
            let hue = 210.0 + t * (25.0 - 210.0);
            materials.add(ColorMaterial::from_color(Color::hsl(hue, 0.85, 0.62)))
        })
        .collect();

    commands.insert_resource(BoidAssets { mesh, palette });
}

/// Boids that have not yet been given a mesh, i.e. boids spawned since the
/// last frame. Factored out of `attach_boid_visuals`'s query so the filter
/// tuple doesn't trip clippy's `type_complexity` lint.
type Unrendered = (With<Boid>, Without<Mesh2d>);

/// Give every newly spawned boid the shared mesh and its starting material.
pub fn attach_boid_visuals(
    mut commands: Commands,
    assets: Res<BoidAssets>,
    config: Res<SimConfig>,
    new_boids: Query<(Entity, &Velocity), Unrendered>,
) {
    for (entity, velocity) in &new_boids {
        let bucket = speed_bucket(
            velocity.0.length(),
            config.min_speed,
            config.max_speed,
            assets.palette.len(),
        );
        commands.entity(entity).insert((
            Mesh2d(assets.mesh.clone()),
            MeshMaterial2d(assets.palette[bucket].clone()),
            PaletteIndex(bucket),
        ));
    }
}

/// Point each boid along its velocity.
///
/// `Vec2::to_angle` measures from `+X`, and the mesh points along `+Y`, hence
/// the `FRAC_PI_2` correction. Changing the mesh orientation means changing
/// this.
pub fn orient_to_heading(mut boids: Query<(&Velocity, &mut Transform), With<Boid>>) {
    for (velocity, mut transform) in &mut boids {
        if velocity.0.length_squared() > f32::EPSILON {
            transform.rotation = Quat::from_rotation_z(velocity.0.to_angle() - FRAC_PI_2);
        }
    }
}

/// Swap a boid's material when, and only when, its speed bucket changes.
///
/// The `PaletteIndex` guard is load-bearing: writing `MeshMaterial2d` every
/// frame would mark every boid changed every frame and defeat change
/// detection in render extraction.
pub fn recolour_by_speed(
    assets: Res<BoidAssets>,
    config: Res<SimConfig>,
    mut boids: Query<
        (
            &Velocity,
            &mut PaletteIndex,
            &mut MeshMaterial2d<ColorMaterial>,
        ),
        With<Boid>,
    >,
) {
    let steps = assets.palette.len();
    for (velocity, mut index, mut material) in &mut boids {
        let bucket = speed_bucket(
            velocity.0.length(),
            config.min_speed,
            config.max_speed,
            steps,
        );
        if bucket != index.0 {
            index.0 = bucket;
            material.0 = assets.palette[bucket].clone();
        }
    }
}

/// Registers asset setup and the three per-frame visual systems.
///
/// Added to plain `Update` with no system set: `FrameSet` (Task 8's
/// `src/input.rs`) does not exist yet, and Task 9 retrofits these three
/// systems into `FrameSet::Present`.
// Not called yet: `SimulationPlugin` (Task 9) wires every module's `plugin`
// into the app, and this module's own tests call `orient_to_heading` directly
// rather than through `plugin`. `expect` (rather than `allow`) means rustc
// tells us the day that wiring lands and this attribute becomes unnecessary.
#[expect(dead_code, reason = "wired into SimulationPlugin in Task 9")]
pub(crate) fn plugin(app: &mut App) {
    app.add_systems(Startup, setup_boid_assets).add_systems(
        Update,
        (attach_boid_visuals, orient_to_heading, recolour_by_speed),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slowest_speed_maps_to_the_first_bucket() {
        assert_eq!(speed_bucket(80.0, 80.0, 220.0, 16), 0);
    }

    #[test]
    fn fastest_speed_maps_to_the_last_bucket() {
        assert_eq!(speed_bucket(220.0, 80.0, 220.0, 16), 15);
    }

    #[test]
    fn midpoint_maps_to_a_middle_bucket() {
        let bucket = speed_bucket(150.0, 80.0, 220.0, 16);
        assert!(
            (6..=9).contains(&bucket),
            "expected a middle bucket, got {bucket}"
        );
    }

    #[test]
    fn speeds_outside_the_range_are_clamped_not_wrapped() {
        assert_eq!(speed_bucket(-500.0, 80.0, 220.0, 16), 0);
        assert_eq!(speed_bucket(99_999.0, 80.0, 220.0, 16), 15);
    }

    #[test]
    fn a_single_step_palette_always_yields_bucket_zero() {
        for speed in [0.0, 80.0, 150.0, 220.0, 1000.0] {
            assert_eq!(speed_bucket(speed, 80.0, 220.0, 1), 0);
        }
    }

    #[test]
    fn a_degenerate_speed_range_does_not_divide_by_zero() {
        let bucket = speed_bucket(100.0, 100.0, 100.0, 16);
        assert!(bucket < 16, "got {bucket}");
    }

    #[test]
    fn buckets_increase_monotonically_with_speed() {
        let mut previous = 0;
        for step in 0..=100 {
            let speed = 80.0 + (220.0 - 80.0) * step as f32 / 100.0;
            let bucket = speed_bucket(speed, 80.0, 220.0, 16);
            assert!(bucket >= previous, "bucket went backwards at speed {speed}");
            previous = bucket;
        }
    }

    #[test]
    fn heading_rotation_points_the_triangle_along_the_velocity() {
        // The mesh points along +Y, so a boid moving along +X must be rotated
        // by -90 degrees.
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .add_systems(Update, orient_to_heading);
        let id = app
            .world_mut()
            .spawn((Boid, Velocity(Vec2::new(100.0, 0.0)), Transform::default()))
            .id();
        app.update();

        let rotation = app.world().get::<Transform>(id).unwrap().rotation;
        let nose = rotation * Vec3::Y;
        assert!(nose.x > 0.99, "nose should point along +X, got {nose:?}");
    }

    #[test]
    fn heading_rotation_ignores_a_stationary_boid() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .add_systems(Update, orient_to_heading);
        let id = app
            .world_mut()
            .spawn((Boid, Velocity(Vec2::ZERO), Transform::default()))
            .id();
        app.update();
        assert!(
            app.world()
                .get::<Transform>(id)
                .unwrap()
                .rotation
                .is_finite()
        );
    }
}
