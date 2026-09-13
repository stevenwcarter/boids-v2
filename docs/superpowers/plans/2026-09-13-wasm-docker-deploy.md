# WebAssembly Build and Container Deployment Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Serve the existing boids simulation as a full-browser-tab web page from a small self-contained `nginx:alpine-slim` container.

**Architecture:** A platform-free URL-parameter layer (`params.rs`) mirrors the existing CLI surface and is unit-tested on the host; a thin wasm shim (`web.rs`) feeds it into the existing `run()`, which gains a cfg'd web branch for canvas mounting. A two-stage Dockerfile builds the wasm with `wasm-bindgen` (CLI version derived from `Cargo.lock`) and serves the result from stock nginx with `gzip_static`.

**Tech Stack:** Rust edition 2024, Bevy 0.19.1, `wasm-bindgen` 0.2.128, `web-sys` 0.3, `console_error_panic_hook` 0.1.7, Docker multi-stage, nginx 1.31 (`alpine-slim`).

**Spec:** `docs/superpowers/specs/2026-09-13-wasm-docker-deploy-design.md`

## Global Constraints

Every task's requirements implicitly include this section.

- **Do not change simulation behaviour, steering, or any tuned default.** The current defaults are `perception_radius 45.0`, `separation_radius 40.0`, `separation_weight 2.0`, `alignment_weight 1.0`, `cohesion_weight 0.6`. If a change appears to require touching these, stop and report.
- Edition 2024. Bevy `0.19.1`, `default-features = false, features = ["2d"]`. **Never add `ui`, `3d` or `audio`.**
- **No `bevy_ui`.** The loading indicator and controls hint are plain HTML/CSS.
- No asset files; never `AssetServer::load`; never `rand::thread_rng()`.
- **`RUSTFLAGS=--cfg getrandom_backend="wasm_js"` is mandatory for every wasm build.** Bevy's own `ahash` (via `winit`) and `uuid` (via `bevy_asset`) put `getrandom` in the graph regardless of this crate's dependencies. Without the flag the wasm build does not compile.
- **The wasm-bindgen CLI version must be derived from `Cargo.lock`, never hard-coded.**
- `[lib] crate-type` must keep `rlib` alongside `cdylib`, or the binary target and all 107 tests stop linking.
- **Run `cargo fmt --all` (the mutating form)** — this repo has no pre-commit hook, and hand-formatting has already broken the gate once. Then verify `cargo fmt --all --check`. `cargo clippy --all-targets -- -D warnings` must pass.
- The existing test suite must keep passing: 96 lib + 11 integration = 107.
- `CARGO_TARGET_DIR` is overridden in this environment; host release binaries land under `/home/.build/cargo-target/`, not `target/`.
- **Verify, don't recall.** Read real source under `/home/steve/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f/` when an API surprises you, and append corrections with the verbatim compiler error to `docs/bevy-learnings.md`.

## File Structure

| File | Responsibility |
| --- | --- |
| `src/params.rs` | **New.** `config_from_pairs` — platform-free, unit-tested URL-param → `SimConfig`. |
| `src/web.rs` | **New.** wasm-only `#[wasm_bindgen(start)]` shim. No logic. |
| `src/lib.rs` | Modify: declare both modules; add the cfg'd web branch to `run()`. |
| `Cargo.toml` | Modify: `[lib] crate-type`, wasm deps, `wasm-release` profile. |
| `web/index.html` | **New.** Canvas, loading indicator, controls hint. |
| `web/default.conf` | **New.** nginx server block. |
| `Dockerfile` | **New.** Two-stage build. |
| `.dockerignore` | **New.** |
| `README.md` | Modify: Web/Docker section. |
| `CLAUDE.md` | Modify: new invariants. |

---

### Task 1: `params.rs` — URL parameters to `SimConfig`

**Files:**
- Create: `src/params.rs`
- Modify: `src/lib.rs` (add `pub mod params;`)

**Interfaces:**
- Consumes: `crate::config::{SimConfig, DEFAULT_SEED}`.
- Produces: `pub fn config_from_pairs<I>(pairs: I) -> (SimConfig, Vec<String>) where I: IntoIterator<Item = (String, String)>`.

This is the only task with meaningful unit tests. Everything downstream is configuration and markup verified by building the image.

- [ ] **Step 1: Write the failing tests**

Create `src/params.rs` containing the module doc and this test module only:

```rust
//! URL query parameters to [`SimConfig`].
//!
//! Platform-free on purpose: the parsing is testable on the host, and
//! [`crate::web`] is a thin `web-sys` shim over it. This mirrors how
//! [`crate::cli`] is a thin `clap` layer over the same plain-data config.
//!
//! Nothing here ever fails. A bad parameter produces a warning and leaves the
//! field at its default, because a running simulation with a console warning
//! beats a blank page.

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
            assert!(warnings.is_empty(), "unexpected warnings for {raw}: {warnings:?}");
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

    #[test]
    fn every_cli_flag_name_is_accepted_as_a_parameter() {
        // The web surface and the CLI surface must not drift. Each of these is
        // a real SimConfig field; an unknown one would produce a warning.
        for (key, value) in [
            ("boids", "100"),
            ("max-speed", "200"),
            ("min-speed", "50"),
            ("max-force", "300"),
            ("perception-radius", "40"),
            ("separation-radius", "20"),
            ("separation-weight", "1.5"),
            ("alignment-weight", "1.0"),
            ("cohesion-weight", "0.5"),
            ("edge-margin", "100"),
            ("edge-turn-strength", "350"),
            ("pointer-radius", "150"),
            ("pointer-strength", "500"),
            ("tick-hz", "60"),
            ("boid-size", "6"),
            ("palette-steps", "8"),
            ("background", "#101010"),
            ("seed", "7"),
            ("vsync", "true"),
        ] {
            let (_, warnings) = parse(&[(key, value)]);
            assert!(
                warnings.is_empty(),
                "`{key}` should be a recognised parameter, got {warnings:?}"
            );
        }
    }
}
```

- [ ] **Step 2: Run the tests to verify they fail**

Run: `cargo test --lib params 2>&1 | tail -20`
Expected: FAIL — `cannot find function config_from_pairs`.

- [ ] **Step 3: Write the implementation**

Add above the tests in `src/params.rs`:

```rust
use crate::config::SimConfig;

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

        "background" => match parse_hex_colour(value) {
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

/// `RRGGBB`, optionally prefixed with `#`, `0x` or `0X`.
///
/// Duplicated in spirit from [`crate::cli`], which cannot be shared because
/// that module is compiled out on wasm.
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
```

Add `pub mod params;` to `src/lib.rs`, alphabetically among the existing
unconditional modules (`boid`, `config`, `debug`, `flocking`, `input`,
`params`, `render`, `spatial`).

**Note on the `set!` macro:** it exists to avoid nineteen near-identical
`match value.parse() { ... }` blocks. If clippy objects to it, restructure
rather than `#[allow]`.

- [ ] **Step 4: Run the tests to verify they pass**

Run: `cargo test --lib params 2>&1 | tail -20`
Expected: PASS, 13 tests.

Then `cargo test 2>&1 | grep -E '^test result'` — the existing 96 lib + 11
integration tests must still pass.

- [ ] **Step 5: Lint and commit**

```bash
cargo fmt --all
cargo clippy --all-targets -- -D warnings
git add src/params.rs src/lib.rs
git commit -m "feat: add URL query parameter parsing for the web build"
```

---

### Task 2: Cargo configuration and the wasm entry point

**Files:**
- Modify: `Cargo.toml`
- Create: `src/web.rs`
- Modify: `src/lib.rs` (cfg'd `pub mod web;`, and the web branch in `run()`)

**Interfaces:**
- Consumes: `crate::params::config_from_pairs`, `crate::config::SimConfig`, `crate::run`.
- Produces: a `#[wasm_bindgen(start)]` entry point; a `run()` that mounts to `#boids` on wasm.

There are no unit tests here — it is configuration plus a shim whose only
consumer is a browser. Its gate is that `cargo check --target
wasm32-unknown-unknown` succeeds and the host suite still passes. Task 5
verifies it actually runs.

- [ ] **Step 1: Add the Cargo configuration**

In `Cargo.toml`, after the `[package]` block add:

```toml
# cdylib is what wasm-bindgen post-processes. rlib is what keeps the binary
# target and the whole test suite linking — dropping it breaks `cargo test`.
[lib]
crate-type = ["cdylib", "rlib"]
```

After the existing `[target.'cfg(not(target_family = "wasm"))'.dependencies]`
block add:

```toml
# The browser build. wasm-bindgen is pinned to the version Bevy already puts
# in Cargo.lock, so declaring it directly cannot introduce a second copy.
[target.'cfg(target_family = "wasm")'.dependencies]
wasm-bindgen = "0.2.128"
console_error_panic_hook = "0.1.7"
web-sys = { version = "0.3", features = [
    "Window",
    "Location",
    "UrlSearchParams",
    "Performance",
    "console",
] }
```

And after `[profile.release]`:

```toml
# Browser bundle. Measured on a comparable Bevy app: fat LTO only pays off
# once the name section is stripped by wasm-bindgen (that section is ~2/3 of
# the raw binary), which is why this profile pairs with
# --remove-name-section in the Dockerfile.
[profile.wasm-release]
inherits = "release"
opt-level = "z"
lto = true
codegen-units = 1
panic = "abort"
```

- [ ] **Step 2: Write the wasm shim**

Create `src/web.rs`:

```rust
//! Browser entry point.
//!
//! A shim with no logic of its own: it reads the query string, hands it to
//! [`crate::params`], and calls [`crate::run`]. Everything worth testing lives
//! in `params.rs`, which is platform-free.

use wasm_bindgen::prelude::*;

use crate::config::SimConfig;
use crate::params::config_from_pairs;

/// Entry point, invoked automatically when the wasm module initialises.
#[wasm_bindgen(start)]
pub fn start() {
    // Turns an opaque `unreachable executed` into a real Rust panic message.
    console_error_panic_hook::set_once();

    let (mut config, warnings) = config_from_pairs(query_pairs());

    // Deliberately NOT Bevy's `warn!`: this runs before `run()` builds the
    // `App`, so `LogPlugin` does not exist yet and a `warn!` here goes nowhere.
    for warning in &warnings {
        web_sys::console::warn_1(&JsValue::from_str(warning));
    }

    // A page load with no explicit ?seed= should differ each time; with one,
    // it must be reproducible.
    if !has_param("seed") {
        config.seed = entropy_seed();
    }

    crate::run(config);
}

/// The current URL's query string as key/value pairs.
///
/// An unavailable `window` (or a `UrlSearchParams` that will not construct)
/// yields no pairs, which means defaults — never a failure.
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
        if pair.length() == 2 {
            if let (Some(key), Some(value)) = (pair.get(0).as_string(), pair.get(1).as_string()) {
                pairs.push((key, value));
            }
        }
    }
    pairs
}

fn has_param(key: &str) -> bool {
    search_params().is_some_and(|params| params.has(key))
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

/// Silences an unused-import warning if `SimConfig` ends up only referenced
/// through inference. Remove if the compiler does not need it.
const _: Option<SimConfig> = None;
```

**Two things the implementer must verify rather than assume:**

1. `UrlSearchParams::entries()` returns a `js_sys::Iterator`, which needs the
   `js-sys` crate. `js-sys` is a dependency of `web-sys`, but it is not
   automatically in *your* namespace — you must add `js-sys = "0.3"` to the
   wasm dependency block. Check whether the simpler `params.get(key)` approach
   avoids `js-sys` entirely: since the accepted key list is known and finite,
   you can iterate the 21 known keys calling `params.get(key)` instead of
   enumerating the query string. **Prefer that** — it drops a dependency and is
   simpler. If you take it, `config_from_pairs` is fed only known keys, so the
   "unknown parameter" warning becomes unreachable from the web path; that is
   fine, the unit test still covers it and a future caller may pass anything.
2. The trailing `const _: Option<SimConfig> = None;` is a crutch. Delete it and
   the `SimConfig` import if they are not actually needed.

- [ ] **Step 3: Wire it into `lib.rs`**

Add the module declaration next to the existing cfg'd `cli`:

```rust
#[cfg(target_family = "wasm")]
pub mod web;
```

Then give `run()` its web branch. The current body builds one `Window`; make
the window construction cfg-dependent, leaving everything else identical:

```rust
    #[cfg(not(target_family = "wasm"))]
    let primary_window = Window {
        title: "Boids".to_owned(),
        resolution: bevy::window::WindowResolution::new(
            config.width as u32,
            config.height as u32,
        ),
        present_mode,
        ..default()
    };

    // On the web the viewport owns the size: `fit_canvas_to_parent` resizes
    // the canvas *backing store* to its parent, so the render is crisp rather
    // than a CSS-stretched buffer, and `WorldBounds` (which syncs from the
    // window every frame) follows automatically.
    //
    // `prevent_default_event_handling` defaults to true, which swallows F5,
    // Ctrl+R and F12 whenever the canvas has focus — hostile on a full-tab
    // page. Space still reaches the app; `overflow: hidden` means it has
    // nothing to scroll.
    #[cfg(target_family = "wasm")]
    let primary_window = Window {
        title: "Boids".to_owned(),
        canvas: Some("#boids".to_owned()),
        fit_canvas_to_parent: true,
        prevent_default_event_handling: false,
        present_mode,
        ..default()
    };
```

and use `primary_window` in the `WindowPlugin`. Note `resolution` is *not* set
on the web path.

- [ ] **Step 4: Verify both targets**

```bash
cargo test 2>&1 | grep -E '^test result'
```
Expected: 96 lib + 11 integration passing, unchanged.

```bash
rustup target add wasm32-unknown-unknown
RUSTFLAGS='--cfg getrandom_backend="wasm_js"' \
  cargo check --lib --target wasm32-unknown-unknown 2>&1 | tail -20
```
Expected: `Finished`, no errors.

If the `getrandom` cfg is omitted the build fails with a `getrandom` backend
error — that is the invariant, not a misconfiguration to work around.

- [ ] **Step 5: Lint and commit**

```bash
cargo fmt --all
cargo clippy --all-targets -- -D warnings
git add Cargo.toml Cargo.lock src/web.rs src/lib.rs docs/bevy-learnings.md
git commit -m "feat: add wasm entry point and browser window configuration"
```

---

### Task 3: The web page

**Files:**
- Create: `web/index.html`
- Create: `web/default.conf`

**Interfaces:**
- Consumes: the wasm-bindgen output names, which derive from the crate name: `boid_flocking_v2.js` and `boid_flocking_v2_bg.wasm`.
- Produces: a page mounting a canvas with `id="boids"` — the selector `run()` passes to Bevy.

No tests; Task 5 loads this in a real browser.

- [ ] **Step 1: Write `web/index.html`**

```html
<!DOCTYPE html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1, viewport-fit=cover">
<title>Boids</title>
<style>
  html, body {
    margin: 0;
    height: 100%;
    overflow: hidden;
    /* Matches SimConfig::default().background so there is no white flash
       before the first rendered frame. */
    background: #0b0e14;
    color: #8b98ad;
    font: 14px/1.5 ui-monospace, SFMono-Regular, Menlo, monospace;
  }

  /* Bevy's fit_canvas_to_parent resizes the canvas to THIS element. It must
     not derive its own size from its children, or the canvas grows on every
     resize in a feedback loop. Fixed inset sizes it from the viewport alone. */
  #boids-parent {
    position: fixed;
    inset: 0;
  }

  #boids {
    display: block;
    width: 100%;
    height: 100%;
  }

  #loading, #hint {
    position: fixed;
    pointer-events: none;
  }

  #loading {
    inset: 0;
    display: grid;
    place-content: center;
    letter-spacing: 0.08em;
  }

  #hint {
    left: 12px;
    bottom: 12px;
    padding: 8px 12px;
    border: 1px solid #1e2733;
    border-radius: 4px;
    background: rgba(11, 14, 20, 0.72);
    animation: fade 1s ease-in 5s forwards;
  }

  #hint kbd {
    color: #cbd5e1;
  }

  @keyframes fade {
    to { opacity: 0; visibility: hidden; }
  }

  @media (prefers-reduced-motion: reduce) {
    #hint { animation-delay: 12s; }
  }
</style>
</head>
<body>
  <div id="boids-parent"><canvas id="boids"></canvas></div>

  <div id="loading">loading boids…</div>

  <div id="hint">
    <kbd>drag</kbd> attract &nbsp; <kbd>right-drag</kbd> repel &nbsp;
    <kbd>space</kbd> pause &nbsp; <kbd>.</kbd> step &nbsp; <kbd>G</kbd> debug
  </div>

  <script type="module">
    import init from './boid_flocking_v2.js';
    const loading = document.getElementById('loading');
    init()
      .then(() => loading.remove())
      .catch((err) => {
        // Without this the page sits on "loading boids…" forever and the real
        // error is only in the console.
        loading.textContent = 'failed to start: ' + err;
        console.error(err);
      });
  </script>
</body>
</html>
```

- [ ] **Step 2: Write `web/default.conf`**

Only the server block is replaced. The image's own `nginx.conf` stays, which
keeps its entrypoint, signal handling and template processing intact.

```nginx
# Replaces only conf.d/default.conf; the image's nginx.conf is untouched.
#
# No `types { application/wasm wasm; }` block: nginx 1.31's stock mime.types
# already maps it (verified in the image).
# No `daemon off;`: the official entrypoint runs `nginx -g "daemon off;"`.
server {
    listen 80;
    server_name _;

    root /usr/share/nginx/html;
    index index.html;

    server_tokens off;

    # Serve the pre-compressed .gz built into the image when the client
    # accepts gzip, and the plain file otherwise. Both must be present.
    # Compression happens once at build time, not per request.
    gzip_static on;

    location / {
        try_files $uri $uri/ =404;
        # "revalidate before reuse", not "never cache": nginx's ETag gives a
        # 304 on repeat visits while a redeploy is picked up immediately.
        # Filenames are not content-hashed, so a long max-age would serve a
        # stale wasm after deploy.
        add_header Cache-Control "no-cache" always;
    }
}
```

- [ ] **Step 3: Sanity-check the config parses**

The config cannot be validated standalone (it is a fragment), so check it in
place against the real image:

```bash
docker run --rm -v "$PWD/web/default.conf:/etc/nginx/conf.d/default.conf:ro" \
  nginx:alpine-slim nginx -t
```
Expected: `syntax is ok` and `test is successful`.

- [ ] **Step 4: Commit**

```bash
git add web/
git commit -m "feat: add web page and nginx server configuration"
```

---

### Task 4: Dockerfile

**Files:**
- Create: `Dockerfile`
- Create: `.dockerignore`

**Interfaces:**
- Consumes: `web/index.html`, `web/default.conf`, the crate.
- Produces: an image serving the simulation on port 80.

- [ ] **Step 1: Write `.dockerignore`**

```
target
/home/.build
.git
.gitignore
docs
.superpowers
*.md
!README.md
```

`Cargo.lock` must **not** be listed — the build reads it to derive the
wasm-bindgen CLI version.

- [ ] **Step 2: Write the `Dockerfile`**

```dockerfile
# syntax=docker/dockerfile:1.7
#
# Two stages: build the browser bundle, then serve it from stock nginx.
#
#   docker build -t boids .
#   docker run --rm -p 8080:80 boids
#
# The first build compiles all of Bevy for wasm and takes several minutes.
# BuildKit cache mounts make subsequent source-only rebuilds fast.
FROM rust:1.98.1-slim-trixie AS build

# The slim image ships neither curl nor CA certificates.
RUN apt-get update \
 && apt-get install -y --no-install-recommends curl ca-certificates \
 && rm -rf /var/lib/apt/lists/*

RUN rustup target add wasm32-unknown-unknown

WORKDIR /src

# The wasm-bindgen CLI must match the wasm-bindgen *crate* exactly or the
# generated glue does not match the module. Derive the version from Cargo.lock
# rather than pinning it twice, so the two cannot drift. A version with no musl
# release tarball fails the build loudly instead of silently using a mismatch.
#
# The tarball's hash cannot be pinned here (the version floats with the lock),
# so verification uses the release's own published .sha256sum. Download and
# verify BEFORE extracting — never pipe an unverified tarball into tar.
COPY Cargo.lock ./
RUN WB="$(grep -A1 'name = "wasm-bindgen"' Cargo.lock | grep '^version' | head -1 | cut -d'"' -f2)" \
 && echo "wasm-bindgen crate version from Cargo.lock: ${WB}" \
 && URL="https://github.com/rustwasm/wasm-bindgen/releases/download/${WB}/wasm-bindgen-${WB}-x86_64-unknown-linux-musl.tar.gz" \
 && curl -fsSL -o /tmp/wb.tar.gz "${URL}" \
 && curl -fsSL -o /tmp/wb.sha256sum "${URL}.sha256sum" \
 && echo "$(awk '{print $1}' /tmp/wb.sha256sum)  /tmp/wb.tar.gz" | sha256sum -c - \
 && tar xzf /tmp/wb.tar.gz --strip-components=1 -C /usr/local/bin \
      "wasm-bindgen-${WB}-x86_64-unknown-linux-musl/wasm-bindgen" \
 && rm /tmp/wb.tar.gz /tmp/wb.sha256sum \
 && wasm-bindgen --version

COPY Cargo.toml ./
COPY src ./src
COPY web ./web

# RUSTFLAGS is mandatory, not tuning: getrandom is in the graph via Bevy's own
# ahash (through winit) and uuid (through bevy_asset), so the wasm build does
# not compile without a backend selected. This is Bevy's dependency, not ours.
RUN --mount=type=cache,id=boids-registry,target=/usr/local/cargo/registry \
    --mount=type=cache,id=boids-git,target=/usr/local/cargo/git \
    --mount=type=cache,id=boids-target,target=/src/target \
    RUSTFLAGS='--cfg getrandom_backend="wasm_js"' \
    cargo build --lib --profile wasm-release --target wasm32-unknown-unknown \
 && wasm-bindgen --target web \
      --remove-name-section --remove-producers-section \
      --out-dir /dist \
      target/wasm32-unknown-unknown/wasm-release/boid_flocking_v2.wasm

# Pre-compress once here rather than per request in nginx. -k keeps the
# originals, which gzip_static needs as the fallback for clients that do not
# send Accept-Encoding: gzip.
RUN cp web/index.html /dist/ \
 && gzip -9 -k /dist/boid_flocking_v2_bg.wasm /dist/boid_flocking_v2.js /dist/index.html \
 && ls -lh /dist


FROM nginx:alpine-slim

COPY --from=build /dist /usr/share/nginx/html
COPY web/default.conf /etc/nginx/conf.d/default.conf

EXPOSE 80

# wget is present in nginx:alpine-slim (curl is not), so this adds no packages.
HEALTHCHECK --interval=30s --timeout=3s --start-period=5s \
  CMD wget -q --spider http://127.0.0.1/ || exit 1
```

**Note:** the `cargo build` and `wasm-bindgen` steps share one `RUN` because
the `target/` cache mount does not persist between `RUN` instructions — split
them and `wasm-bindgen` will not find the `.wasm`.

- [ ] **Step 3: Build the image**

```bash
docker build -t boids .
```
Expected: success. The first run takes several minutes.

If the build fails on the wasm-bindgen version lookup, print what the `grep`
produced — `Cargo.lock` format changes would break the extraction, and it must
fail loudly rather than fall back to a guess.

- [ ] **Step 4: Verify the image**

```bash
docker image inspect boids --format '{{.Size}}' | awk '{printf "%.1f MB\n", $1/1024/1024}'
```
Expected: under 30 MB.

```bash
docker run -d --rm --name boids-test -p 8080:80 boids
sleep 2
curl -sI localhost:8080/ | head -3
curl -sI -H 'Accept-Encoding: gzip' localhost:8080/boid_flocking_v2_bg.wasm \
  | grep -iE 'content-encoding|content-type|^HTTP'
curl -sI localhost:8080/boid_flocking_v2_bg.wasm \
  | grep -iE 'content-encoding|content-type|^HTTP'
curl -sI localhost:8080/nope | head -1
docker stop boids-test
```

Expected, in order: `200` and `text/html`; `200`, `Content-Encoding: gzip`,
`Content-Type: application/wasm`; `200`, `Content-Type: application/wasm` and
**no** `Content-Encoding` (proving the uncompressed fallback exists); `404`.

Record the actual wasm sizes (raw and `.gz`) in the task report.

- [ ] **Step 5: Commit**

```bash
git add Dockerfile .dockerignore
git commit -m "feat: add two-stage Dockerfile serving the wasm build from nginx"
```

---

### Task 5: Browser verification

**Files:** none — this task produces evidence, not code.

This is the task that would have caught a blank page in the previous cycle, and
the reason it exists as its own gate: everything before it proves the bytes are
served, not that the simulation runs.

- [ ] **Step 1: Start the container**

```bash
docker run -d --rm --name boids-web -p 8080:80 boids
```

- [ ] **Step 2: Load the page and read the console**

Using the Chrome automation tools available in this environment, navigate to
`http://localhost:8080/` and then:

- Read the browser console. **Assert there are no errors and no panics.** A
  Rust panic surfaces as `panicked at ...` via `console_error_panic_hook`.
- Wait for the wasm to initialise (the "loading boids…" element is removed).
- Screenshot the page.

Record in the task report: the console output verbatim, and whether boids are
visible and filling the viewport.

- [ ] **Step 3: Verify parameters take effect**

Load each and screenshot:

- `http://localhost:8080/?boids=200` — visibly sparse.
- `http://localhost:8080/?boids=3000` — visibly dense.
- `http://localhost:8080/?boids=banana` — **still runs**, with a console
  warning naming `boids` and `banana`.
- `http://localhost:8080/?separation-radius=999` — still runs, console warning
  about the invalid configuration, simulation at defaults.

- [ ] **Step 4: Verify the canvas fills the tab and follows a resize**

Resize the browser window and screenshot again. The canvas must fill the new
size and the boids must use the whole area without escaping it — `WorldBounds`
syncs from the window, so this exercises the existing resize path through a
real browser for the first time.

- [ ] **Step 5: Stop the container and report**

```bash
docker stop boids-web
```

Report every screenshot and the console output. **If the page does not render,
say so plainly** — a failed verification reported honestly is the entire value
of this task.

---

### Task 6: Documentation

**Files:**
- Modify: `README.md`
- Modify: `CLAUDE.md`

- [ ] **Step 1: Add a Web / Docker section to `README.md`**

Place it after the existing run instructions. It must cover:

- `docker build -t boids .` and `docker run --rm -p 8080:80 boids`, with a note
  that the first build compiles Bevy for wasm and takes several minutes while
  later builds are cached.
- The actual final image size and the actual raw/gzipped wasm sizes, taken from
  Task 4's measurements — not estimates.
- **Query parameters:** that every CLI flag works as a query parameter without
  the `--` (e.g. `?boids=3000&max-speed=300`), that a bad value warns in the
  console and falls back rather than breaking the page, and that `width` and
  `height` are accepted but ignored because the canvas fills the tab.
- **The no-touch limitation**, stated plainly: on phones and tablets the
  simulation renders and flocks, but tapping does nothing, because pointer
  interaction reads mouse buttons.
- Building the wasm bundle outside Docker, including the mandatory
  `RUSTFLAGS='--cfg getrandom_backend="wasm_js"'`.
- A link to the spec.

- [ ] **Step 2: Add the new invariants to `CLAUDE.md`**

Condensed to one line each, alongside the existing list:

- `RUSTFLAGS=--cfg getrandom_backend="wasm_js"` is mandatory for any wasm
  build; it is Bevy's transitive `getrandom`, not ours.
- The wasm-bindgen CLI version is derived from `Cargo.lock` and must never be
  hard-coded.
- `[lib] crate-type` must keep `rlib` alongside `cdylib` or the tests stop
  linking.
- The canvas's parent must not size itself from its children, or
  `fit_canvas_to_parent` grows it every resize.
- Both the plain and `.gz` file must ship for every pre-compressed asset;
  `gzip_static` needs the original as the fallback.
- Overlays stay HTML, never `bevy_ui`, or `bevy_text` and the default font come
  back into the bundle.
- `width` and `height` are inert on the web.

- [ ] **Step 3: Verify the documented numbers are real**

Re-read Task 4's recorded output and confirm every size quoted in the README
matches it. Then `cargo test` once to confirm nothing broke.

- [ ] **Step 4: Commit**

```bash
git add README.md CLAUDE.md
git commit -m "docs: document the web build, query parameters and Docker image"
```

---

## Self-Review

**1. Spec coverage.**

| Spec section | Task |
| --- | --- |
| `[lib] crate-type`, wasm deps, `wasm-release` profile | 2 |
| `src/params.rs` and its full test list | 1 |
| `src/web.rs` shim, `performance.now()` seeding, console warnings | 2 |
| `run()` web branch: canvas, fit-to-parent, prevent-default | 2 |
| `web/index.html`: parent sizing, loading indicator, hint | 3 |
| nginx `conf.d/default.conf`, `gzip_static`, caching | 3 |
| Dockerfile: version lockstep, checksum, RUSTFLAGS, cache mounts, healthcheck | 4 |
| `.dockerignore` | 4 |
| Container integration checks (curl matrix) | 4 |
| Browser verification | 5 |
| README, CLAUDE.md | 6 |
| Success criteria 1-9 | 4 (1,4,7), 5 (2,3,5,6,9), 1-2 (8) |

No gaps.

**2. Placeholder scan.** No TBD/TODO. Task 6 specifies required contents rather
than final prose, which is correct for documentation whose numbers come from
Task 4's measurements. Task 2 flags two things for the implementer to verify
rather than assume (`js-sys` need, the `const _` crutch) — these are explicit
verification instructions with a recommended resolution, not gaps.

**3. Type consistency.** `config_from_pairs<I>(pairs: I) -> (SimConfig,
Vec<String>)` is defined in Task 1 and consumed in Task 2 with the same
signature. The canvas id `#boids` in Task 2's `run()` matches
`<canvas id="boids">` in Task 3. The wasm-bindgen output names
`boid_flocking_v2.js` / `boid_flocking_v2_bg.wasm` are used consistently in
Tasks 3 (the import), 4 (gzip and the curl checks) — derived from the crate
name `boid-flocking-v2` with hyphens becoming underscores. The parameter names
in Task 1's tests are the `SimConfig` field names in kebab-case, matching the
CLI flags Task 6 documents.
