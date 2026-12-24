# boid-flocking-v2

A 2D boids flocking simulation built with Bevy 0.19.1. It's a library crate
(`boid_flocking_v2`) plus a thin CLI binary, structured so the simulation
logic can be tested headlessly and, via the wasm/Docker build (see README's
"Web / Docker"), compiled to WebAssembly and served as a browser page.

## Bevy feature profile — do not widen it casually

```toml
bevy = { version = "0.19.1", default-features = false, features = ["2d"] }
```

Do not add `ui`, `3d` or `audio`. In Bevy 0.19, `ui` is no longer implied by
`2d` (that changed from 0.18) — so adding a HUD or an FPS counter means
deliberately opting `bevy_ui` + `bevy_text` + the default font back into the
build and the eventual wasm bundle, not a free addition. If a feature seems to
need one of these, that's a design conversation, not a one-line change.

## Invariants this design depends on

Full detail and rationale:
[`docs/superpowers/specs/2026-09-12-boids-flocking-design.md`](docs/superpowers/specs/2026-09-12-boids-flocking-design.md#invariants-this-design-depends-on)
(items 1-11) and
[`docs/superpowers/specs/2026-09-13-wasm-docker-deploy-design.md`](docs/superpowers/specs/2026-09-13-wasm-docker-deploy-design.md#invariants-this-design-depends-on)
(items 12-19).
Condensed, including three discovered after a spec was written:

1. `SpatialGrid` cell size ≥ perception radius (enforced by construction, pinned by a grid-vs-naive property test).
2. The steering pass reads only `SpatialGrid`, never other entities' components — that's what permits `par_iter_mut`.
3. This crate's own randomness adds no `getrandom` edge and exactly one `rand_core` (`cargo tree -p rand@0.10 --depth 1 -e normal`).
4. No dependency requires an asset file at runtime — the wasm bundle stays code-only.
5. `clap` and `bevy/dynamic_linking` are gated off wasm; neither builds for `wasm32-unknown-unknown`.
6. Palette material assignment is change-detection-gated via `PaletteIndex`; an unconditional `MeshMaterial2d` write marks every boid changed every frame.
7. The triangle mesh points along `+Y`; the heading rotation subtracts `FRAC_PI_2` to compensate.
8. **The three steering rules must stay in commensurate (velocity) units.** `separation`, `alignment` and `cohesion` all return a Reynolds-form desired-velocity-minus-current-velocity, bounded by roughly `2 * max_speed`. An earlier version returned `separation` in `1/length` units, which made its weight incomparable to the other two and let boids overlap regardless of `separation_weight` — see the Task 13 entry in `docs/bevy-learnings.md`.
9. **`integrate_positions` must be registered exactly once** against the production `App` (currently in `SimulationPlugin::build`, in `FrameSet::Integrate`). A duplicate registration double-integrates every boid's position per frame.
10. **`SimulationPlugin` must stay free of anything needing `AssetPlugin` or `InputPlugin`** (i.e. no `render`/`input`/`debug` systems). That's what lets `tests/simulation.rs` pair it with bare `MinimalPlugins` and run headlessly; `run()` layers rendering, input and the debug overlay on top for the windowed app.
11. **Pause is enforced through `Time<Virtual>`, not a `run_if` on `integrate_positions`.** `boid::sync_pause_state` mirrors `SimPaused` onto `Time<Virtual>` in `First` (before `TimeSystems`); `boid::apply_step_request` forces one fixed timestep of `Time<Virtual>` delta in `RunFixedMainLoopSystems::BeforeFixedMainLoop` for a single step. Do **not** "simplify" this to `.run_if(simulation_should_run)` directly on `integrate_positions` — `RunFixedMainLoop` (and `StepOnce`'s consumption inside it) always runs before `Update` in the same frame, so by the time such a condition was evaluated, a single-step request would already be cleared and nothing would move. See `docs/bevy-learnings.md`'s "`run_if` on a system in `Update` cannot gate pause consistently with a `FixedUpdate` step request" entry for the full diagnosis.
12. `RUSTFLAGS=--cfg getrandom_backend="wasm_js"` is mandatory for any wasm build; it is Bevy's transitive `getrandom`, not ours.
13. The wasm-bindgen CLI version is derived from `Cargo.lock` and must never be hard-coded — the CLI and the crate must match exactly.
14. `[lib] crate-type` must keep `rlib` alongside `cdylib`, or the binary target and the entire test suite stop linking.
15. The canvas's parent must not size itself from its children, or `fit_canvas_to_parent` grows it on every resize.
16. `index.html` and `builder.html` ship plain **and** gzipped; the wasm and js ship **gzip-only**, served via `gzip_static always` + `gunzip on`. Do not add `try_files` back to that location — it stats the plain `$uri` before the static handler can substitute `$uri.gz`, which makes gz-only assets 404 unconditionally.
17. Overlays stay HTML, never `bevy_ui`, or `bevy_text` and the default font return to the bundle.
18. `width` and `height` are inert on the web.
19. **`cargo clippy --all-targets` on the host does not compile `#[cfg(target_family = "wasm")]` code at all**, so `src/web.rs` is invisible to the lint gate — a real `collapsible_if` in it passed the host gate and was only caught by running clippy against the wasm target (see `## Commands` for the invocation). Run both; neither alone covers the whole crate.

## The link builder's parameter table

`web/builder.html` generates its controls from a pipe-delimited table inside
the page (`<script type="text/plain" id="param-table">`). That table is a
second transcription of the parameter names and defaults, so
`tests/builder_page.rs` checks it against `SimConfig::default()`, the CLI
flag list and `SimConfig::validate()`. When adding, renaming or re-defaulting
a tunable, update the table row in the same change; the test fails until you
do. The page's `floor`/`ceil` columns and its two coupled pairs
(`separation-radius`/`perception-radius`, `min-speed`/`max-speed`) exist
because an invalid combination makes the web build discard **every**
parameter — a new cross-field rule in `validate()` needs a matching rule in
the page's `BuilderLogic.couple`. Design:
[`docs/superpowers/specs/2026-12-23-link-builder-design.md`](docs/superpowers/specs/2026-12-23-link-builder-design.md).

## Randomness

Never use `thread_rng()`. All randomness goes through the `SimRng` resource
(a `ChaCha8Rng` seeded from `--seed` or, natively, the wall clock). This is
what keeps `--seed` reproducible and keeps the dependency graph wasm-safe.

## Pure modules stay pure

`spatial.rs`, `config.rs`, and the rule half of `flocking.rs` (`separation`,
`alignment`, `cohesion`, `edge_steer`, `pointer_force`, `clamp_speed`) take no
ECS system types — no `Query`, `Res`, `Commands`, etc. That's what lets them
be unit-tested as plain functions over plain data. New logic belongs in a
pure function first; wire it into a Bevy system only at the call site.

## Commands

```sh
cargo test
cargo clippy --all-targets -- -D warnings
cargo fmt --all --check
cargo run --features dev
node --test tests/builder_logic.test.mjs
```

The last line is not run by `cargo test`. It covers the DOM-free logic block
of `web/builder.html` (the link builder page) and needs only Node itself: no
`package.json`, no dependencies. Keep it that way.

**Also run clippy against the wasm target.** The host invocation above never
compiles `src/web.rs` (it's `#[cfg(target_family = "wasm")]`), so it cannot
lint it — this is how a real `collapsible_if` in `src/web.rs` once passed a
clean host gate. Neither invocation alone covers the whole crate:

```sh
RUSTFLAGS='--cfg getrandom_backend="wasm_js"' \
  cargo clippy --target wasm32-unknown-unknown --all-targets -- -D warnings
```

**Run `cargo fmt --all` before committing.** There is no pre-commit hook in
this repo — hand-formatting has already caused one commit to fail the fmt
gate. Don't assume a hook will catch it.

**After touching the Dockerfile, `web/`, or anything in the invariants list
above, run `scripts/verify-image.sh`.** CI (`.github/workflows/build.yml`) runs the same script against the image it
is about to push, but only after a push to `main`; locally it's the only
thing that actually builds the image, starts it, and checks the gzip-only
assets, `gzip_static`/`gunzip`/`gzip_vary`, the `try_files` regression (item
16), and the decompressed byte count against what's really shipped — the
`cargo` commands above never touch any of that.

## Bevy learnings

[`docs/bevy-learnings.md`](docs/bevy-learnings.md) is a running log of
verified Bevy 0.19 API facts and gotchas discovered while building this
project (cite a registry source or a compiler error you actually saw — no
recollections). **Append to it** whenever you hit a non-obvious API behavior,
rather than letting the finding live only in a commit message.
