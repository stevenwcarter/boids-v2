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
pub mod params;
pub mod render;
pub mod spatial;

#[cfg(not(target_family = "wasm"))]
pub mod cli;

#[cfg(target_family = "wasm")]
pub mod web;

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
    /// # Panics
    ///
    /// Panics with [`SimConfig::validate`]'s error message if `config` is
    /// invalid. `main` also validates before ever reaching this point, so a
    /// native run exits cleanly with a message and code 2 instead -- this
    /// guards a library consumer that builds a `SimulationPlugin` directly
    /// (skipping `main`/[`run`]) from a confusing panic deep inside
    /// `spawn_boids` instead (e.g. an empty `random_range` from `width: 0.0`).
    pub fn new(config: SimConfig) -> Self {
        if let Err(error) = config.validate() {
            panic!("invalid SimConfig: {error}");
        }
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
///
/// # Panics
///
/// Panics with [`SimConfig::validate`]'s error message if `config` is
/// invalid, before any window or `App` is built. `main` already validates and
/// exits cleanly instead; this is for a library consumer that calls `run`
/// directly.
pub fn run(config: SimConfig) {
    if let Err(error) = config.validate() {
        panic!("invalid SimConfig: {error}");
    }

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

    #[cfg(not(target_family = "wasm"))]
    let primary_window = Window {
        title: "Boids".to_owned(),
        resolution: bevy::window::WindowResolution::new(config.width as u32, config.height as u32),
        present_mode,
        ..default()
    };

    // On the web the viewport owns the size: `fit_canvas_to_parent` resizes
    // the canvas *backing store* to its parent, so the render is crisp rather
    // than a CSS-stretched buffer, and `WorldBounds` (which syncs from the
    // window every frame) follows automatically.
    //
    // `prevent_default_event_handling` defaults to true, which swallows F5,
    // Ctrl+R and F12 whenever the canvas has focus -- hostile on a full-tab
    // page. Space still reaches the app; `overflow: hidden` means it has
    // nothing to scroll.
    //
    // The same flag ALSO gates suppression of the `contextmenu` event, not
    // just the reload/devtools keys Bevy's own doc comment describes --
    // confirmed against
    // winit-0.30.13/src/platform_impl/web/web_sys/canvas.rs:434-441, where
    // `on_context_menu` checks the identical `prevent_default` cell. Turning
    // this flag off therefore also re-enables the browser's native
    // right-click menu, which is load-bearing here since right-drag is bound
    // to repel. Do NOT flip this back to `true` to fix that --
    // `web/index.html` compensates with its own `contextmenu` listener,
    // keeping F5/Ctrl+R/F12 suppressed.
    #[cfg(target_family = "wasm")]
    let primary_window = Window {
        title: "Boids".to_owned(),
        canvas: Some("#boids".to_owned()),
        fit_canvas_to_parent: true,
        prevent_default_event_handling: false,
        present_mode,
        ..default()
    };

    App::new()
        .add_plugins(DefaultPlugins.set(WindowPlugin {
            primary_window: Some(primary_window),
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[should_panic(expected = "invalid SimConfig")]
    fn simulation_plugin_new_rejects_an_invalid_config() {
        let _ = SimulationPlugin::new(SimConfig {
            width: 0.0,
            ..Default::default()
        });
    }

    /// `run` validates before building any `App`/window, so this panics
    /// immediately and is safe to exercise directly in a headless test.
    #[test]
    #[should_panic(expected = "invalid SimConfig")]
    fn run_rejects_an_invalid_config_before_building_an_app() {
        run(SimConfig {
            width: 0.0,
            ..Default::default()
        });
    }
}
