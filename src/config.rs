//! Simulation tunables. Plain data: no Bevy systems, no platform specifics,
//! so the same struct is produced by the native CLI (`crate::cli`) and by
//! the WebAssembly entry point reading `URLSearchParams` (`crate::web`, via
//! `crate::params`).

use core::fmt;

use bevy::ecs::resource::Resource;

/// Every tunable of the simulation.
///
/// Constructed by `crate::cli` on native targets; on WebAssembly, by
/// `crate::web` (via `crate::params`) from query parameters instead.
///
/// Derives `Resource` (rather than being wrapped at the ECS boundary) because
/// every downstream system from Task 5 onward reads it as `Res<SimConfig>`
/// directly; construction stays identical on every platform; deriving the
/// trait adds no systems or platform-specific code.
#[derive(Resource, Clone, Debug, PartialEq)]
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
            separation_radius: 40.0,
            separation_weight: 2.0,
            alignment_weight: 1.0,
            cohesion_weight: 0.6,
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
            Self::SeparationExceedsPerception {
                separation,
                perception,
            } => write!(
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

/// `RRGGBB`, optionally prefixed with `#`, `0x` or `0X`.
///
/// Shared by `crate::cli` (a clap `value_parser`) and `crate::params` (URL
/// query parsing): the two modules are mutually exclusive under
/// `target_family = "wasm"`, but this function has no platform dependency, so
/// it lives here rather than as two copies pinned only by comments saying
/// they agree.
pub(crate) fn parse_hex_colour(raw: &str) -> Result<u32, String> {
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
        let cfg = SimConfig {
            boids: 0,
            ..Default::default()
        };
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
        let cfg = SimConfig {
            min_speed: 500.0,
            max_speed: 100.0,
            ..Default::default()
        };
        assert!(matches!(
            cfg.validate(),
            Err(ConfigError::SpeedRangeInverted { .. })
        ));
    }

    #[test]
    fn rejects_non_finite_values() {
        let cfg = SimConfig {
            max_force: f32::NAN,
            ..Default::default()
        };
        assert!(matches!(cfg.validate(), Err(ConfigError::NotFinite { .. })));

        let cfg = SimConfig {
            cohesion_weight: f32::INFINITY,
            ..Default::default()
        };
        assert!(matches!(cfg.validate(), Err(ConfigError::NotFinite { .. })));
    }

    #[test]
    fn rejects_non_positive_dimensions() {
        for cfg in [
            SimConfig {
                perception_radius: 0.0,
                ..Default::default()
            },
            SimConfig {
                tick_hz: 0.0,
                ..Default::default()
            },
            SimConfig {
                boid_size: -1.0,
                ..Default::default()
            },
            SimConfig {
                width: 0.0,
                ..Default::default()
            },
            SimConfig {
                height: 0.0,
                ..Default::default()
            },
        ] {
            assert!(matches!(
                cfg.validate(),
                Err(ConfigError::NotPositive { .. })
            ));
        }
    }

    #[test]
    fn rejects_zero_palette_steps() {
        let cfg = SimConfig {
            palette_steps: 0,
            ..Default::default()
        };
        assert!(matches!(cfg.validate(), Err(ConfigError::ZeroPaletteSteps)));
    }

    #[test]
    fn rejects_edge_margin_wider_than_half_the_window() {
        let cfg = SimConfig {
            width: 200.0,
            height: 200.0,
            edge_margin: 150.0,
            ..Default::default()
        };
        assert!(matches!(
            cfg.validate(),
            Err(ConfigError::EdgeMarginTooLarge { .. })
        ));
    }

    #[test]
    fn parse_hex_colour_accepts_bare_hex() {
        assert_eq!(parse_hex_colour("ff8800"), Ok(0xff_88_00));
    }

    #[test]
    fn parse_hex_colour_accepts_hash_prefix() {
        assert_eq!(parse_hex_colour("#ff8800"), Ok(0xff_88_00));
    }

    #[test]
    fn parse_hex_colour_accepts_0x_prefix() {
        assert_eq!(parse_hex_colour("0xff8800"), Ok(0xff_88_00));
        assert_eq!(parse_hex_colour("0XFF8800"), Ok(0xff_88_00));
    }

    #[test]
    fn parse_hex_colour_rejects_wrong_length() {
        assert!(parse_hex_colour("fff").is_err());
        assert!(parse_hex_colour("ff88000").is_err());
    }

    #[test]
    fn parse_hex_colour_rejects_non_hex_digits() {
        assert!(parse_hex_colour("zzzzzz").is_err());
    }

    #[test]
    fn config_error_displays_the_offending_values() {
        let cfg = SimConfig {
            min_speed: 500.0,
            max_speed: 100.0,
            ..Default::default()
        };
        let msg = cfg.validate().unwrap_err().to_string();
        assert!(msg.contains("500"), "message should name the value: {msg}");
        assert!(msg.contains("100"), "message should name the value: {msg}");
    }
}
