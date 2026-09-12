//! A 2D boids flocking simulation built with Bevy.
//!
//! The crate is a library so integration tests can build a headless `App`;
//! [`main`](../main/index.html) is a thin wrapper that parses the CLI and calls
//! [`run`].
//!
//! # Layering
//!
//! [`SimulationPlugin`] contains only simulation logic — no window, no
//! camera, no renderer, no input handling. That is what lets
//! `tests/simulation.rs` pair it with `MinimalPlugins` and run headlessly:
//! `render::plugin` needs `AssetPlugin` (for `Assets<Mesh>` /
//! `Assets<ColorMaterial>`) and `input::plugin` needs `InputPlugin` (for
//! `ButtonInput<KeyCode>`), neither of which `MinimalPlugins` provides. [`run`]
//! adds `DefaultPlugins`, those three presentation plugins, the camera and the
//! clear colour on top.

pub mod boid;
pub mod config;
pub mod debug;
pub mod flocking;
pub mod input;
pub mod render;
pub mod spatial;

#[cfg(not(target_family = "wasm"))]
pub mod cli;

use bevy::prelude::*;
use rand::SeedableRng;
use rand_chacha::ChaCha8Rng;

use crate::boid::{Grid, SimRng, WorldBounds};
use crate::config::SimConfig;
use crate::input::FrameSet;
use crate::spatial::SpatialGrid;

/// Everything the simulation does, independent of how it is displayed.
///
/// Deliberately does not add `render`, `input` or `debug`: those need
/// `AssetPlugin`/`InputPlugin` from `DefaultPlugins`, which `MinimalPlugins`
/// does not provide. [`run`] layers them on top for the windowed app.
pub struct SimulationPlugin {
    config: SimConfig,
}

impl SimulationPlugin {
    pub fn new(config: SimConfig) -> Self {
        Self { config }
    }
}

impl Plugin for SimulationPlugin {
    fn build(&self, app: &mut App) {
        let bounds = Vec2::new(self.config.width, self.config.height);

        app.insert_resource(Time::<Fixed>::from_hz(self.config.tick_hz))
            .insert_resource(WorldBounds(bounds))
            .insert_resource(Grid(SpatialGrid::new(
                bounds,
                self.config.perception_radius,
            )))
            .insert_resource(SimRng(ChaCha8Rng::seed_from_u64(self.config.seed)))
            .insert_resource(self.config.clone())
            .configure_sets(
                Update,
                (FrameSet::Input, FrameSet::Integrate, FrameSet::Present).chain(),
            )
            .add_systems(
                Update,
                crate::boid::integrate_positions.in_set(FrameSet::Integrate),
            );

        crate::boid::plugin(app);
        crate::flocking::plugin(app);
    }
}

/// Build and run the windowed application.
///
/// Layers `DefaultPlugins`, rendering, input handling and the debug overlay
/// on top of [`SimulationPlugin`], then spawns the camera and starts the loop.
pub fn run(config: SimConfig) {
    let clear = Color::srgb_u8(
        (config.background >> 16) as u8,
        (config.background >> 8) as u8,
        config.background as u8,
    );
    let present_mode = if config.vsync {
        bevy::window::PresentMode::AutoVsync
    } else {
        bevy::window::PresentMode::AutoNoVsync
    };
    let resolution = bevy::window::WindowResolution::new(config.width as u32, config.height as u32);

    App::new()
        .add_plugins(DefaultPlugins.set(WindowPlugin {
            primary_window: Some(Window {
                title: "Boids".to_owned(),
                resolution,
                present_mode,
                ..default()
            }),
            ..default()
        }))
        .insert_resource(ClearColor(clear))
        .add_plugins(SimulationPlugin::new(config))
        .add_plugins((
            crate::render::plugin,
            crate::input::plugin,
            crate::debug::plugin,
        ))
        .add_systems(Startup, spawn_camera)
        .run();
}

fn spawn_camera(mut commands: Commands) {
    commands.spawn(Camera2d);
}
