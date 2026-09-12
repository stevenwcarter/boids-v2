//! Native command-line front end.
//!
//! Gated off wasm: a browser has no `argv`. A future wasm entry point builds
//! the same [`SimConfig`] from `URLSearchParams`, and nothing else changes.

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

    /// RNG seed. Same seed => same initial flock and steering dynamics; see
    /// README's "Determinism" section for what this does and doesn't pin.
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
        let cfg = SimConfig::from(cli);
        let expected = SimConfig {
            seed: cfg.seed,
            ..SimConfig::default()
        };
        assert_eq!(cfg, expected);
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
            "--max-speed",
            "111.5",
            "--perception-radius",
            "33.25",
            "--cohesion-weight",
            "0.25",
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
            assert_eq!(
                SimConfig::from(cli).background,
                0xff_88_00,
                "failed for {arg}"
            );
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
            "--boids",
            "--width",
            "--height",
            "--max-speed",
            "--min-speed",
            "--max-force",
            "--perception-radius",
            "--separation-radius",
            "--separation-weight",
            "--alignment-weight",
            "--cohesion-weight",
            "--edge-margin",
            "--edge-turn-strength",
            "--pointer-radius",
            "--pointer-strength",
            "--tick-hz",
            "--boid-size",
            "--palette-steps",
            "--background",
            "--seed",
            "--vsync",
        ] {
            assert!(help.contains(flag), "help is missing {flag}");
        }
    }
}
