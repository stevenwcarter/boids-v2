//! Browser entry point.
//!
//! A shim with no logic of its own: it reads the query string, hands it to
//! [`crate::params`], and calls [`crate::run`]. Everything worth testing lives
//! in `params.rs`, which is platform-free.

use wasm_bindgen::prelude::*;

use crate::params::config_from_pairs;

/// Entry point, invoked automatically when the wasm module initialises.
#[wasm_bindgen(start)]
pub fn start() {
    // Turns an opaque `unreachable executed` into a real Rust panic message.
    console_error_panic_hook::set_once();

    let pairs = query_pairs();
    let seed_key_present = pairs.iter().any(|(key, _)| key == "seed");

    let (mut config, warnings) = config_from_pairs(pairs);

    // Deliberately NOT Bevy's `warn!`: this runs before `run()` builds the
    // `App`, so `LogPlugin` does not exist yet and a `warn!` here goes nowhere.
    for warning in &warnings {
        web_sys::console::warn_1(&JsValue::from_str(warning));
    }

    // A page load with no explicit ?seed= should differ each time; with one,
    // it must be reproducible. `config.seed` is already set from the
    // parameter when one was supplied and parsed cleanly, so this only fills
    // in the remaining cases -- comparing against `DEFAULT_SEED` instead
    // would misfire for a user who legitimately passes that exact value.
    //
    // An unparseable `?seed=` (e.g. `?seed=banana`) still counts as "no seed
    // supplied": `apply_pair` already warned above and left `config.seed`
    // untouched, so treating the key as present here would silently pin
    // every such reload to `SimConfig::default().seed` (`DEFAULT_SEED`)
    // instead of the varying seed a missing key gets.
    let seed_was_parsed = seed_key_present
        && !warnings
            .iter()
            .any(|warning| warning.starts_with("ignoring `seed="));
    if !seed_was_parsed {
        config.seed = entropy_seed();
    }

    // The native binary prints its seed to stdout on every run (`main.rs`)
    // so a run can be reproduced later; the browser has no stdout, so this
    // is the web equivalent.
    web_sys::console::log_1(&JsValue::from_str(&format!("seed: {}", config.seed)));

    crate::run(config);
}

/// The current URL's query string as key/value pairs.
///
/// An unavailable `window` (or a `UrlSearchParams` that will not construct)
/// yields no pairs, which means defaults -- never a failure. Enumerating
/// every supplied key (rather than only probing the known ones) is what lets
/// [`config_from_pairs`]'s "unknown parameter" warning ever fire on the web
/// path, so a typo'd key is reported instead of silently ignored.
fn query_pairs() -> Vec<(String, String)> {
    let Some(params) = search_params() else {
        return Vec::new();
    };
    let mut pairs = Vec::new();
    // UrlSearchParams is iterable; entries() yields [key, value] arrays.
    let entries = params.entries();
    while let Ok(next) = entries.next() {
        if next.done() {
            break;
        }
        let pair = js_sys::Array::from(&next.value());
        if pair.length() == 2
            && let (Some(key), Some(value)) = (pair.get(0).as_string(), pair.get(1).as_string())
        {
            pairs.push((key, value));
        }
    }
    pairs
}

fn search_params() -> Option<web_sys::UrlSearchParams> {
    let search = web_sys::window()?.location().search().ok()?;
    web_sys::UrlSearchParams::new_with_str(&search).ok()
}

/// A seed derived from the high-resolution clock, so each load differs.
fn entropy_seed() -> u64 {
    web_sys::window()
        .and_then(|window| window.performance())
        .map(|performance| performance.now().to_bits())
        .unwrap_or(crate::config::DEFAULT_SEED)
}
