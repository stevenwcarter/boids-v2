# Boids Flocking Simulation Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** A 2D boids flocking simulation in Bevy 0.19.1 with every tunable exposed as a CLI flag, architected so the same simulation code can later compile to WebAssembly unchanged.

**Architecture:** A library crate (`boid_flocking`) plus a thin binary. Simulation state lives in ECS components; a uniform spatial grid gives O(n) neighbour search. Steering runs in `FixedUpdate` at a fixed rate so flocking behaviour is framerate-independent; position integration and presentation run in `Update` so motion is smooth at any refresh rate. Pure logic (grid, steering maths, config) is free of Bevy ECS types and unit-tested directly; systems are tested headlessly with `MinimalPlugins`.

**Tech Stack:** Rust edition 2024, Bevy 0.19.1 (`default-features = false, features = ["2d"]`), `rand` 0.10 + `rand_chacha` 0.10 (seeded, never `thread_rng`), `clap` 4 derive (native only).

**Spec:** `docs/superpowers/specs/2026-09-12-boids-flocking-design.md`

## Global Constraints

Every task's requirements implicitly include this section.

- **Edition 2024** in `Cargo.toml`, matching `rustfmt.toml`'s `edition = "2024"`.
- **Bevy `0.19.1`, `default-features = false, features = ["2d"]`.** Do not add the `ui`, `3d` or `audio` features. No `bevy_ui`, no `Text`, no on-screen HUD.
- **No asset files.** Everything procedural. Never call `AssetServer::load`.
- **Never use `rand::thread_rng()` or any unseeded RNG.** All randomness comes from the `SimRng` resource (`ChaCha8Rng`), seeded from `SimConfig::seed`.
- **`clap` and the `dev` feature are gated off wasm.** Nothing under `#[cfg(target_family = "wasm")]` may reference either.
- **Pure modules stay pure.** `spatial.rs`, `flocking.rs` and `config.rs` must not import `bevy::ecs` system types (`Query`, `Res`, `Commands`, `Commands`). `Vec2`/`Entity` from `bevy::math` / `bevy::ecs::entity` are fine — they are plain data.
- **Every task ends clippy- and fmt-clean:** `cargo clippy --all-targets -- -D warnings` and `cargo fmt --all --check` must pass before the commit step.
- **Commit `Cargo.lock`** in the same commit as any dependency change.
- **Append to `docs/bevy-learnings.md`** whenever you hit a Bevy API that differs from what this plan says, or any non-obvious compiler error. Record the verbatim error and the fix. This file is a project deliverable.
- **Verify, don't recall.** If a Bevy API in this plan does not compile, read the real source under `~/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f/bevy_*-0.19.1/` rather than guessing an alternative.

## File Structure

| File | Responsibility |
| --- | --- |
| `Cargo.toml` | Deps, features, profiles. **Already written — do not recreate.** |
| `.cargo/config.toml` | clang + mold linker. **Already written.** |
| `rustfmt.toml` | `edition = "2024"`. **Already written.** |
| `src/config.rs` | `SimConfig` plain data, `Default`, `validate()`, `ConfigError`. No Bevy systems. |
| `src/cli.rs` | `clap` derive → `SimConfig`. Native only. |
| `src/spatial.rs` | `SpatialGrid`, `Agent`. Pure. No ECS types. |
| `src/flocking.rs` | Pure steering functions + the `FixedUpdate` steering system + `SimSet`. |
| `src/boid.rs` | `Boid`, `Velocity`, `PaletteIndex` components; spawn system; integration system. |
| `src/render.rs` | `BoidAssets` palette build, heading rotation, speed→colour. |
| `src/input.rs` | Pointer tracking, pause/step, gizmo toggle, `WorldBounds` sync, `FrameSet`. |
| `src/debug.rs` | Gizmo overlay. |
| `src/lib.rs` | `SimulationPlugin`, `run()`, module wiring, re-exports. |
| `src/main.rs` | Parse CLI → validate → `run()`. Nothing else. |
| `tests/simulation.rs` | Headless `MinimalPlugins` integration tests. |

---

### Task 1: `SimConfig` — tunables, defaults, validation

**Files:**
- Create: `src/config.rs`
- Modify: `src/lib.rs` (create it; declare `pub mod config;`)

**Interfaces:**
- Consumes: nothing.
- Produces: `SimConfig` (all fields `pub`), `SimConfig::default()`, `SimConfig::validate(&self) -> Result<(), ConfigError>`, `ConfigError` (implements `std::error::Error` + `Display`). Every later task reads fields from `SimConfig`.

- [ ] **Step 1: Write the failing tests**

Create `src/config.rs` with only the tests plus a module doc comment:

```rust
//! Simulation tunables. Plain data: no Bevy systems, no platform specifics,
//! so the same struct can be produced by the native CLI or by a future
//! WebAssembly entry point reading `URLSearchParams`.

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_config_is_valid() {
        assert!(SimConfig::default().validate().is_ok());
    }

    #[test]
    fn default_boid_count_is_1500() {
        assert_eq!(SimConfig::default().boids, 1500);
    }

    #[test]
    fn rejects_zero_boids() {
        let cfg = SimConfig { boids: 0, ..Default::default() };
        assert!(matches!(cfg.validate(), Err(ConfigError::ZeroBoids)));
    }

    #[test]
    fn rejects_separation_radius_larger_than_perception() {
        let cfg = SimConfig {
            perception_radius: 10.0,
            separation_radius: 20.0,
            ..Default::default()
        };
        assert!(matches!(
            cfg.validate(),
            Err(ConfigError::SeparationExceedsPerception { .. })
        ));
    }

    #[test]
    fn accepts_separation_radius_equal_to_perception() {
        let cfg = SimConfig {
            perception_radius: 20.0,
            separation_radius: 20.0,
            ..Default::default()
        };
        assert!(cfg.validate().is_ok());
    }

    #[test]
    fn rejects_min_speed_above_max_speed() {
        let cfg = SimConfig { min_speed: 500.0, max_speed: 100.0, ..Default::default() };
        assert!(matches!(cfg.validate(), Err(ConfigError::SpeedRangeInverted { .. })));
    }

    #[test]
    fn rejects_non_finite_values() {
        let cfg = SimConfig { max_force: f32::NAN, ..Default::default() };
        assert!(matches!(cfg.validate(), Err(ConfigError::NotFinite { .. })));

        let cfg = SimConfig { cohesion_weight: f32::INFINITY, ..Default::default() };
        assert!(matches!(cfg.validate(), Err(ConfigError::NotFinite { .. })));
    }

    #[test]
    fn rejects_non_positive_dimensions() {
        for cfg in [
            SimConfig { perception_radius: 0.0, ..Default::default() },
            SimConfig { tick_hz: 0.0, ..Default::default() },
            SimConfig { boid_size: -1.0, ..Default::default() },
            SimConfig { width: 0.0, ..Default::default() },
            SimConfig { height: 0.0, ..Default::default() },
        ] {
            assert!(matches!(cfg.validate(), Err(ConfigError::NotPositive { .. })));
        }
    }

    #[test]
    fn rejects_zero_palette_steps() {
        let cfg = SimConfig { palette_steps: 0, ..Default::default() };
        assert!(matches!(cfg.validate(), Err(ConfigError::ZeroPaletteSteps)));
    }

    #[test]
    fn rejects_edge_margin_wider_than_half_the_window() {
        let cfg = SimConfig { width: 200.0, height: 200.0, edge_margin: 150.0, ..Default::default() };
        assert!(matches!(cfg.validate(), Err(ConfigError::EdgeMarginTooLarge { .. })));
    }

    #[test]
    fn config_error_displays_the_offending_values() {
        let cfg = SimConfig { min_speed: 500.0, max_speed: 100.0, ..Default::default() };
        let msg = cfg.validate().unwrap_err().to_string();
        assert!(msg.contains("500"), "message should name the value: {msg}");
        assert!(msg.contains("100"), "message should name the value: {msg}");
    }
}
```

- [ ] **Step 2: Run the tests to verify they fail**

Run: `cargo test --lib config 2>&1 | tail -20`
Expected: FAIL — `cannot find struct SimConfig`, `cannot find enum ConfigError`.

- [ ] **Step 3: Write the implementation**

Add above the `mod tests` block in `src/config.rs`:

```rust
use core::fmt;

/// Every tunable of the simulation.
///
/// Constructed by [`crate::cli`] on native targets. On WebAssembly a future
/// entry point will build the same struct from query parameters; nothing else
/// in the crate needs to change for that to work.
#[derive(Clone, Debug, PartialEq)]
pub struct SimConfig {
    /// Number of boids to spawn.
    pub boids: usize,
    /// Window width in pixels; also the initial simulation width.
    pub width: f32,
    /// Window height in pixels; also the initial simulation height.
    pub height: f32,
    /// Upper speed clamp, world units per second.
    pub max_speed: f32,
    /// Lower speed clamp, world units per second. Boids never stop.
    pub min_speed: f32,
    /// Maximum steering force applied in one tick, world units per second squared.
    pub max_force: f32,
    /// Neighbours within this distance influence a boid.
    pub perception_radius: f32,
    /// Neighbours within this distance are actively pushed away from.
    pub separation_radius: f32,
    pub separation_weight: f32,
    pub alignment_weight: f32,
    pub cohesion_weight: f32,
    /// Width of the band along each edge in which boids are turned back.
    pub edge_margin: f32,
    /// Turn-back force at the wall itself, falling to zero at the margin.
    pub edge_turn_strength: f32,
    /// Radius of the mouse pointer's influence.
    pub pointer_radius: f32,
    /// Magnitude of the mouse pointer's attract/repel force.
    pub pointer_strength: f32,
    /// Fixed simulation rate in Hertz.
    pub tick_hz: f64,
    /// Height of a boid's triangle in world units.
    pub boid_size: f32,
    /// Number of discrete colours in the speed ramp.
    pub palette_steps: usize,
    /// Background clear colour, as `0xRRGGBB`.
    pub background: u32,
    /// RNG seed. Identical seeds produce identical simulations.
    pub seed: u64,
    /// Whether to cap the frame rate to the display refresh rate.
    pub vsync: bool,
}

impl Default for SimConfig {
    fn default() -> Self {
        Self {
            boids: 1500,
            width: 1280.0,
            height: 720.0,
            max_speed: 220.0,
            min_speed: 80.0,
            max_force: 400.0,
            perception_radius: 45.0,
            separation_radius: 20.0,
            separation_weight: 1.6,
            alignment_weight: 1.0,
            cohesion_weight: 0.9,
            edge_margin: 120.0,
            edge_turn_strength: 400.0,
            pointer_radius: 200.0,
            pointer_strength: 600.0,
            tick_hz: 60.0,
            boid_size: 7.0,
            palette_steps: 16,
            background: 0x0b_0e_14,
            seed: DEFAULT_SEED,
            vsync: true,
        }
    }
}

/// Used when no `--seed` is supplied and no clock is available (wasm).
pub const DEFAULT_SEED: u64 = 0x_B01D_5EED_B01D_5EED;

/// Why a [`SimConfig`] cannot be used.
#[derive(Clone, Debug, PartialEq)]
pub enum ConfigError {
    ZeroBoids,
    ZeroPaletteSteps,
    SeparationExceedsPerception { separation: f32, perception: f32 },
    SpeedRangeInverted { min: f32, max: f32 },
    NotFinite { field: &'static str, value: f32 },
    NotPositive { field: &'static str, value: f64 },
    EdgeMarginTooLarge { margin: f32, limit: f32 },
}

impl fmt::Display for ConfigError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ZeroBoids => write!(f, "--boids must be at least 1"),
            Self::ZeroPaletteSteps => write!(f, "--palette-steps must be at least 1"),
            Self::SeparationExceedsPerception { separation, perception } => write!(
                f,
                "--separation-radius ({separation}) must not exceed --perception-radius ({perception})"
            ),
            Self::SpeedRangeInverted { min, max } => {
                write!(f, "--min-speed ({min}) must not exceed --max-speed ({max})")
            }
            Self::NotFinite { field, value } => {
                write!(f, "{field} must be a finite number, got {value}")
            }
            Self::NotPositive { field, value } => {
                write!(f, "{field} must be greater than zero, got {value}")
            }
            Self::EdgeMarginTooLarge { margin, limit } => write!(
                f,
                "--edge-margin ({margin}) must be less than half the smaller window dimension ({limit})"
            ),
        }
    }
}

impl core::error::Error for ConfigError {}

impl SimConfig {
    /// Check every constraint the simulation relies on.
    ///
    /// Called from `main` before the Bevy `App` is built, so a bad
    /// configuration produces a clear message instead of a panic deep inside
    /// a system.
    pub fn validate(&self) -> Result<(), ConfigError> {
        let finite: [(&'static str, f32); 15] = [
            ("--width", self.width),
            ("--height", self.height),
            ("--max-speed", self.max_speed),
            ("--min-speed", self.min_speed),
            ("--max-force", self.max_force),
            ("--perception-radius", self.perception_radius),
            ("--separation-radius", self.separation_radius),
            ("--separation-weight", self.separation_weight),
            ("--alignment-weight", self.alignment_weight),
            ("--cohesion-weight", self.cohesion_weight),
            ("--edge-margin", self.edge_margin),
            ("--edge-turn-strength", self.edge_turn_strength),
            ("--pointer-radius", self.pointer_radius),
            ("--pointer-strength", self.pointer_strength),
            ("--boid-size", self.boid_size),
        ];
        for (field, value) in finite {
            if !value.is_finite() {
                return Err(ConfigError::NotFinite { field, value });
            }
        }
        if !self.tick_hz.is_finite() {
            return Err(ConfigError::NotFinite {
                field: "--tick-hz",
                value: self.tick_hz as f32,
            });
        }

        if self.boids == 0 {
            return Err(ConfigError::ZeroBoids);
        }
        if self.palette_steps == 0 {
            return Err(ConfigError::ZeroPaletteSteps);
        }

        let positive: [(&'static str, f64); 5] = [
            ("--width", self.width as f64),
            ("--height", self.height as f64),
            ("--perception-radius", self.perception_radius as f64),
            ("--boid-size", self.boid_size as f64),
            ("--tick-hz", self.tick_hz),
        ];
        for (field, value) in positive {
            if value <= 0.0 {
                return Err(ConfigError::NotPositive { field, value });
            }
        }

        if self.separation_radius > self.perception_radius {
            return Err(ConfigError::SeparationExceedsPerception {
                separation: self.separation_radius,
                perception: self.perception_radius,
            });
        }
        if self.min_speed > self.max_speed {
            return Err(ConfigError::SpeedRangeInverted {
                min: self.min_speed,
                max: self.max_speed,
            });
        }

        let limit = self.width.min(self.height) / 2.0;
        if self.edge_margin >= limit {
            return Err(ConfigError::EdgeMarginTooLarge {
                margin: self.edge_margin,
                limit,
            });
        }

        Ok(())
    }
}
```

Create `src/lib.rs`:

```rust
//! A 2D boids flocking simulation.
//!
//! The crate is a library so integration tests can build a headless `App`;
//! `main.rs` is a thin wrapper that parses the CLI and calls [`run`].

pub mod config;
```

- [ ] **Step 4: Run the tests to verify they pass**

Run: `cargo test --lib config 2>&1 | tail -20`
Expected: PASS, 11 tests.

- [ ] **Step 5: Lint and commit**

```bash
cargo fmt --all
cargo clippy --all-targets -- -D warnings
git add Cargo.toml Cargo.lock .cargo rustfmt.toml src/config.rs src/lib.rs docs/
git commit -m "feat: add SimConfig with defaults and validation"
```

---

### Task 2: `SpatialGrid` — O(n) neighbour search

**Files:**
- Create: `src/spatial.rs`
- Modify: `src/lib.rs` (add `pub mod spatial;`)

**Interfaces:**
- Consumes: nothing from earlier tasks.
- Produces:
  - `pub struct Agent { pub entity: Entity, pub pos: Vec2, pub vel: Vec2 }` — `Clone + Copy + Debug + PartialEq`.
  - `SpatialGrid::new(bounds: Vec2, perception_radius: f32) -> SpatialGrid`
  - `SpatialGrid::clear(&mut self)`
  - `SpatialGrid::insert(&mut self, agent: Agent)`
  - `SpatialGrid::for_each_candidate(&self, pos: Vec2, f: impl FnMut(&Agent))`
  - `SpatialGrid::cell_size(&self) -> f32`, `SpatialGrid::dims(&self) -> (usize, usize)`, `SpatialGrid::bounds(&self) -> Vec2` — used by the debug overlay.
  - `SpatialGrid::len(&self) -> usize` and `is_empty`.

**Coordinate convention used everywhere in this crate:** world space is centred on the origin, so valid positions span `-bounds/2 ..= bounds/2`. The grid converts to a `[0, bounds)` local space internally.

- [ ] **Step 1: Write the failing tests**

Create `src/spatial.rs` containing only the module doc and this test module:

```rust
//! A uniform bucket grid for neighbour queries.
//!
//! Deliberately free of Bevy ECS types so it can be unit-tested as plain data.

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::math::Vec2;
    use rand::{Rng, SeedableRng};
    use rand_chacha::ChaCha8Rng;

    const BOUNDS: Vec2 = Vec2::new(400.0, 300.0);

    fn agent(index: u32, pos: Vec2) -> Agent {
        Agent { entity: Entity::from_raw_u32(index).unwrap(), pos, vel: Vec2::ZERO }
    }

    /// The oracle. Exists only to prove the grid finds the same set.
    fn naive_neighbors(agents: &[Agent], pos: Vec2, radius: f32) -> Vec<Entity> {
        let mut found: Vec<Entity> = agents
            .iter()
            .filter(|a| a.pos.distance(pos) <= radius)
            .map(|a| a.entity)
            .collect();
        found.sort();
        found
    }

    fn grid_neighbors(grid: &SpatialGrid, pos: Vec2, radius: f32) -> Vec<Entity> {
        let mut found = Vec::new();
        grid.for_each_candidate(pos, |a| {
            if a.pos.distance(pos) <= radius {
                found.push(a.entity);
            }
        });
        found.sort();
        found
    }

    #[test]
    fn cell_size_is_at_least_the_perception_radius() {
        // The 3x3 scan is only complete when this holds. See the property test.
        for radius in [1.0_f32, 7.5, 45.0, 120.0] {
            let grid = SpatialGrid::new(BOUNDS, radius);
            assert!(
                grid.cell_size() >= radius,
                "cell_size {} < perception radius {radius}",
                grid.cell_size()
            );
        }
    }

    #[test]
    fn insert_then_len_counts_agents() {
        let mut grid = SpatialGrid::new(BOUNDS, 50.0);
        assert!(grid.is_empty());
        grid.insert(agent(1, Vec2::ZERO));
        grid.insert(agent(2, Vec2::new(10.0, 10.0)));
        assert_eq!(grid.len(), 2);
    }

    #[test]
    fn clear_empties_without_shrinking_capacity() {
        let mut grid = SpatialGrid::new(BOUNDS, 50.0);
        for i in 0..50 {
            grid.insert(agent(i, Vec2::new(i as f32, 0.0)));
        }
        let capacity_before = grid.total_cell_capacity();
        grid.clear();
        assert_eq!(grid.len(), 0);
        assert_eq!(
            grid.total_cell_capacity(),
            capacity_before,
            "clear() must reuse allocations so a steady-state tick does not allocate"
        );
    }

    #[test]
    fn finds_an_agent_at_the_same_position() {
        let mut grid = SpatialGrid::new(BOUNDS, 50.0);
        grid.insert(agent(1, Vec2::new(5.0, 5.0)));
        assert_eq!(
            grid_neighbors(&grid, Vec2::new(5.0, 5.0), 50.0),
            vec![Entity::from_raw_u32(1).unwrap()]
        );
    }

    #[test]
    fn finds_neighbors_across_a_cell_boundary() {
        let mut grid = SpatialGrid::new(BOUNDS, 50.0);
        let size = grid.cell_size();
        // Straddle a boundary: one just below, one just above.
        let a = Vec2::new(-BOUNDS.x / 2.0 + size - 0.5, 0.0);
        let b = Vec2::new(-BOUNDS.x / 2.0 + size + 0.5, 0.0);
        grid.insert(agent(1, a));
        grid.insert(agent(2, b));
        let found = grid_neighbors(&grid, a, 50.0);
        assert_eq!(found.len(), 2, "boundary-straddling neighbour was missed");
    }

    #[test]
    fn agents_outside_bounds_are_clamped_into_edge_cells_not_dropped() {
        let mut grid = SpatialGrid::new(BOUNDS, 50.0);
        let far = Vec2::new(BOUNDS.x * 10.0, -BOUNDS.y * 10.0);
        grid.insert(agent(1, far));
        assert_eq!(grid.len(), 1);
        assert_eq!(
            grid_neighbors(&grid, far, 50.0),
            vec![Entity::from_raw_u32(1).unwrap()],
            "an out-of-bounds agent must still be findable near itself"
        );
    }

    #[test]
    fn corners_and_edges_do_not_panic() {
        let mut grid = SpatialGrid::new(BOUNDS, 50.0);
        let half = BOUNDS / 2.0;
        for corner in [
            half,
            -half,
            Vec2::new(half.x, -half.y),
            Vec2::new(-half.x, half.y),
        ] {
            grid.insert(agent(1, corner));
            grid.for_each_candidate(corner, |_| {});
        }
    }

    /// The load-bearing test. The 3x3 candidate scan is only correct because
    /// `cell_size >= perception_radius`; this asserts the consequence directly
    /// against a naive O(n^2) oracle rather than trusting the invariant.
    #[test]
    fn grid_neighbors_match_naive_neighbors_for_random_populations() {
        let mut rng = ChaCha8Rng::seed_from_u64(0xB01D);
        for trial in 0..200 {
            let radius = rng.random_range(5.0_f32..90.0);
            let bounds = Vec2::new(
                rng.random_range(120.0_f32..900.0),
                rng.random_range(120.0_f32..900.0),
            );
            let half = bounds / 2.0;

            let count = rng.random_range(1_usize..120);
            let agents: Vec<Agent> = (0..count)
                .map(|i| {
                    agent(
                        i as u32,
                        Vec2::new(
                            rng.random_range(-half.x..half.x),
                            rng.random_range(-half.y..half.y),
                        ),
                    )
                })
                .collect();

            let mut grid = SpatialGrid::new(bounds, radius);
            for a in &agents {
                grid.insert(*a);
            }

            for _ in 0..10 {
                let probe = Vec2::new(
                    rng.random_range(-half.x..half.x),
                    rng.random_range(-half.y..half.y),
                );
                assert_eq!(
                    grid_neighbors(&grid, probe, radius),
                    naive_neighbors(&agents, probe, radius),
                    "trial {trial}: grid disagreed with naive scan at {probe:?} \
                     (radius {radius}, bounds {bounds:?})"
                );
            }
        }
    }
}
```

Note `Entity::from_raw_u32` returns `Option<Entity>` in Bevy 0.19; if it does not compile, check the real signature in `bevy_ecs/src/entity/mod.rs` and record the correction in `docs/bevy-learnings.md`.

- [ ] **Step 2: Run the tests to verify they fail**

Run: `cargo test --lib spatial 2>&1 | tail -20`
Expected: FAIL — `cannot find struct Agent` / `SpatialGrid`.

- [ ] **Step 3: Write the implementation**

Add above the tests in `src/spatial.rs`:

```rust
use bevy::ecs::entity::Entity;
use bevy::math::Vec2;

/// A snapshot of the state a neighbour needs from another boid.
///
/// The grid stores copies rather than being queried alongside the ECS. That is
/// what lets the steering pass be a `par_iter_mut`: each boid mutates only its
/// own `Velocity` while reading an immutable `&SpatialGrid`, so there is no
/// aliasing between a mutable query and reads of other entities.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Agent {
    pub entity: Entity,
    pub pos: Vec2,
    pub vel: Vec2,
}

/// A uniform bucket grid over a world centred on the origin.
#[derive(Debug)]
pub struct SpatialGrid {
    cell_size: f32,
    bounds: Vec2,
    cols: usize,
    rows: usize,
    cells: Vec<Vec<Agent>>,
    len: usize,
}

impl SpatialGrid {
    /// Build a grid sized for `bounds` with cells large enough that a 3x3 scan
    /// around any point covers everything within `perception_radius`.
    ///
    /// `cell_size` is *derived*, never supplied, so the invariant the candidate
    /// scan depends on cannot be violated by a caller.
    pub fn new(bounds: Vec2, perception_radius: f32) -> Self {
        let bounds = Vec2::new(bounds.x.max(1.0), bounds.y.max(1.0));
        let cell_size = perception_radius.max(1.0);
        let cols = (bounds.x / cell_size).ceil().max(1.0) as usize;
        let rows = (bounds.y / cell_size).ceil().max(1.0) as usize;
        Self {
            cell_size,
            bounds,
            cols,
            rows,
            cells: vec![Vec::new(); cols * rows],
            len: 0,
        }
    }

    pub fn cell_size(&self) -> f32 {
        self.cell_size
    }

    pub fn bounds(&self) -> Vec2 {
        self.bounds
    }

    /// `(cols, rows)`.
    pub fn dims(&self) -> (usize, usize) {
        (self.cols, self.rows)
    }

    pub fn len(&self) -> usize {
        self.len
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// Empty every cell while keeping its allocation, so a steady-state tick
    /// performs no allocation at all.
    pub fn clear(&mut self) {
        for cell in &mut self.cells {
            cell.clear();
        }
        self.len = 0;
    }

    /// Sum of every cell's capacity. Test helper for the no-realloc guarantee.
    #[cfg(test)]
    pub(crate) fn total_cell_capacity(&self) -> usize {
        self.cells.iter().map(Vec::capacity).sum()
    }

    /// Column/row for a world position, clamped so out-of-bounds agents land
    /// in the nearest edge cell rather than being dropped.
    fn cell_of(&self, pos: Vec2) -> (usize, usize) {
        let local = pos + self.bounds / 2.0;
        let col = (local.x / self.cell_size).floor();
        let row = (local.y / self.cell_size).floor();
        let col = (col.max(0.0) as usize).min(self.cols - 1);
        let row = (row.max(0.0) as usize).min(self.rows - 1);
        (col, row)
    }

    pub fn insert(&mut self, agent: Agent) {
        let (col, row) = self.cell_of(agent.pos);
        self.cells[row * self.cols + col].push(agent);
        self.len += 1;
    }

    /// Visit every agent in the 3x3 block of cells around `pos`.
    ///
    /// Yields agents beyond `perception_radius` as well — callers must filter
    /// by actual distance. It never *misses* one, which is the property the
    /// grid-vs-naive test pins.
    pub fn for_each_candidate(&self, pos: Vec2, mut f: impl FnMut(&Agent)) {
        let (col, row) = self.cell_of(pos);
        let col_lo = col.saturating_sub(1);
        let col_hi = (col + 1).min(self.cols - 1);
        let row_lo = row.saturating_sub(1);
        let row_hi = (row + 1).min(self.rows - 1);

        for r in row_lo..=row_hi {
            for c in col_lo..=col_hi {
                for agent in &self.cells[r * self.cols + c] {
                    f(agent);
                }
            }
        }
    }
}
```

Add `pub mod spatial;` to `src/lib.rs`.

Add `rand` and `rand_chacha` as dev-dependencies are **not** needed — they are already normal dependencies in `Cargo.toml`.

- [ ] **Step 4: Run the tests to verify they pass**

Run: `cargo test --lib spatial 2>&1 | tail -20`
Expected: PASS, 8 tests, including `grid_neighbors_match_naive_neighbors_for_random_populations`.

If the property test fails, **do not weaken it.** It is detecting a real bug in `cell_of` or `for_each_candidate`.

- [ ] **Step 5: Lint and commit**

```bash
cargo fmt --all
cargo clippy --all-targets -- -D warnings
git add src/spatial.rs src/lib.rs
git commit -m "feat: add SpatialGrid with naive-oracle property test"
```

---

### Task 3: Steering maths — the four rules

**Files:**
- Create: `src/flocking.rs` (pure functions and their tests only; the Bevy system arrives in Task 6)
- Modify: `src/lib.rs` (add `pub mod flocking;`)

**Interfaces:**
- Consumes: `crate::spatial::Agent`.
- Produces:
  - `pub enum PointerMode { Attract, Repel }` — `Clone + Copy + Debug + PartialEq + Eq`
  - `pub fn separation(pos: Vec2, neighbours: &[Agent], separation_radius: f32) -> Vec2`
  - `pub fn alignment(vel: Vec2, neighbours: &[Agent]) -> Vec2`
  - `pub fn cohesion(pos: Vec2, neighbours: &[Agent]) -> Vec2`
  - `pub fn edge_steer(pos: Vec2, bounds: Vec2, margin: f32, strength: f32) -> Vec2`
  - `pub fn pointer_force(pos: Vec2, pointer: Vec2, radius: f32, strength: f32, mode: PointerMode) -> Vec2`
  - `pub fn clamp_speed(vel: Vec2, min: f32, max: f32) -> Vec2`

All return a **steering force** (an acceleration contribution), not a velocity.

- [ ] **Step 1: Write the failing tests**

Create `src/flocking.rs` with the module doc and this test module:

```rust
//! The flocking rules, as pure functions over plain data.
//!
//! Keeping these free of ECS types means each rule can be asserted in
//! isolation, which is where the actual behaviour of the simulation lives.

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::ecs::entity::Entity;
    use bevy::math::Vec2;

    fn n(index: u32, pos: Vec2, vel: Vec2) -> Agent {
        Agent { entity: Entity::from_raw_u32(index).unwrap(), pos, vel }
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

    const BOUNDS: Vec2 = Vec2::new(1000.0, 800.0);

    #[test]
    fn edge_steer_is_zero_in_the_interior() {
        assert_eq!(edge_steer(Vec2::ZERO, BOUNDS, 120.0, 400.0), Vec2::ZERO);
    }

    #[test]
    fn edge_steer_pushes_inward_near_each_wall() {
        let s = 400.0;
        let m = 120.0;
        assert!(edge_steer(Vec2::new(460.0, 0.0), BOUNDS, m, s).x < 0.0, "right wall pushes -X");
        assert!(edge_steer(Vec2::new(-460.0, 0.0), BOUNDS, m, s).x > 0.0, "left wall pushes +X");
        assert!(edge_steer(Vec2::new(0.0, 360.0), BOUNDS, m, s).y < 0.0, "top wall pushes -Y");
        assert!(edge_steer(Vec2::new(0.0, -360.0), BOUNDS, m, s).y > 0.0, "bottom wall pushes +Y");
    }

    #[test]
    fn edge_steer_grows_toward_the_wall() {
        let inner = edge_steer(Vec2::new(390.0, 0.0), BOUNDS, 120.0, 400.0);
        let outer = edge_steer(Vec2::new(495.0, 0.0), BOUNDS, 120.0, 400.0);
        assert!(outer.length() > inner.length(), "inner={inner:?} outer={outer:?}");
    }

    #[test]
    fn edge_steer_reaches_full_strength_at_the_wall() {
        let at_wall = edge_steer(Vec2::new(500.0, 0.0), BOUNDS, 120.0, 400.0);
        assert!((at_wall.x + 400.0).abs() < 1e-3, "expected -400 at the wall, got {at_wall:?}");
    }

    #[test]
    fn edge_steer_keeps_pushing_beyond_the_wall() {
        let outside = edge_steer(Vec2::new(700.0, 0.0), BOUNDS, 120.0, 400.0);
        assert!(outside.x < 0.0, "an escaped boid must still be pushed back, got {outside:?}");
    }

    #[test]
    fn pointer_attracts_toward_the_cursor() {
        let force = pointer_force(Vec2::ZERO, Vec2::new(50.0, 0.0), 200.0, 600.0, PointerMode::Attract);
        assert!(force.x > 0.0, "got {force:?}");
    }

    #[test]
    fn pointer_repels_away_from_the_cursor() {
        let force = pointer_force(Vec2::ZERO, Vec2::new(50.0, 0.0), 200.0, 600.0, PointerMode::Repel);
        assert!(force.x < 0.0, "got {force:?}");
    }

    #[test]
    fn pointer_has_no_effect_beyond_its_radius() {
        let force = pointer_force(Vec2::ZERO, Vec2::new(500.0, 0.0), 200.0, 600.0, PointerMode::Attract);
        assert_eq!(force, Vec2::ZERO);
    }

    #[test]
    fn pointer_on_top_of_the_boid_does_not_produce_nan() {
        let force = pointer_force(Vec2::ZERO, Vec2::ZERO, 200.0, 600.0, PointerMode::Repel);
        assert!(force.is_finite(), "got {force:?}");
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
        assert!((v.length() - 80.0).abs() < 1e-3, "a stalled boid must be restarted, got {v:?}");
    }
}
```

- [ ] **Step 2: Run the tests to verify they fail**

Run: `cargo test --lib flocking 2>&1 | tail -20`
Expected: FAIL — `cannot find function separation` etc.

- [ ] **Step 3: Write the implementation**

Add above the tests in `src/flocking.rs`:

```rust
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
```

Add `pub mod flocking;` to `src/lib.rs`.

- [ ] **Step 4: Run the tests to verify they pass**

Run: `cargo test --lib flocking 2>&1 | tail -20`
Expected: PASS, 23 tests.

- [ ] **Step 5: Lint and commit**

```bash
cargo fmt --all
cargo clippy --all-targets -- -D warnings
git add src/flocking.rs src/lib.rs
git commit -m "feat: add pure steering rules for separation, alignment, cohesion, edges and pointer"
```

---

### Task 4: CLI

**Files:**
- Create: `src/cli.rs`
- Modify: `src/lib.rs` (add the gated `pub mod cli;`)

**Interfaces:**
- Consumes: `crate::config::{SimConfig, DEFAULT_SEED}`.
- Produces: `pub struct Cli` (a `clap::Parser`), `pub fn parse() -> SimConfig`, `impl From<Cli> for SimConfig`.

The whole module is `#[cfg(not(target_family = "wasm"))]` — a browser has no `argv`.

- [ ] **Step 1: Write the failing tests**

Create `src/cli.rs` with the module doc and this test module:

```rust
//! Native command-line front end.
//!
//! Gated off wasm: a browser has no `argv`. A future wasm entry point builds
//! the same [`SimConfig`] from `URLSearchParams`, and nothing else changes.

#[cfg(test)]
mod tests {
    use super::*;
    use clap::CommandFactory;

    #[test]
    fn cli_definition_is_valid() {
        Cli::command().debug_assert();
    }

    #[test]
    fn no_arguments_yields_the_defaults() {
        let cli = Cli::parse_from(["boid-flocking-v2"]);
        assert_eq!(SimConfig::from(cli), SimConfig::default());
    }

    #[test]
    fn boids_flag_overrides_the_default() {
        let cli = Cli::parse_from(["boid-flocking-v2", "--boids", "42"]);
        assert_eq!(SimConfig::from(cli).boids, 42);
    }

    #[test]
    fn float_flags_parse() {
        let cli = Cli::parse_from([
            "boid-flocking-v2",
            "--max-speed", "111.5",
            "--perception-radius", "33.25",
            "--cohesion-weight", "0.25",
        ]);
        let cfg = SimConfig::from(cli);
        assert_eq!(cfg.max_speed, 111.5);
        assert_eq!(cfg.perception_radius, 33.25);
        assert_eq!(cfg.cohesion_weight, 0.25);
    }

    #[test]
    fn seed_flag_is_used_verbatim() {
        let cli = Cli::parse_from(["boid-flocking-v2", "--seed", "7"]);
        assert_eq!(SimConfig::from(cli).seed, 7);
    }

    #[test]
    fn omitting_seed_yields_a_seed() {
        // Native builds derive one from the clock; the only guarantee under
        // test is that some seed is chosen without panicking.
        let cli = Cli::parse_from(["boid-flocking-v2"]);
        let _ = SimConfig::from(cli).seed;
    }

    #[test]
    fn background_accepts_hex_with_and_without_hash() {
        for arg in ["#ff8800", "ff8800", "0xff8800"] {
            let cli = Cli::parse_from(["boid-flocking-v2", "--background", arg]);
            assert_eq!(SimConfig::from(cli).background, 0xff_88_00, "failed for {arg}");
        }
    }

    #[test]
    fn background_rejects_nonsense() {
        assert!(Cli::try_parse_from(["boid-flocking-v2", "--background", "chartreuse"]).is_err());
    }

    #[test]
    fn vsync_can_be_disabled() {
        let cli = Cli::parse_from(["boid-flocking-v2", "--vsync", "false"]);
        assert!(!SimConfig::from(cli).vsync);
    }

    #[test]
    fn unknown_flag_is_an_error() {
        assert!(Cli::try_parse_from(["boid-flocking-v2", "--nonsense"]).is_err());
    }

    #[test]
    fn help_lists_every_tunable() {
        let help = Cli::command().render_long_help().to_string();
        for flag in [
            "--boids", "--width", "--height", "--max-speed", "--min-speed",
            "--max-force", "--perception-radius", "--separation-radius",
            "--separation-weight", "--alignment-weight", "--cohesion-weight",
            "--edge-margin", "--edge-turn-strength", "--pointer-radius",
            "--pointer-strength", "--tick-hz", "--boid-size", "--palette-steps",
            "--background", "--seed", "--vsync",
        ] {
            assert!(help.contains(flag), "help is missing {flag}");
        }
    }
}
```

- [ ] **Step 2: Run the tests to verify they fail**

Run: `cargo test --lib cli 2>&1 | tail -20`
Expected: FAIL — `cannot find struct Cli`.

- [ ] **Step 3: Write the implementation**

Add above the tests in `src/cli.rs`:

```rust
use clap::Parser;

use crate::config::{DEFAULT_SEED, SimConfig};

/// A 2D boids flocking simulation.
///
/// Every value has a default; pass only what you want to change.
#[derive(Parser, Debug, Clone)]
#[command(name = "boid-flocking-v2", version, about, long_about = None)]
pub struct Cli {
    /// Number of boids to simulate.
    #[arg(long, default_value_t = SimConfig::default().boids)]
    pub boids: usize,

    /// Window width in pixels.
    #[arg(long, default_value_t = SimConfig::default().width)]
    pub width: f32,

    /// Window height in pixels.
    #[arg(long, default_value_t = SimConfig::default().height)]
    pub height: f32,

    /// Maximum speed, world units per second.
    #[arg(long, default_value_t = SimConfig::default().max_speed)]
    pub max_speed: f32,

    /// Minimum speed, world units per second. Boids never stop.
    #[arg(long, default_value_t = SimConfig::default().min_speed)]
    pub min_speed: f32,

    /// Maximum steering force per tick, world units per second squared.
    #[arg(long, default_value_t = SimConfig::default().max_force)]
    pub max_force: f32,

    /// Neighbours within this distance influence a boid.
    #[arg(long, default_value_t = SimConfig::default().perception_radius)]
    pub perception_radius: f32,

    /// Neighbours within this distance are actively avoided.
    #[arg(long, default_value_t = SimConfig::default().separation_radius)]
    pub separation_radius: f32,

    /// Weight of the separation rule.
    #[arg(long, default_value_t = SimConfig::default().separation_weight)]
    pub separation_weight: f32,

    /// Weight of the alignment rule.
    #[arg(long, default_value_t = SimConfig::default().alignment_weight)]
    pub alignment_weight: f32,

    /// Weight of the cohesion rule.
    #[arg(long, default_value_t = SimConfig::default().cohesion_weight)]
    pub cohesion_weight: f32,

    /// Width of the band along each edge in which boids turn back.
    #[arg(long, default_value_t = SimConfig::default().edge_margin)]
    pub edge_margin: f32,

    /// Turn-back force at the wall.
    #[arg(long, default_value_t = SimConfig::default().edge_turn_strength)]
    pub edge_turn_strength: f32,

    /// Radius of the mouse pointer's influence.
    #[arg(long, default_value_t = SimConfig::default().pointer_radius)]
    pub pointer_radius: f32,

    /// Strength of the mouse pointer's attract/repel force.
    #[arg(long, default_value_t = SimConfig::default().pointer_strength)]
    pub pointer_strength: f32,

    /// Fixed simulation rate in Hertz.
    #[arg(long, default_value_t = SimConfig::default().tick_hz)]
    pub tick_hz: f64,

    /// Height of a boid's triangle in world units.
    #[arg(long, default_value_t = SimConfig::default().boid_size)]
    pub boid_size: f32,

    /// Number of discrete colours in the speed ramp.
    #[arg(long, default_value_t = SimConfig::default().palette_steps)]
    pub palette_steps: usize,

    /// Background colour as RRGGBB hex; `#` and `0x` prefixes are accepted.
    #[arg(long, default_value = "#0b0e14", value_parser = parse_hex_colour)]
    pub background: u32,

    /// RNG seed. The same seed always produces the same simulation.
    #[arg(long)]
    pub seed: Option<u64>,

    /// Cap the frame rate to the display refresh rate.
    #[arg(long, default_value_t = SimConfig::default().vsync, action = clap::ArgAction::Set)]
    pub vsync: bool,
}

fn parse_hex_colour(raw: &str) -> Result<u32, String> {
    let cleaned = raw
        .strip_prefix('#')
        .or_else(|| raw.strip_prefix("0x"))
        .or_else(|| raw.strip_prefix("0X"))
        .unwrap_or(raw);
    if cleaned.len() != 6 {
        return Err(format!("expected 6 hex digits (RRGGBB), got `{raw}`"));
    }
    u32::from_str_radix(cleaned, 16).map_err(|_| format!("`{raw}` is not valid RRGGBB hex"))
}

/// Pick a seed when the user did not supply one.
///
/// Uses the wall clock natively. A wasm build never reaches this module, so
/// the fixed [`DEFAULT_SEED`] fallback only applies if the clock is unavailable.
fn entropy_seed() -> u64 {
    use std::time::{SystemTime, UNIX_EPOCH};
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(DEFAULT_SEED)
}

impl From<Cli> for SimConfig {
    fn from(cli: Cli) -> Self {
        Self {
            boids: cli.boids,
            width: cli.width,
            height: cli.height,
            max_speed: cli.max_speed,
            min_speed: cli.min_speed,
            max_force: cli.max_force,
            perception_radius: cli.perception_radius,
            separation_radius: cli.separation_radius,
            separation_weight: cli.separation_weight,
            alignment_weight: cli.alignment_weight,
            cohesion_weight: cli.cohesion_weight,
            edge_margin: cli.edge_margin,
            edge_turn_strength: cli.edge_turn_strength,
            pointer_radius: cli.pointer_radius,
            pointer_strength: cli.pointer_strength,
            tick_hz: cli.tick_hz,
            boid_size: cli.boid_size,
            palette_steps: cli.palette_steps,
            background: cli.background,
            seed: cli.seed.unwrap_or_else(entropy_seed),
            vsync: cli.vsync,
        }
    }
}

/// Parse the process arguments into a [`SimConfig`].
pub fn parse() -> SimConfig {
    SimConfig::from(Cli::parse())
}
```

**Careful:** `no_arguments_yields_the_defaults` compares against `SimConfig::default()`, whose `seed` is `DEFAULT_SEED`, but `From<Cli>` substitutes `entropy_seed()`. Make that test pass by comparing everything *except* the seed — replace the assertion body with:

```rust
        let cfg = SimConfig::from(cli);
        let expected = SimConfig { seed: cfg.seed, ..SimConfig::default() };
        assert_eq!(cfg, expected);
```

Add to `src/lib.rs`:

```rust
#[cfg(not(target_family = "wasm"))]
pub mod cli;
```

- [ ] **Step 4: Run the tests to verify they pass**

Run: `cargo test --lib cli 2>&1 | tail -20`
Expected: PASS, 11 tests.

Also run: `cargo run -- --help` and confirm the flag list renders.

- [ ] **Step 5: Lint and commit**

```bash
cargo fmt --all
cargo clippy --all-targets -- -D warnings
git add src/cli.rs src/lib.rs
git commit -m "feat: add clap CLI covering every tunable"
```

---

### Task 5: Boid components, world resources and spawning

**Files:**
- Create: `src/boid.rs`
- Modify: `src/lib.rs` (add `pub mod boid;`)

**Interfaces:**
- Consumes: `crate::config::SimConfig`, `crate::spatial::SpatialGrid`, `crate::flocking::PointerMode`.
- Produces:
  - Components: `Boid`, `Velocity(pub Vec2)`, `PaletteIndex(pub usize)`
  - Resources: `Grid(pub SpatialGrid)`, `WorldBounds(pub Vec2)`, `SimPaused(pub bool)`, `StepOnce(pub bool)`, `DebugOverlay(pub bool)`, `SimRng(pub ChaCha8Rng)`, `Pointer { pub world_pos: Option<Vec2>, pub mode: Option<PointerMode> }`
  - `pub fn spawn_boids(commands, config, bounds, rng)` — a Bevy startup system
  - `pub fn integrate_positions(...)` — an `Update` system
  - `pub(crate) fn plugin(app: &mut App)`

`Grid` has **no `Default`** — a `SpatialGrid` needs bounds and a radius, so it is `insert_resource`d at startup, never `init_resource`d.

- [ ] **Step 1: Write the failing tests**

Create `src/boid.rs` with the module doc and this test module:

```rust
//! Boid components, the world-state resources they depend on, spawning, and
//! per-frame position integration.

#[cfg(test)]
mod tests {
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
        let mut app = test_app(SimConfig { boids: 37, ..Default::default() });
        let count = app.world_mut().query::<&Boid>().iter(app.world()).count();
        assert_eq!(count, 37);
    }

    #[test]
    fn every_boid_starts_inside_the_world_bounds() {
        let mut app = test_app(SimConfig { boids: 200, ..Default::default() });
        let bounds = app.world().resource::<WorldBounds>().0;
        let half = bounds / 2.0;
        let mut query = app.world_mut().query::<(&Transform, &Boid)>();
        for (transform, _) in query.iter(app.world()) {
            let p = transform.translation.truncate();
            assert!(p.x.abs() <= half.x && p.y.abs() <= half.y, "{p:?} outside {bounds:?}");
        }
    }

    #[test]
    fn every_boid_starts_within_the_speed_range() {
        let config = SimConfig { boids: 200, ..Default::default() };
        let (min, max) = (config.min_speed, config.max_speed);
        let mut app = test_app(config);
        let mut query = app.world_mut().query::<&Velocity>();
        for velocity in query.iter(app.world()) {
            let speed = velocity.0.length();
            assert!(speed >= min - 1e-3 && speed <= max + 1e-3, "speed {speed} outside [{min}, {max}]");
        }
    }

    #[test]
    fn the_same_seed_spawns_the_same_boids() {
        let config = SimConfig { boids: 50, seed: 99, ..Default::default() };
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
    fn different_seeds_spawn_different_boids() {
        let mut a = test_app(SimConfig { boids: 50, seed: 1, ..Default::default() });
        let mut b = test_app(SimConfig { boids: 50, seed: 2, ..Default::default() });
        let first = |app: &mut App| -> Vec<[f32; 2]> {
            let mut query = app.world_mut().query::<(&Transform, &Boid)>();
            query.iter(app.world()).map(|(t, _)| [t.translation.x, t.translation.y]).collect()
        };
        assert_ne!(first(&mut a), first(&mut b));
    }

    #[test]
    fn integration_moves_a_boid_along_its_velocity() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .insert_resource(WorldBounds(Vec2::new(1000.0, 1000.0)))
            .add_systems(Update, integrate_positions);
        let id = app
            .world_mut()
            .spawn((Boid, Velocity(Vec2::new(100.0, 0.0)), Transform::default()))
            .id();

        // Drive one frame with a known delta rather than trusting the clock.
        app.world_mut()
            .resource_mut::<Time<Virtual>>()
            .advance_by(Duration::from_secs_f32(0.5));
        app.update();

        let moved = app.world().get::<Transform>(id).unwrap().translation.x;
        assert!(moved > 0.0, "boid did not move: x = {moved}");
    }

    #[test]
    fn integration_clamps_a_boid_to_the_world_bounds() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .insert_resource(WorldBounds(Vec2::new(100.0, 100.0)))
            .add_systems(Update, integrate_positions);
        let id = app
            .world_mut()
            .spawn((Boid, Velocity(Vec2::new(100_000.0, 0.0)), Transform::default()))
            .id();

        app.world_mut()
            .resource_mut::<Time<Virtual>>()
            .advance_by(Duration::from_secs_f32(1.0));
        app.update();

        let x = app.world().get::<Transform>(id).unwrap().translation.x;
        assert!(x <= 50.0 + 1e-3, "boid escaped the bounds: x = {x}");
    }
}
```

- [ ] **Step 2: Run the tests to verify they fail**

Run: `cargo test --lib boid 2>&1 | tail -20`
Expected: FAIL — unresolved imports / `cannot find struct Boid`.

- [ ] **Step 3: Write the implementation**

Add above the tests in `src/boid.rs`:

```rust
use core::time::Duration;

use bevy::prelude::*;
use rand::{Rng, SeedableRng};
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
/// A resource rather than a constant so window resizing works, and so a future
/// wasm build can drive it from the canvas size with no other change.
#[derive(Resource, Debug, Default, Clone, Copy)]
pub struct WorldBounds(pub Vec2);

#[derive(Resource, Debug, Default)]
pub struct SimPaused(pub bool);

/// Set for exactly one tick when the user single-steps a paused simulation.
#[derive(Resource, Debug, Default)]
pub struct StepOnce(pub bool);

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
        let heading = rng.0.random_range(0.0_f32..core::f32::consts::TAU);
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

pub(crate) fn plugin(app: &mut App) {
    app.init_resource::<SimPaused>()
        .init_resource::<StepOnce>()
        .init_resource::<DebugOverlay>()
        .init_resource::<Pointer>()
        .add_systems(Startup, spawn_boids);
}

/// Silence an unused-import warning in builds where no test uses `Duration`.
#[cfg(test)]
const _: Option<Duration> = None;
```

Remove the `use core::time::Duration;` line and the `const _` hack if `Duration` ends up unused outside tests; instead put `use core::time::Duration;` inside the `mod tests` block. Prefer that — it is cleaner. The tests also need `use bevy::prelude::*;` and `use rand::SeedableRng;` via `use super::*;` plus explicit `use core::time::Duration;`.

Add `pub mod boid;` to `src/lib.rs`.

- [ ] **Step 4: Run the tests to verify they pass**

Run: `cargo test --lib boid 2>&1 | tail -20`
Expected: PASS, 7 tests.

If `Time<Virtual>::advance_by` does not exist, check `bevy_time/src/virt.rs` for the real name and record it in `docs/bevy-learnings.md`.

- [ ] **Step 5: Lint and commit**

```bash
cargo fmt --all
cargo clippy --all-targets -- -D warnings
git add src/boid.rs src/lib.rs docs/bevy-learnings.md
git commit -m "feat: add boid components, world resources, spawning and integration"
```

---

### Task 6: The steering system and fixed-timestep wiring

**Files:**
- Modify: `src/flocking.rs` (append the ECS layer below the pure functions, above `mod tests`)
- Modify: `src/lib.rs`

**Interfaces:**
- Consumes: everything from Tasks 1-5.
- Produces:
  - `pub enum SimSet { BuildGrid, Steer }` — derives `SystemSet, Debug, Clone, PartialEq, Eq, Hash`
  - `pub fn build_grid(...)`, `pub fn steer_boids(...)`
  - `pub fn simulation_should_run(paused: Res<SimPaused>, step: Res<StepOnce>) -> bool`
  - `pub(crate) fn plugin(app: &mut App)`

**Test-driving decision (important):** `steer_boids` takes `Res<Time<Fixed>>` and uses `time.timestep().as_secs_f32()`, **not** `Res<Time>` and `delta_secs()`. `timestep()` is well-defined the moment the resource exists, so a test can call `world.run_schedule(FixedUpdate)` N times and get exactly N deterministic ticks with no wall-clock involvement. With `Res<Time>` the delta would be whatever the generic clock happened to hold.

- [ ] **Step 1: Write the failing tests**

Append these to the existing `mod tests` in `src/flocking.rs`:

```rust
    use crate::boid::{Boid, Grid, SimPaused, StepOnce, Velocity, WorldBounds};
    use crate::config::SimConfig;
    use crate::spatial::SpatialGrid;
    use bevy::prelude::*;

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
            app.world_mut()
                .spawn((Boid, Velocity(Vec2::X * 100.0),
                        Transform::from_xyz(i as f32 * 10.0, 0.0, 0.0)));
        }
        tick(&mut app, 1);
        assert_eq!(app.world().resource::<Grid>().0.len(), 10);
    }

    #[test]
    fn build_grid_does_not_accumulate_across_ticks() {
        let mut app = sim_app(SimConfig::default());
        app.world_mut().spawn((Boid, Velocity(Vec2::X * 100.0), Transform::default()));
        tick(&mut app, 5);
        assert_eq!(
            app.world().resource::<Grid>().0.len(),
            1,
            "the grid must be cleared each tick, not appended to"
        );
    }

    #[test]
    fn steering_changes_velocity() {
        let mut app = sim_app(SimConfig::default());
        let a = app.world_mut()
            .spawn((Boid, Velocity(Vec2::new(100.0, 0.0)), Transform::from_xyz(0.0, 0.0, 0.0)))
            .id();
        app.world_mut()
            .spawn((Boid, Velocity(Vec2::new(0.0, 100.0)), Transform::from_xyz(10.0, 0.0, 0.0)));

        let before = app.world().get::<Velocity>(a).unwrap().0;
        tick(&mut app, 1);
        let after = app.world().get::<Velocity>(a).unwrap().0;
        assert_ne!(before, after, "a boid with a neighbour should be steered");
    }

    #[test]
    fn steering_respects_the_speed_clamp() {
        let config = SimConfig { boids: 0, ..Default::default() };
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
        let id = app.world_mut()
            .spawn((Boid, Velocity(Vec2::new(100.0, 0.0)), Transform::default()))
            .id();
        tick(&mut app, 60);
        let v = app.world().get::<Velocity>(id).unwrap().0;
        assert!(v.is_finite(), "velocity became {v:?}");
    }

    #[test]
    fn pausing_stops_the_simulation() {
        let mut app = sim_app(SimConfig::default());
        let id = app.world_mut()
            .spawn((Boid, Velocity(Vec2::new(100.0, 0.0)), Transform::from_xyz(0.0, 0.0, 0.0)))
            .id();
        app.world_mut().spawn((Boid, Velocity(Vec2::Y * 100.0), Transform::from_xyz(10.0, 0.0, 0.0)));
        app.world_mut().resource_mut::<SimPaused>().0 = true;

        let before = app.world().get::<Velocity>(id).unwrap().0;
        tick(&mut app, 10);
        assert_eq!(app.world().get::<Velocity>(id).unwrap().0, before);
    }

    #[test]
    fn single_step_advances_exactly_one_tick_then_re_pauses() {
        let mut app = sim_app(SimConfig::default());
        let id = app.world_mut()
            .spawn((Boid, Velocity(Vec2::new(100.0, 0.0)), Transform::from_xyz(0.0, 0.0, 0.0)))
            .id();
        app.world_mut().spawn((Boid, Velocity(Vec2::Y * 100.0), Transform::from_xyz(10.0, 0.0, 0.0)));
        app.world_mut().resource_mut::<SimPaused>().0 = true;
        app.world_mut().resource_mut::<StepOnce>().0 = true;

        tick(&mut app, 1);
        let after_step = app.world().get::<Velocity>(id).unwrap().0;
        assert!(!app.world().resource::<StepOnce>().0, "StepOnce must consume itself");

        tick(&mut app, 5);
        assert_eq!(
            app.world().get::<Velocity>(id).unwrap().0,
            after_step,
            "the simulation must be paused again after a single step"
        );
    }
```

- [ ] **Step 2: Run the tests to verify they fail**

Run: `cargo test --lib flocking 2>&1 | tail -20`
Expected: FAIL — `cannot find function build_grid` / `plugin`.

- [ ] **Step 3: Write the implementation**

Insert between the pure functions and `mod tests` in `src/flocking.rs`:

```rust
use bevy::prelude::*;

use crate::boid::{Boid, Grid, Pointer, SimPaused, StepOnce, Velocity, WorldBounds};
use crate::config::SimConfig;

/// Ordering for the fixed-rate simulation stages.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub enum SimSet {
    BuildGrid,
    Steer,
}

/// True when the simulation should advance: running, or single-stepping.
///
/// Consumes the single-step request, so one press yields exactly one tick.
pub fn simulation_should_run(paused: Res<SimPaused>, mut step: ResMut<StepOnce>) -> bool {
    if !paused.0 {
        return true;
    }
    if step.0 {
        step.0 = false;
        return true;
    }
    false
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
                if candidate.entity != entity && pos.distance_squared(candidate.pos) <= perception_sq
                {
                    neighbours.push(*candidate);
                }
            });

            let mut acceleration = separation(pos, &neighbours, config.separation_radius)
                * config.separation_weight
                + alignment(velocity.0, &neighbours) * config.alignment_weight
                + cohesion(pos, &neighbours) * config.cohesion_weight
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

pub(crate) fn plugin(app: &mut App) {
    app.configure_sets(
        FixedUpdate,
        (SimSet::BuildGrid, SimSet::Steer)
            .chain()
            .run_if(simulation_should_run),
    )
    .add_systems(
        FixedUpdate,
        (
            build_grid.in_set(SimSet::BuildGrid),
            steer_boids.in_set(SimSet::Steer),
        ),
    );
}
```

Extend the existing `use` block at the top of the file to include
`use crate::spatial::{Agent, SpatialGrid};`.

**Note on the per-boid `Vec<Agent>` allocation:** it is the simple correct
version. If profiling at `--boids 5000` shows it dominating, the fix is a
thread-local reusable buffer — but do not pre-optimise it here, and do not
change the observable behaviour.

- [ ] **Step 4: Run the tests to verify they pass**

Run: `cargo test --lib flocking 2>&1 | tail -20`
Expected: PASS, 30 tests (23 pure + 7 system).

- [ ] **Step 5: Lint and commit**

```bash
cargo fmt --all
cargo clippy --all-targets -- -D warnings
git add src/flocking.rs src/lib.rs docs/bevy-learnings.md
git commit -m "feat: add fixed-timestep grid build and parallel steering systems"
```

---

### Task 7: Rendering — triangle mesh, speed-mapped palette, heading

**Files:**
- Create: `src/render.rs`
- Modify: `src/lib.rs` (add `pub mod render;`)

**Interfaces:**
- Consumes: `SimConfig`, `Boid`, `Velocity`, `PaletteIndex`.
- Produces:
  - `pub struct BoidAssets { pub mesh: Handle<Mesh>, pub palette: Vec<Handle<ColorMaterial>> }` — a `Resource`
  - `pub fn speed_bucket(speed: f32, min: f32, max: f32, steps: usize) -> usize` — pure, unit-tested
  - `pub fn setup_boid_assets(...)`, `pub fn attach_boid_visuals(...)`, `pub fn orient_to_heading(...)`, `pub fn recolour_by_speed(...)`
  - `pub(crate) fn plugin(app: &mut App)`

- [ ] **Step 1: Write the failing tests**

Create `src/render.rs` with the module doc and this test module:

```rust
//! Procedural visuals: one shared triangle mesh, a small palette of shared
//! materials, and the two per-frame systems that point boids along their
//! heading and colour them by speed.
//!
//! No asset files anywhere — everything is built at startup, so the eventual
//! wasm bundle is code only with no `AssetServer` round-trip in the browser.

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
        assert!((6..=9).contains(&bucket), "expected a middle bucket, got {bucket}");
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
        assert!(app.world().get::<Transform>(id).unwrap().rotation.is_finite());
    }
}
```

- [ ] **Step 2: Run the tests to verify they fail**

Run: `cargo test --lib render 2>&1 | tail -20`
Expected: FAIL — `cannot find function speed_bucket`.

- [ ] **Step 3: Write the implementation**

Add above the tests in `src/render.rs`:

```rust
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
/// takes the end colour instead of flipping to the opposite end.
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
            let t = if steps == 1 { 0.0 } else { i as f32 / (steps - 1) as f32 };
            // 210 degrees (cool blue) through to 25 degrees (warm orange).
            let hue = 210.0 + t * (25.0 - 210.0);
            materials.add(ColorMaterial::from_color(Color::hsl(hue, 0.85, 0.62)))
        })
        .collect();

    commands.insert_resource(BoidAssets { mesh, palette });
}

/// Give every newly spawned boid the shared mesh and its starting material.
pub fn attach_boid_visuals(
    mut commands: Commands,
    assets: Res<BoidAssets>,
    config: Res<SimConfig>,
    new_boids: Query<(Entity, &Velocity), (With<Boid>, Without<Mesh2d>)>,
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
/// frame would mark every boid changed every frame and defeat change detection
/// in render extraction.
pub fn recolour_by_speed(
    assets: Res<BoidAssets>,
    config: Res<SimConfig>,
    mut boids: Query<(&Velocity, &mut PaletteIndex, &mut MeshMaterial2d<ColorMaterial>), With<Boid>>,
) {
    let steps = assets.palette.len();
    for (velocity, mut index, mut material) in &mut boids {
        let bucket = speed_bucket(velocity.0.length(), config.min_speed, config.max_speed, steps);
        if bucket != index.0 {
            index.0 = bucket;
            material.0 = assets.palette[bucket].clone();
        }
    }
}

pub(crate) fn plugin(app: &mut App) {
    app.add_systems(Startup, setup_boid_assets)
        .add_systems(Update, (attach_boid_visuals, orient_to_heading, recolour_by_speed));
}
```

Add `pub mod render;` to `src/lib.rs`.

Note the two `Startup` systems across modules: `spawn_boids` (Task 5) and
`setup_boid_assets` must both have run before `attach_boid_visuals` can do
anything. `attach_boid_visuals` runs in `Update` and filters on
`Without<Mesh2d>`, so ordering between the two `Startup` systems does not
matter — it picks the boids up on the first frame regardless. Do not add an
ordering constraint that is not needed.

- [ ] **Step 4: Run the tests to verify they pass**

Run: `cargo test --lib render 2>&1 | tail -20`
Expected: PASS, 9 tests.

- [ ] **Step 5: Lint and commit**

```bash
cargo fmt --all
cargo clippy --all-targets -- -D warnings
git add src/render.rs src/lib.rs docs/bevy-learnings.md
git commit -m "feat: add procedural triangle mesh, speed-mapped palette and heading"
```

---

### Task 8: Input and the debug overlay

**Files:**
- Create: `src/input.rs`, `src/debug.rs`
- Modify: `src/lib.rs`

**Interfaces:**
- Consumes: `SimConfig`, `Pointer`, `SimPaused`, `StepOnce`, `DebugOverlay`, `WorldBounds`, `Grid`, `Boid`, `Velocity`.
- Produces:
  - `pub enum FrameSet { Input, Integrate, Present }`
  - `input`: `pub fn sync_world_bounds(...)`, `pub fn track_pointer(...)`, `pub fn handle_keyboard(...)`, `pub(crate) fn plugin(app: &mut App)`
  - `debug`: `pub fn draw_debug_overlay(...)`, `pub(crate) fn plugin(app: &mut App)`

- [ ] **Step 1: Write the failing tests**

Create `src/input.rs` with the module doc and this test module:

```rust
//! Mouse and keyboard handling, plus the per-frame sync of the simulation
//! extent from the window.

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

    fn press(app: &mut App, key: KeyCode) {
        app.world_mut().resource_mut::<ButtonInput<KeyCode>>().press(key);
        app.update();
        app.world_mut().resource_mut::<ButtonInput<KeyCode>>().clear();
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
```

- [ ] **Step 2: Run the tests to verify they fail**

Run: `cargo test --lib input 2>&1 | tail -20`
Expected: FAIL — `cannot find function handle_keyboard`.

- [ ] **Step 3: Write the implementation**

Add above the tests in `src/input.rs`:

```rust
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

pub(crate) fn plugin(app: &mut App) {
    app.add_systems(
        Update,
        (sync_world_bounds, track_pointer, handle_keyboard).in_set(FrameSet::Input),
    );
}
```

Create `src/debug.rs`:

```rust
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

pub(crate) fn plugin(app: &mut App) {
    app.add_systems(Update, draw_debug_overlay.in_set(FrameSet::Present));
}
```

Add `pub mod debug;` and `pub mod input;` to `src/lib.rs`.

- [ ] **Step 4: Run the tests to verify they pass**

Run: `cargo test --lib input 2>&1 | tail -20`
Expected: PASS, 4 tests.

Then: `cargo build --all-targets` — `debug.rs` has no tests, so a clean compile is its gate.

- [ ] **Step 5: Lint and commit**

```bash
cargo fmt --all
cargo clippy --all-targets -- -D warnings
git add src/input.rs src/debug.rs src/lib.rs docs/bevy-learnings.md
git commit -m "feat: add pointer, keyboard and gizmo debug overlay"
```

---

### Task 9: Assemble the app — `SimulationPlugin`, `run()`, `main.rs`

**Files:**
- Modify: `src/lib.rs` (full contents below)
- Modify: `src/main.rs` (full contents below)

**Interfaces:**
- Consumes: every module's `plugin` function.
- Produces: `pub struct SimulationPlugin`, `pub fn run(config: SimConfig)`.

`SimulationPlugin` adds **only** simulation logic — no `DefaultPlugins`, no window, no camera. That is what lets `tests/simulation.rs` pair it with `MinimalPlugins`. Window, camera and clear colour are set up by `run()`.

- [ ] **Step 1: Write the failing test**

Create `tests/simulation.rs`:

```rust
//! Headless integration tests: no window, no GPU, safe in CI.

use bevy::prelude::*;
use boid_flocking_v2::boid::{Boid, Velocity, WorldBounds};
use boid_flocking_v2::config::SimConfig;
use boid_flocking_v2::SimulationPlugin;

fn headless(config: SimConfig) -> App {
    let mut app = App::new();
    app.add_plugins(MinimalPlugins)
        .add_plugins(SimulationPlugin::new(config));
    app.update(); // run Startup
    app
}

fn tick(app: &mut App, times: usize) {
    for _ in 0..times {
        app.world_mut().run_schedule(FixedUpdate);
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
    let mut app = headless(SimConfig { boids: 120, seed: 7, ..Default::default() });
    let count = app.world_mut().query::<&Boid>().iter(app.world()).count();
    assert_eq!(count, 120);
}

#[test]
fn no_position_or_velocity_becomes_nan_after_a_long_run() {
    let mut app = headless(SimConfig { boids: 300, seed: 11, ..Default::default() });
    tick(&mut app, 600);

    let mut query = app.world_mut().query_filtered::<(&Transform, &Velocity), With<Boid>>();
    for (transform, velocity) in query.iter(app.world()) {
        assert!(transform.translation.is_finite(), "position {:?}", transform.translation);
        assert!(velocity.0.is_finite(), "velocity {:?}", velocity.0);
    }
}

#[test]
fn every_boid_stays_within_the_world_bounds() {
    let mut app = headless(SimConfig { boids: 300, seed: 13, ..Default::default() });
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
    let config = SimConfig { boids: 300, seed: 17, ..Default::default() };
    let (min, max) = (config.min_speed, config.max_speed);
    let mut app = headless(config);
    tick(&mut app, 600);

    let mut query = app.world_mut().query_filtered::<&Velocity, With<Boid>>();
    for velocity in query.iter(app.world()) {
        let speed = velocity.0.length();
        assert!(speed >= min - 1e-2 && speed <= max + 1e-2, "speed {speed} outside [{min}, {max}]");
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
    let config = SimConfig { boids: 150, seed: 23, ..Default::default() };
    let snapshot = |app: &mut App| -> Vec<[f32; 4]> {
        let mut query = app.world_mut().query_filtered::<(&Transform, &Velocity), With<Boid>>();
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
    let mut a = headless(SimConfig { boids: 150, seed: 1, ..Default::default() });
    let mut b = headless(SimConfig { boids: 150, seed: 2, ..Default::default() });
    tick(&mut a, 120);
    tick(&mut b, 120);

    let snapshot = |app: &mut App| -> Vec<[f32; 2]> {
        let mut query = app.world_mut().query_filtered::<&Transform, With<Boid>>();
        query.iter(app.world()).map(|t| [t.translation.x, t.translation.y]).collect()
    };
    assert_ne!(snapshot(&mut a), snapshot(&mut b));
}
```

- [ ] **Step 2: Run the tests to verify they fail**

Run: `cargo test --test simulation 2>&1 | tail -20`
Expected: FAIL — `cannot find SimulationPlugin`.

- [ ] **Step 3: Write the implementation**

Replace `src/lib.rs` entirely:

```rust
//! A 2D boids flocking simulation built with Bevy.
//!
//! The crate is a library so integration tests can build a headless `App`;
//! [`main`](../main/index.html) is a thin wrapper that parses the CLI and calls
//! [`run`].
//!
//! # Layering
//!
//! [`SimulationPlugin`] contains only simulation logic — no window, no camera,
//! no renderer. That is what lets `tests/simulation.rs` pair it with
//! `MinimalPlugins` and run headlessly. [`run`] adds `DefaultPlugins`, the
//! camera and the clear colour on top.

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
            .insert_resource(Grid(SpatialGrid::new(bounds, self.config.perception_radius)))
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
        crate::render::plugin(app);
        crate::input::plugin(app);
        crate::debug::plugin(app);
    }
}

/// Build and run the windowed application.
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
    let resolution = (config.width, config.height);

    App::new()
        .add_plugins(DefaultPlugins.set(WindowPlugin {
            primary_window: Some(Window {
                title: "Boids".to_owned(),
                resolution: resolution.into(),
                present_mode,
                ..default()
            }),
            ..default()
        }))
        .insert_resource(ClearColor(clear))
        .add_plugins(SimulationPlugin::new(config))
        .add_systems(Startup, spawn_camera)
        .run();
}

fn spawn_camera(mut commands: Commands) {
    commands.spawn(Camera2d);
}
```

Note: `render::plugin` adds systems to `Update` without a `FrameSet`. Change
`render::plugin` (Task 7) so its three `Update` systems are
`.in_set(FrameSet::Present)`, importing `crate::input::FrameSet`. Do this as
part of this task.

Replace `src/main.rs` entirely:

```rust
//! Thin entry point: parse, validate, run.

fn main() {
    let config = boid_flocking_v2::cli::parse();

    if let Err(error) = config.validate() {
        eprintln!("error: {error}");
        std::process::exit(2);
    }

    println!("seed: {}", config.seed);
    boid_flocking_v2::run(config);
}
```

If the crate name does not resolve as `boid_flocking_v2`, check the `name`
field in `Cargo.toml` — hyphens become underscores.

- [ ] **Step 4: Run the tests to verify they pass**

Run: `cargo test 2>&1 | tail -30`
Expected: every unit test plus 7 integration tests PASS.

If `headings_converge_over_time` fails, that is real signal about the tuning
constants, not a reason to loosen the threshold. Investigate the weights first;
only adjust the test if you can explain why the current behaviour is correct.

- [ ] **Step 5: Verify the real application runs**

```bash
cargo build --release
timeout 10 cargo run --release -- --boids 200 || true
```

A window should open. If you are headless, `cargo build --release` succeeding is
the gate; note in the task report that visual confirmation is outstanding.

- [ ] **Step 6: Lint and commit**

```bash
cargo fmt --all
cargo clippy --all-targets -- -D warnings
git add src/ tests/ docs/bevy-learnings.md
git commit -m "feat: assemble SimulationPlugin, windowed run and headless integration tests"
```

---

### Task 10: Project documentation

**Files:**
- Modify: `README.md`
- Create: `CLAUDE.md`

**Interfaces:**
- Consumes: the finished application.
- Produces: documentation only.

- [ ] **Step 1: Write `README.md`**

Replace the contents entirely. It must contain:

- One-paragraph description.
- **Running:** `cargo run`, `cargo run --features dev` (explaining that `dev`
  enables `bevy/dynamic_linking` for faster incremental links and produces a
  binary that is not standalone), `cargo run --release`.
- **Controls:** left mouse attract, right mouse repel, `Space` pause, `.`
  single-step, `G` debug overlay.
- **The full flag table** from the spec, with defaults — generate it from
  `cargo run -- --help` so it cannot drift.
- **Build configuration:** why `[profile.dev.package."*"] opt-level = 3` (long
  first compile, near-release runtime performance in dev builds afterwards) and
  why the mold config lives in `.cargo/config.toml` and not `Cargo.toml`.
- **WebAssembly readiness:** what was constrained for it (2d-only features, no
  asset files, seeded RNG, `clap` and `dev` gated off wasm) and the one thing a
  future wasm build will still need
  (`RUSTFLAGS=--cfg getrandom_backend="wasm_js"`, because Bevy's own `ahash`
  and `uuid` pull `getrandom` in).
- A link to the spec and to `docs/bevy-learnings.md`.

- [ ] **Step 2: Write `CLAUDE.md`**

Short and pointed. It must contain:

- What the project is, in two lines.
- **Bevy version and the feature-profile constraint** — do not add `ui`, `3d`
  or `audio`.
- **The invariants list** from the spec, condensed to one line each, with a
  pointer to the spec's "Invariants this design depends on" section.
- **Never use `thread_rng`**; all randomness goes through `SimRng`.
- **Pure modules stay pure**: `spatial.rs`, `flocking.rs` (the maths half) and
  `config.rs` take no ECS system types.
- The commands: `cargo test`, `cargo clippy --all-targets -- -D warnings`,
  `cargo fmt --all --check`, `cargo run --features dev`.
- A pointer to `docs/bevy-learnings.md` and the instruction to append to it.

- [ ] **Step 3: Verify the flag table matches reality**

```bash
cargo run -- --help
```

Diff the output against the table in `README.md` by eye; they must agree on
every flag name and default.

- [ ] **Step 4: Commit**

```bash
git add README.md CLAUDE.md
git commit -m "docs: add README and CLAUDE.md"
```

---

### Task 11: Harvest the Bevy agent and skill

**Files:**
- Modify: `docs/bevy-learnings.md` (final consolidation pass)
- Create: `~/.claude/agents/bevy-developer.md`
- Create: `~/.claude/skills/bevy-knowledge/SKILL.md`
- Modify: `~/.claude/CLAUDE.md` (register the skill, following the existing entry format)

**Interfaces:**
- Consumes: `docs/bevy-learnings.md` as accumulated by Tasks 1-10.
- Produces: the agent and skill files.

These live outside the repository. **Confirm with the user before writing to
`~/.claude/`** if the SDD orchestrator has not already secured that.

- [ ] **Step 1: Consolidate `docs/bevy-learnings.md`**

Read the whole file. Merge duplicate entries, delete anything that turned out
to be wrong, and make sure every remaining claim names its source (a registry
path, an official example, or a verbatim compiler error). Anything you cannot
source, delete — an unsourced claim in a reusable skill is worse than a gap.

- [ ] **Step 2: Write `~/.claude/agents/bevy-developer.md`**

Follow the frontmatter shape of `~/.claude/agents/rust-developer.md` (read it
first). The description must make it trigger on Bevy work specifically.
Content: implementation-time rules only — feature profiles, required
components, `Resource` no longer deriving `Component`, the verified signature
table, `MinimalPlugins` headless testing, the `Res<Time<Fixed>>` +
`run_schedule(FixedUpdate)` deterministic-test pattern, change-detection
discipline, and the "verify against the registry source, never recall" rule.
It should defer to `~/.claude/rust-crate-decisions.md` for non-Bevy crate
choices, as `rust-developer` does.

- [ ] **Step 3: Write `~/.claude/skills/bevy-knowledge/SKILL.md`**

Follow the frontmatter and progressive-disclosure shape of
`~/.claude/skills/slint/SKILL.md` (read it first — it is the closest sibling,
being a GUI-toolkit knowledge base harvested from one project).

Audience is both implementers and architects, so it covers the planning-time
material the agent does not: choosing a feature profile, when `FixedUpdate` vs
`Update` vs a split of the two, plugin-per-file organisation, system sets,
spatial partitioning for n-body style simulations, what wasm actually
constrains, and the dev-build performance configuration.

Put anything long in `references/` and link to it from `SKILL.md`.

- [ ] **Step 4: Register the skill in `~/.claude/CLAUDE.md`**

Add a section matching the existing `# slint` / `# leptos` entries exactly in
form: a bullet naming the skill, its path and purpose, then the "When working
in a Bevy project … consult this skill via the Skill tool" sentence.

- [ ] **Step 5: Commit the in-repo half**

```bash
git add docs/bevy-learnings.md
git commit -m "docs: consolidate Bevy 0.19 learnings"
```

The `~/.claude/` files are outside the repository and are not committed here.

---

## Self-Review

**Spec coverage.** Walked every spec section against the tasks:

| Spec section | Task |
| --- | --- |
| Bevy features, RNG, CLI gating, profiles, linking | Already written; documented in Task 10 |
| Module structure | Tasks 1-9 create exactly the listed files |
| Components and resources | Task 5 |
| Scheduling, `SimSet`, `FrameSet`, the split-timestep rationale | Tasks 6, 8, 9 |
| Spatial grid + the `cell_size >= perception_radius` invariant | Task 2, pinned by the naive-oracle property test |
| Steering rules, inverse-distance separation, edge ramp | Task 3 |
| Rendering, palette, change-detection guard | Task 7 |
| Input, pause/step, debug overlay | Task 8 |
| CLI surface + every `validate()` rejection | Tasks 1, 4 |
| Testing strategy: pure, config/CLI, headless integration | Tasks 1-9; integration in Task 9 |
| Invariants list | Condensed into `CLAUDE.md` in Task 10 |
| Deliverables 1-6 | Tasks 9, 10, 11 |

No gaps.

**Placeholder scan.** No TBD/TODO. Every code step carries real code. The two
places that say "write it" rather than showing it — `README.md` and
`CLAUDE.md` in Task 10 — are prose deliverables with an explicit required-
contents list, which is the appropriate form for documentation.

**Type consistency.** Checked across tasks: `Agent { entity, pos, vel }` is
used identically in Tasks 2, 3 and 6. `SimConfig` field names in Task 1 match
every `config.` access in Tasks 5-9 and every `--flag` in Task 4.
`SpatialGrid::for_each_candidate` has the same signature in Tasks 2 and 6.
`speed_bucket(speed, min, max, steps)` matches between its definition and both
call sites in Task 7. `PointerMode` is defined once, in Task 3, and consumed in
Tasks 5, 6 and 8. `Grid`, `WorldBounds`, `SimPaused`, `StepOnce`,
`DebugOverlay`, `SimRng`, `Pointer` are defined once in Task 5 and imported
consistently thereafter.

**One deliberate cross-task edit** is called out where it happens: Task 9
changes `render::plugin` from Task 7 to place its systems in
`FrameSet::Present`. `FrameSet` does not exist until Task 8, so it cannot be
done earlier.
