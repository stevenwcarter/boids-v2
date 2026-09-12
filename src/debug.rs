//! An opt-in gizmo overlay for inspecting the simulation.
//!
//! Uses `bevy_gizmos`, which is already part of the `2d` feature profile, so
//! this costs no additional dependency.

use bevy::prelude::*;

use crate::boid::{Boid, DebugOverlay, Grid, Velocity, WorldBounds};
use crate::config::SimConfig;
use crate::input::FrameSet;

const GRID_COLOUR: Srgba = Srgba::new(0.25, 0.30, 0.40, 1.0);
const MARGIN_COLOUR: Srgba = Srgba::new(0.85, 0.55, 0.20, 1.0);
const PERCEPTION_COLOUR: Srgba = Srgba::new(0.35, 0.75, 1.0, 1.0);
const SEPARATION_COLOUR: Srgba = Srgba::new(1.0, 0.35, 0.45, 1.0);
const VELOCITY_COLOUR: Srgba = Srgba::new(0.55, 0.95, 0.65, 1.0);

/// Draw the grid, the edge margin band, every boid's heading, and the
/// perception/separation radii of a single sample boid.
pub fn draw_debug_overlay(
    overlay: Res<DebugOverlay>,
    config: Res<SimConfig>,
    bounds: Res<WorldBounds>,
    grid: Res<Grid>,
    boids: Query<(&Transform, &Velocity), With<Boid>>,
    mut gizmos: Gizmos,
) {
    if !overlay.0 {
        return;
    }

    let half = bounds.0 / 2.0;

    // Spatial grid cells.
    let (cols, rows) = grid.0.dims();
    let cell = grid.0.cell_size();
    for col in 0..=cols {
        let x = -half.x + col as f32 * cell;
        gizmos.line_2d(Vec2::new(x, -half.y), Vec2::new(x, half.y), GRID_COLOUR);
    }
    for row in 0..=rows {
        let y = -half.y + row as f32 * cell;
        gizmos.line_2d(Vec2::new(-half.x, y), Vec2::new(half.x, y), GRID_COLOUR);
    }

    // The band inside which edge steering applies.
    gizmos.rect_2d(
        Vec2::ZERO,
        bounds.0 - Vec2::splat(config.edge_margin * 2.0),
        MARGIN_COLOUR,
    );

    // Heading of every boid.
    for (transform, velocity) in &boids {
        let pos = transform.translation.truncate();
        gizmos.line_2d(pos, pos + velocity.0 * 0.08, VELOCITY_COLOUR);
    }

    // Radii of one sample boid, so the numbers are legible on screen.
    if let Some((transform, _)) = boids.iter().next() {
        let pos = transform.translation.truncate();
        gizmos.circle_2d(pos, config.perception_radius, PERCEPTION_COLOUR);
        gizmos.circle_2d(pos, config.separation_radius, SEPARATION_COLOUR);
    }
}

/// Registers the debug overlay system in [`FrameSet::Present`].
// Not called yet: `SimulationPlugin` (Task 9) wires every module's `plugin`
// into the app, and this module has no tests of its own that call `plugin`
// directly. `expect` (rather than `allow`) means rustc tells us the day that
// wiring lands and this attribute becomes unnecessary.
#[expect(dead_code, reason = "wired into SimulationPlugin in Task 9")]
pub(crate) fn plugin(app: &mut App) {
    app.add_systems(Update, draw_debug_overlay.in_set(FrameSet::Present));
}
