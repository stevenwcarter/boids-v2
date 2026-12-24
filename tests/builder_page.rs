//! Drift guard for the parameter table embedded in `web/builder.html`.
//!
//! The table is a hand-written transcription of the parameter names and
//! defaults; these tests check it against `SimConfig` and the CLI flags.
//!
//! Host-only, because it enumerates flags through `cli::Cli`, which is gated
//! off wasm.
#![cfg(not(target_family = "wasm"))]

use std::collections::BTreeSet;

use boid_flocking_v2::cli::Cli;
use boid_flocking_v2::config::SimConfig;
use boid_flocking_v2::params::config_from_pairs;
use clap::CommandFactory;

struct Row {
    key: String,
    kind: String,
    default: String,
    min: Option<f64>,
    max: Option<f64>,
    step: Option<f64>,
    floor: Option<f64>,
    ceil: Option<f64>,
    label: String,
}

fn page() -> String {
    std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/web/builder.html"))
        .expect("web/builder.html should be readable")
}

fn rows() -> Vec<Row> {
    let page = page();
    let (_, after) = page
        .split_once("id=\"param-table\">")
        .expect("builder.html should have a param-table block");
    let (table, _) = after
        .split_once("</script>")
        .expect("the param-table block should be closed");

    table
        .lines()
        .filter(|line| !line.trim().is_empty())
        .skip(1) // header
        .map(|line| {
            let fields: Vec<&str> = line.split('|').map(str::trim).collect();
            assert_eq!(fields.len(), 11, "expected 11 fields in row `{line}`");
            let number = |field: &str| -> Option<f64> {
                (!field.is_empty()).then(|| {
                    field
                        .parse()
                        .unwrap_or_else(|_| panic!("bad number `{field}` in row `{line}`"))
                })
            };
            Row {
                key: fields[0].to_owned(),
                kind: fields[1].to_owned(),
                default: fields[2].to_owned(),
                min: number(fields[3]),
                max: number(fields[4]),
                step: number(fields[5]),
                floor: number(fields[6]),
                ceil: number(fields[7]),
                label: fields[9].to_owned(),
            }
        })
        .collect()
}

fn warnings_for(pairs: &[(String, String)]) -> (SimConfig, Vec<String>) {
    config_from_pairs(pairs.iter().cloned())
}

fn is_numeric(row: &Row) -> bool {
    row.kind == "int" || row.kind == "float"
}

/// One pair per numeric row, taking each value from `pick`.
fn numeric_pairs(pick: impl Fn(&Row) -> Option<f64>) -> Vec<(String, String)> {
    rows()
        .iter()
        .filter(|row| is_numeric(row))
        .map(|row| {
            let value =
                pick(row).unwrap_or_else(|| panic!("`{}` is missing a slider limit", row.key));
            (row.key.clone(), format!("{value}"))
        })
        .collect()
}

#[test]
fn table_keys_match_the_cli_flags_the_web_honours() {
    // `help`/`version` are clap's own; `width`/`height` are inert on the web.
    let expected: BTreeSet<String> = Cli::command()
        .get_arguments()
        .filter_map(|arg| arg.get_long())
        .filter(|long| !["help", "version", "width", "height"].contains(long))
        .map(str::to_owned)
        .collect();
    let rows = rows();
    let actual: BTreeSet<String> = rows.iter().map(|row| row.key.clone()).collect();

    assert_eq!(rows.len(), actual.len(), "duplicate keys in the table");
    assert_eq!(actual, expected);
}

#[test]
fn table_defaults_reproduce_simconfig_default() {
    let rows = rows();
    // Checked per row so a blanked default cannot slip through the filter below.
    for row in &rows {
        assert_eq!(
            row.default.is_empty(),
            row.key == "seed",
            "`{}`: only the seed default is empty",
            row.key
        );
    }
    let pairs: Vec<(String, String)> = rows
        .iter()
        .filter(|row| !row.default.is_empty())
        .map(|row| (row.key.clone(), row.default.clone()))
        .collect();

    let (config, warnings) = warnings_for(&pairs);

    assert!(warnings.is_empty(), "unexpected warnings: {warnings:?}");
    assert_eq!(config, SimConfig::default());
}

#[test]
fn numeric_rows_are_internally_consistent() {
    for row in rows() {
        let key = &row.key;
        if !is_numeric(&row) {
            let limits = [row.min, row.max, row.step, row.floor, row.ceil];
            assert!(
                limits.iter().all(Option::is_none),
                "`{key}` is not numeric, so it takes no limits"
            );
            continue;
        }

        let (Some(min), Some(max), Some(step)) = (row.min, row.max, row.step) else {
            panic!("`{key}` needs min, max and step");
        };
        let default: f64 = row
            .default
            .parse()
            .unwrap_or_else(|_| panic!("`{key}` needs a numeric default"));

        assert!(min <= default && default <= max, "`{key}` default range");
        assert!(step > 0.0, "`{key}` step must be positive");
        assert!(row.floor.is_none_or(|f| f <= min), "`{key}` floor > min");
        assert!(row.ceil.is_none_or(|c| max <= c), "`{key}` max > ceil");

        if row.kind == "int" {
            let values = [Some(default), Some(min), Some(max), Some(step)];
            assert!(
                values
                    .into_iter()
                    .chain([row.floor, row.ceil])
                    .flatten()
                    .all(|value| value.fract() == 0.0),
                "`{key}` is an int row with a fractional value"
            );
        }
    }
}

#[test]
fn every_slider_extreme_is_a_configuration_the_sim_accepts() {
    let lists = [
        ("all at min", numeric_pairs(|row| row.min)),
        ("all at max", numeric_pairs(|row| row.max)),
        ("all at floor", numeric_pairs(|row| row.floor.or(row.min))),
    ];
    for (name, pairs) in lists {
        let (_, warnings) = warnings_for(&pairs);
        assert!(warnings.is_empty(), "{name}: {warnings:?}");
    }

    let ceil = rows()
        .iter()
        .find(|row| row.key == "edge-margin")
        .and_then(|row| row.ceil)
        .expect("edge-margin needs a ceil");
    let (_, warnings) = warnings_for(&[("edge-margin".to_owned(), format!("{ceil}"))]);
    assert!(warnings.is_empty(), "edge-margin at ceil: {warnings:?}");
}

#[test]
fn rows_have_a_known_kind_and_a_label() {
    let rows = rows();
    assert!(!rows.is_empty(), "the table has no rows");
    for row in rows {
        assert!(
            ["int", "float", "colour", "bool", "seed"].contains(&row.kind.as_str()),
            "`{}` has unknown kind `{}`",
            row.key,
            row.kind
        );
        assert!(!row.label.is_empty(), "`{}` has no label", row.key);
    }
}

#[test]
fn the_sim_page_links_to_the_builder() {
    let index = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/web/index.html"))
        .expect("web/index.html should be readable");

    assert!(index.contains(r#"id="tune""#));
    assert!(index.contains(r#"href="builder.html""#));
    assert!(index.contains("'builder.html' + location.search"));
}
