//! URL query parameters to [`SimConfig`].
//!
//! Platform-free on purpose: the parsing is testable on the host, and
//! `crate::web` is a thin `web-sys` shim over it. This mirrors how
//! `crate::cli` is a thin `clap` layer over the same plain-data config.
//! (Plain code spans, not links: `cli` and `web` are mutually exclusive under
//! target-family cfg, so a link to either is unresolved when building docs
//! for the other target.)
//!
//! Nothing here ever fails. A bad parameter produces a warning and leaves the
//! field at its default, because a running simulation with a console warning
//! beats a blank page.

use crate::config::{self, SimConfig};

/// Build a [`SimConfig`] from URL query pairs.
///
/// Returns the config and a list of human-readable warnings. Never fails: an
/// unknown key, an unparseable value, or a combination that fails
/// [`SimConfig::validate`] all leave a usable config behind.
pub fn config_from_pairs<I>(pairs: I) -> (SimConfig, Vec<String>)
where
    I: IntoIterator<Item = (String, String)>,
{
    let mut config = SimConfig::default();
    let mut warnings = Vec::new();

    for (key, value) in pairs {
        apply_pair(&mut config, &key, &value, &mut warnings);
    }

    if let Err(error) = config.validate() {
        warnings.push(format!(
            "parameters produced an invalid configuration ({error}); \
             falling back to defaults"
        ));
        return (SimConfig::default(), warnings);
    }

    (config, warnings)
}

/// Apply one key/value pair, recording a warning instead of failing.
fn apply_pair(config: &mut SimConfig, key: &str, value: &str, warnings: &mut Vec<String>) {
    /// Parse into `field`, or warn and leave it untouched.
    macro_rules! set {
        ($field:expr) => {
            match value.parse() {
                Ok(parsed) => $field = parsed,
                Err(_) => warnings.push(format!(
                    "ignoring `{key}={value}`: `{value}` is not a valid value for `{key}`"
                )),
            }
        };
    }

    match key {
        "boids" => set!(config.boids),
        "palette-steps" => set!(config.palette_steps),

        "max-speed" => set!(config.max_speed),
        "min-speed" => set!(config.min_speed),
        "max-force" => set!(config.max_force),
        "perception-radius" => set!(config.perception_radius),
        "separation-radius" => set!(config.separation_radius),
        "separation-weight" => set!(config.separation_weight),
        "alignment-weight" => set!(config.alignment_weight),
        "cohesion-weight" => set!(config.cohesion_weight),
        "edge-margin" => set!(config.edge_margin),
        "edge-turn-strength" => set!(config.edge_turn_strength),
        "pointer-radius" => set!(config.pointer_radius),
        "pointer-strength" => set!(config.pointer_strength),
        "boid-size" => set!(config.boid_size),

        "tick-hz" => set!(config.tick_hz),
        "seed" => set!(config.seed),
        "vsync" => set!(config.vsync),

        "background" => match config::parse_hex_colour(value) {
            Ok(colour) => config.background = colour,
            Err(message) => warnings.push(format!("ignoring `{key}={value}`: {message}")),
        },

        // Accepted so a copied CLI invocation does not look broken, but the
        // browser viewport owns the canvas size: `fit_canvas_to_parent`
        // rewrites it on the next frame, and `WorldBounds` follows the window,
        // so honouring these would desync the simulation from what is drawn.
        "width" | "height" => warnings.push(format!(
            "ignoring `{key}={value}`: the canvas fills the browser tab, \
             so `{key}` has no effect on the web"
        )),

        _ => warnings.push(format!("ignoring unknown parameter `{key}`")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(query: &[(&str, &str)]) -> (SimConfig, Vec<String>) {
        config_from_pairs(
            query
                .iter()
                .map(|(k, v)| ((*k).to_owned(), (*v).to_owned())),
        )
    }

    #[test]
    fn no_parameters_yields_the_defaults() {
        let (config, warnings) = parse(&[]);
        assert_eq!(config, SimConfig::default());
        assert!(warnings.is_empty(), "unexpected warnings: {warnings:?}");
    }

    #[test]
    fn integer_parameter_overrides_its_default() {
        let (config, warnings) = parse(&[("boids", "3000")]);
        assert_eq!(config.boids, 3000);
        assert!(warnings.is_empty(), "unexpected warnings: {warnings:?}");
    }

    #[test]
    fn float_parameters_override_their_defaults() {
        let (config, warnings) = parse(&[
            ("max-speed", "300.5"),
            ("cohesion-weight", "0.25"),
            ("tick-hz", "120"),
        ]);
        assert_eq!(config.max_speed, 300.5);
        assert_eq!(config.cohesion_weight, 0.25);
        assert_eq!(config.tick_hz, 120.0);
        assert!(warnings.is_empty(), "unexpected warnings: {warnings:?}");
    }

    #[test]
    fn boolean_parameter_parses() {
        let (config, _) = parse(&[("vsync", "false")]);
        assert!(!config.vsync);
        let (config, _) = parse(&[("vsync", "true")]);
        assert!(config.vsync);
    }

    #[test]
    fn seed_parameter_is_used_verbatim() {
        let (config, warnings) = parse(&[("seed", "12345")]);
        assert_eq!(config.seed, 12345);
        assert!(warnings.is_empty(), "unexpected warnings: {warnings:?}");
    }

    #[test]
    fn background_accepts_hex_with_and_without_prefixes() {
        for raw in ["#ff8800", "ff8800", "0xff8800"] {
            let (config, warnings) = parse(&[("background", raw)]);
            assert_eq!(config.background, 0xff_88_00, "failed for {raw}");
            assert!(
                warnings.is_empty(),
                "unexpected warnings for {raw}: {warnings:?}"
            );
        }
    }

    #[test]
    fn unknown_key_warns_and_changes_nothing() {
        let (config, warnings) = parse(&[("nonsense", "1")]);
        assert_eq!(config, SimConfig::default());
        assert_eq!(warnings.len(), 1);
        assert!(
            warnings[0].contains("nonsense"),
            "warning should name the key: {warnings:?}"
        );
    }

    #[test]
    fn unparseable_value_warns_and_leaves_the_default() {
        let (config, warnings) = parse(&[("boids", "banana")]);
        assert_eq!(config.boids, SimConfig::default().boids);
        assert_eq!(warnings.len(), 1);
        assert!(
            warnings[0].contains("boids") && warnings[0].contains("banana"),
            "warning should name key and value: {warnings:?}"
        );
    }

    #[test]
    fn a_bad_value_does_not_discard_the_good_ones() {
        let (config, warnings) = parse(&[("boids", "banana"), ("max-speed", "300")]);
        assert_eq!(config.boids, SimConfig::default().boids);
        assert_eq!(config.max_speed, 300.0);
        assert_eq!(warnings.len(), 1);
    }

    #[test]
    fn width_and_height_are_ignored_with_a_warning() {
        let (config, warnings) = parse(&[("width", "800"), ("height", "600")]);
        assert_eq!(config.width, SimConfig::default().width);
        assert_eq!(config.height, SimConfig::default().height);
        assert_eq!(warnings.len(), 2);
        assert!(warnings.iter().any(|w| w.contains("width")));
        assert!(warnings.iter().any(|w| w.contains("height")));
    }

    #[test]
    fn a_config_failing_validation_falls_back_to_defaults_entirely() {
        // separation_radius > perception_radius is rejected by validate().
        let (config, warnings) = parse(&[("separation-radius", "999")]);
        assert_eq!(
            config,
            SimConfig::default(),
            "an invalid combination must fall back wholesale, not ship a broken config"
        );
        assert!(
            warnings.iter().any(|w| w.contains("separation-radius")
                || w.to_lowercase().contains("perception")),
            "warning should explain the validation failure: {warnings:?}"
        );
    }

    #[test]
    fn the_fallback_config_is_itself_valid() {
        let (config, _) = parse(&[("separation-radius", "999")]);
        assert!(config.validate().is_ok());
    }

    // Runs only on the host: it reaches into `crate::cli`, which is gated off
    // wasm (a browser has no `argv`). This test itself is what enforces "the
    // web surface and the CLI surface must not drift" -- a hand-copied list
    // here would just be a fourth transcription of the parameter list,
    // exactly the kind of prose-pinned duplication that drifts silently (see
    // `help_lists_every_tunable` in `cli.rs`, fixed the same way).
    #[test]
    #[cfg(not(target_family = "wasm"))]
    fn every_cli_flag_name_is_accepted_as_a_parameter() {
        use clap::CommandFactory;

        use crate::cli::Cli;

        // `help`/`version` are clap's own auto-generated flags, not
        // `SimConfig` fields. `width`/`height` are real flags that this
        // module deliberately warns about and ignores -- see
        // `width_and_height_are_ignored_with_a_warning` -- so they get a
        // different assertion below instead of being skipped.
        //
        // The set of names iterated comes straight from `Cli` -- that's the
        // anti-drift property this test exists for. The values below are
        // just sensible test inputs for fields `SimConfig::validate` weighs
        // against each other at their defaults (e.g. `min-speed` must not
        // exceed the default `max-speed`); an added flag with no entry here
        // still gets exercised, via the `_` fallback, and still fails loudly
        // if `apply_pair` has no matching arm for it.
        for long in Cli::command()
            .get_arguments()
            .filter_map(|arg| arg.get_long())
        {
            if long == "help" || long == "version" {
                continue;
            }
            let value = match long {
                "max-speed" => "200",
                "min-speed" => "50",
                "perception-radius" => "40",
                "separation-radius" => "20",
                "background" => "#101010",
                "vsync" => "true",
                _ => "1",
            };
            let (_, warnings) = parse(&[(long, value)]);
            if long == "width" || long == "height" {
                assert_eq!(
                    warnings.len(),
                    1,
                    "`{long}` should warn exactly once as inert on the web, got {warnings:?}"
                );
            } else {
                assert!(
                    warnings.is_empty(),
                    "`{long}` should be a recognised parameter, got {warnings:?}"
                );
            }
        }
    }
}
