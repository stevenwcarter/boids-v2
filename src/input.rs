//! Mouse and keyboard handling, plus the per-frame sync of the simulation
//! extent from the window.

use bevy::prelude::*;
use bevy::window::PrimaryWindow;

use crate::boid::{DebugOverlay, Pointer, SimPaused, StepOnce, WorldBounds};
use crate::flocking::PointerMode;

/// Ordering for the per-frame stages.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub enum FrameSet {
    Input,
    Integrate,
    Present,
}

/// Keep the simulation extent equal to the window's logical size.
///
/// A resource rather than a constant so resizing works, and so a wasm build
/// can point this at the canvas instead with no other change.
pub fn sync_world_bounds(
    window: Query<&Window, With<PrimaryWindow>>,
    mut bounds: ResMut<WorldBounds>,
) {
    let Ok(window) = window.single() else {
        return;
    };
    let size = Vec2::new(window.width(), window.height());
    if size.x > 0.0 && size.y > 0.0 && size != bounds.0 {
        bounds.0 = size;
    }
}

/// Convert the cursor to world space and record which button is held.
pub fn track_pointer(
    window: Query<&Window, With<PrimaryWindow>>,
    camera: Query<(&Camera, &GlobalTransform)>,
    buttons: Res<ButtonInput<MouseButton>>,
    mut pointer: ResMut<Pointer>,
) {
    pointer.mode = if buttons.pressed(MouseButton::Left) {
        Some(PointerMode::Attract)
    } else if buttons.pressed(MouseButton::Right) {
        Some(PointerMode::Repel)
    } else {
        None
    };

    let Ok(window) = window.single() else {
        pointer.world_pos = None;
        return;
    };
    let Ok((camera, camera_transform)) = camera.single() else {
        pointer.world_pos = None;
        return;
    };

    // `viewport_to_world_2d` returns a Result, not an Option.
    pointer.world_pos = window
        .cursor_position()
        .and_then(|cursor| camera.viewport_to_world_2d(camera_transform, cursor).ok());
}

/// Space pauses, `.` single-steps, `G` toggles the gizmo overlay.
pub fn handle_keyboard(
    keys: Res<ButtonInput<KeyCode>>,
    mut paused: ResMut<SimPaused>,
    mut step: ResMut<StepOnce>,
    mut overlay: ResMut<DebugOverlay>,
) {
    if keys.just_pressed(KeyCode::Space) {
        paused.0 = !paused.0;
    }
    if keys.just_pressed(KeyCode::Period) {
        step.0 = true;
    }
    if keys.just_pressed(KeyCode::KeyG) {
        overlay.0 = !overlay.0;
    }
}

/// Registers the per-frame input systems in [`FrameSet::Input`].
// Not called yet: `SimulationPlugin` (Task 9) wires every module's `plugin`
// into the app, and this module's own tests call `handle_keyboard` directly
// rather than through `plugin`. `expect` (rather than `allow`) means rustc
// tells us the day that wiring lands and this attribute becomes unnecessary.
#[expect(dead_code, reason = "wired into SimulationPlugin in Task 9")]
pub(crate) fn plugin(app: &mut App) {
    app.add_systems(
        Update,
        (sync_world_bounds, track_pointer, handle_keyboard).in_set(FrameSet::Input),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    fn keyboard_app() -> App {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<SimPaused>()
            .init_resource::<StepOnce>()
            .init_resource::<DebugOverlay>()
            .add_systems(Update, handle_keyboard);
        app
    }

    // `ButtonInput::press` only inserts into `just_pressed` when the key was
    // not already in `pressed` (bevy_input-0.19.1/src/button_input.rs:149),
    // and `clear` resets `just_pressed`/`just_released` but leaves `pressed`
    // alone. Two tests below press the *same* key twice in a row expecting
    // each call to register as a fresh tap, so this helper must also drop
    // the key from `pressed` — `reset` does exactly that, scoped to this one
    // key.
    fn press(app: &mut App, key: KeyCode) {
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(key);
        app.update();
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .reset(key);
    }

    #[test]
    fn space_toggles_pause() {
        let mut app = keyboard_app();
        assert!(!app.world().resource::<SimPaused>().0);
        press(&mut app, KeyCode::Space);
        assert!(app.world().resource::<SimPaused>().0);
        press(&mut app, KeyCode::Space);
        assert!(!app.world().resource::<SimPaused>().0);
    }

    #[test]
    fn period_requests_a_single_step() {
        let mut app = keyboard_app();
        press(&mut app, KeyCode::Period);
        assert!(app.world().resource::<StepOnce>().0);
    }

    #[test]
    fn g_toggles_the_debug_overlay() {
        let mut app = keyboard_app();
        assert!(!app.world().resource::<DebugOverlay>().0);
        press(&mut app, KeyCode::KeyG);
        assert!(app.world().resource::<DebugOverlay>().0);
        press(&mut app, KeyCode::KeyG);
        assert!(!app.world().resource::<DebugOverlay>().0);
    }

    #[test]
    fn an_unbound_key_changes_nothing() {
        let mut app = keyboard_app();
        press(&mut app, KeyCode::KeyZ);
        assert!(!app.world().resource::<SimPaused>().0);
        assert!(!app.world().resource::<StepOnce>().0);
        assert!(!app.world().resource::<DebugOverlay>().0);
    }
}
