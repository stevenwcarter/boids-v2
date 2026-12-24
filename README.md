# boid-flocking-v2

A small, self-contained 2D boids flocking simulation built with
[Bevy](https://bevyengine.org) 0.19. Boids steer by three classic Reynolds
rules — separation, alignment, cohesion — plus edge avoidance and a
mouse-driven attract/repel force, and every tunable is a command-line flag
rather than a compile-time constant. It runs as a native desktop window and,
via the wasm/Docker build (see "Web / Docker" below), as a full-tab browser
page — the simulation logic was built from the start to be portable to
WebAssembly without a rewrite (see "WebAssembly readiness" below). The
windowed app has not been visually verified in this environment; the web
build has, in a real browser.

## Demo

[See it in operation](https://boids.javapl.us)

Any of the CLI flags can be passed as query parameters.

## Running

```sh
cargo run
```

Builds and runs a standalone debug binary.

```sh
cargo run --features dev
```

Enables the `dev` feature, which turns on `bevy/dynamic_linking`. Bevy is
linked as a shared library instead of being statically compiled into the
binary, which gives the fastest incremental link during iteration. The
resulting binary is **not standalone**: it depends on the dynamic library
being present alongside it and cannot be copied elsewhere or distributed on
its own. Use this only for local iteration, never for a release artifact.

```sh
cargo run --release
```

Full optimization, `lto = "thin"`, `codegen-units = 1`. This is the
configuration to use for anything resembling a performance measurement.

Any flag from the table below can be appended after `--`, e.g.
`cargo run -- --boids 5000 --seed 42`.

## Web / Docker

The same simulation also builds to WebAssembly and runs as a full-tab browser
page, served by a two-stage Docker image: the build stage compiles the wasm
bundle, the serve stage is stock `nginx:1.31-alpine-slim`.

```sh
docker build -t boids .
docker run --rm -p 8080:80 boids
```

Then open `http://localhost:8080`. The first build compiles all of Bevy for
wasm and takes about 2m20s on this machine; BuildKit cache mounts on the
cargo registry, cargo git and `target` directories make later builds fast as
long as only the source changed.

**Size.** The final image is **17.83 MB uncompressed**
(`docker export <container> | wc -c`). `docker image inspect --format
'{{.Size}}'` can report a smaller number — 12.78 MB was observed here — but
that figure is storage-driver dependent (this install's containerd
snapshotter reports compressed layer bytes), so it is not the number to quote
as "image size". For scale, the base `nginx:1.31-alpine-slim` alone is
12.91 MB uncompressed — most of the image is nginx, not the app. The wasm
ships gzipped at 4.9 MB; decompressed (what a client that cannot accept gzip
would receive) it is 21,812,537 bytes (20.8 MB). `scripts/verify-image.sh`
checks this figure against the image actually built rather than a number
frozen in this file, so it can't go stale the way this exact byte count
would after any change to the compiled wasm.

**Query parameters.** Every flag in the [Configuration](#configuration) table
below works as a URL query parameter with the leading `--` dropped, e.g.
`http://localhost:8080/?boids=3000&max-speed=300`. Parsing never breaks the
page:

- An unparseable value (`?boids=banana`) is warned about by name in the
  browser console, and that field keeps its default — other, valid
  parameters in the same URL still apply.
- A combination that fails `SimConfig::validate()` (e.g.
  `?separation-radius=999`) falls back to `SimConfig::default()` wholesale,
  with a console warning naming the validation error.
- An unknown key is warned about by name and otherwise ignored.
- `width` and `height` are accepted but ignored: the canvas fills the tab
  (`fit_canvas_to_parent`), so honouring a fixed size would fight the
  viewport on the next resize.

The page has been confirmed rendering in a real browser (headless Chromium
against the built container): `init()` resolves, the console is free of
errors and panics, the canvas fills the viewport, and query parameters
visibly change the simulation.

**Link builder.** `/builder.html` is a form for those parameters: a slider and
a number box for each numeric one, a colour picker, a vsync checkbox and a
seed field. It shows the resulting simulation URL with a Copy button, and
"Open simulation" opens it in a new tab. The link carries only the values
that differ from the defaults. Linked settings follow each other so the page
cannot build a link the simulation would throw away (raising separation
radius past perception radius pulls perception up with it; the same for
minimum and maximum speed). The simulation page has a "tune" link in its
bottom-right corner that opens the builder pre-filled with the current URL's
parameters.

The builder is one static file, `web/builder.html`, with no build step. Its
controls are generated from a parameter table embedded in the page;
`tests/builder_page.rs` fails if that table's names or defaults drift from
`SimConfig` or the CLI flags, and `tests/builder_logic.test.mjs` covers the
page's validation, coupling and link-building logic:

```sh
node --test tests/builder_logic.test.mjs
```

**Verifying the image.** `scripts/verify-image.sh` builds the image, starts
it on an unused port, and asserts everything above that a plain `curl`/`cargo
test` gate can't see on its own — gzip-only wasm/js with an `index.html`
plain fallback, `gzip_static`/`gunzip`/`gzip_vary` actually working, the
`try_files` regression this project hit once already staying fixed, the
decompressed byte count matching what's actually shipped, and the image
staying under the 30 MB budget — then tears the container down. CI runs it
against the image it is about to push; run it locally before that:

```sh
scripts/verify-image.sh
```

**CI and deploy.** `.github/workflows/build.yml` runs the format, clippy
(host and wasm), `cargo test` and Node checks on every push to `main`, `v*`
tag and pull request. On a push (never a pull request) it then joins the
tailnet, builds the image, runs `scripts/verify-image.sh` against it, pushes
it to the registry as `boids-v2`, and asks Watchtower to redeploy. It needs
the secrets `TS_OAUTH_CLIENT_ID`, `TS_OAUTH_SECRET`, `DOCKER_USERNAME`,
`DOCKER_PASSWORD` and `WATCHTOWER_HTTP_API_TOKEN`, and the variables
`DOCKER_REGISTRY` (tailnet name), `DOCKER_PUBLIC_REGISTRY` (the name the
deployed container was created from) and `WATCHTOWER_URL` (tailnet origin).

**No touch input.** On phones and tablets the simulation renders and flocks,
but tapping the canvas does nothing. Pointer interaction reads
`MouseButton::Left` / `MouseButton::Right` and cursor position; a touch event
produces neither. This has not been tested on a physical mobile device.

**Building the wasm bundle outside Docker:**

```sh
rustup target add wasm32-unknown-unknown
RUSTFLAGS='--cfg getrandom_backend="wasm_js"' \
  cargo build --lib --profile wasm-release --target wasm32-unknown-unknown
wasm-bindgen --target web --no-typescript \
  --remove-name-section --remove-producers-section \
  --out-dir dist target/wasm32-unknown-unknown/wasm-release/boid_flocking_v2.wasm
```

(`--out-dir /dist` is what the Dockerfile uses, but that's a path in the
build stage's own filesystem where root is a given; on a dev box use a
relative path like `dist` instead, or `/dist` will need root to create.)

The `RUSTFLAGS` is mandatory, not tuning: `getrandom` ends up in the
dependency graph via Bevy's own `ahash` (through `winit`) and `uuid` (through
`bevy_asset`) regardless of anything this crate does, and the build does not
compile for `wasm32-unknown-unknown` without a backend selected. The
`wasm-bindgen` CLI must match the `wasm-bindgen` crate version pinned in
`Cargo.lock` exactly — the Dockerfile derives it from the lockfile for this
reason; do the same by hand when building outside Docker.

See [the design
spec](docs/superpowers/specs/2026-09-13-wasm-docker-deploy-design.md) for the
full nginx configuration, the Dockerfile's version-lockstep and
caching-strategy reasoning, and the complete list of invariants this build
depends on.

## Controls

| Input | Effect |
| --- | --- |
| Left mouse (hold) | Attract nearby boids toward the cursor |
| Right mouse (hold) | Repel nearby boids from the cursor |
| `Space` | Toggle pause |
| `.` (period) | While paused, advance exactly one fixed simulation tick |
| `G` | Toggle the gizmo debug overlay (perception/separation radii, velocity vectors, grid cells, edge margin band) |

Pausing stops `Time<Virtual>`, which zeroes the frame delta both schedules
read: the fixed-tick steering schedule stops accumulating ticks, and per-frame
position integration stops moving anything, so a paused flock is genuinely
frozen. Rendering and input keep running regardless — the pointer, the gizmo
toggle and single-stepping all still work — which is what makes single-stepping
next to the debug overlay useful. Single-stepping advances `Time<Virtual>` by
exactly one fixed tick for one frame, so both steering and position
integration move by exactly one tick's worth before freezing again.

## Configuration

Every flag has a default; none are required. This table is transcribed
directly from `cargo run -- --help` (Bevy 0.19.1, this crate at the commit
that added this README) — if it ever looks stale, regenerate it from
`--help` rather than trusting this file.

| Flag | Default | Meaning |
| --- | --- | --- |
| `--boids <N>` | `1500` | Number of boids to simulate |
| `--width <PX>` | `1280` | Window width in pixels |
| `--height <PX>` | `720` | Window height in pixels |
| `--max-speed <U/S>` | `220` | Maximum speed, world units per second |
| `--min-speed <U/S>` | `80` | Minimum speed, world units per second. Boids never stop |
| `--max-force <U/S²>` | `400` | Maximum steering force per tick, world units per second squared |
| `--perception-radius <U>` | `45` | Neighbours within this distance influence a boid |
| `--separation-radius <U>` | `40` | Neighbours within this distance are actively avoided |
| `--separation-weight <F>` | `2` | Weight of the separation rule |
| `--alignment-weight <F>` | `1` | Weight of the alignment rule |
| `--cohesion-weight <F>` | `0.6` | Weight of the cohesion rule |
| `--edge-margin <U>` | `120` | Width of the band along each edge in which boids turn back |
| `--edge-turn-strength <F>` | `400` | Turn-back force at the wall |
| `--pointer-radius <U>` | `200` | Radius of the mouse pointer's influence |
| `--pointer-strength <F>` | `600` | Strength of the mouse pointer's attract/repel force |
| `--tick-hz <HZ>` | `60` | Fixed simulation rate in Hertz |
| `--boid-size <U>` | `7` | Height of a boid's triangle in world units |
| `--palette-steps <N>` | `16` | Number of discrete colours in the speed ramp |
| `--background <HEX>` | `#0b0e14` | Background colour as RRGGBB hex; `#` and `0x` prefixes are accepted |
| `--seed <U64>` | *(none — clock-derived at startup)* | RNG seed. Same seed ⇒ same initial flock and steering dynamics (see "Determinism" below) |
| `--vsync <BOOL>` | `true` | Cap the frame rate to the display refresh rate (`true`/`false`) |

The seed actually used is reported on every run — printed to stdout natively
(`seed: …`) and logged to the browser console the same way on the web build,
which has no stdout — so a run without `--seed`/`?seed=` can still be
reproduced afterward — subject to the "Determinism" caveat below. An
unparseable `?seed=` (e.g. `?seed=banana`) is treated the same as no `?seed=`
at all: a warning names it, and a fresh seed is chosen rather than silently
pinning the page to the same default seed on every reload.
`SimConfig::validate()` rejects a handful of
nonsensical combinations before the window opens — e.g. `--separation-radius`
greater than `--perception-radius`, `--min-speed` greater than `--max-speed`,
zero `--boids`, or a non-finite value — with a message on stderr and exit code
2, rather than panicking inside a running system.

### Determinism

The seed pins the initial flock (spawn positions, headings, speeds) and the
steering dynamics: `tests/simulation.rs`'s headless tests, which pace ticks
explicitly rather than from a wall clock, are bit-for-bit reproducible for a
given seed. **The windowed binary is not**: position integration
(`integrate_positions` in `src/boid.rs`) runs every rendered frame against the
velocity last computed at the fixed tick rate, so a frame that straddles a
tick boundary integrates the whole frame at the post-tick velocity. The
resulting error is proportional to frame time, negligible frame-to-frame but
accumulating — with `--vsync false`, where frame times vary continuously, two
windowed runs with the same seed will visibly diverge within seconds.
Interpolating rendered position instead of integrating it directly would
remove this, at the cost of a larger scheduling change; see the design spec's
"Why the split" section for the full reasoning.

## Build configuration

Two things in this repo's build setup are easy to misread as accidents:

- **`[profile.dev.package."*"] opt-level = 3` in `Cargo.toml`.** Only this
  crate's own code compiles at `opt-level = 1`; every dependency — Bevy
  included — compiles at full optimization even in a debug build. That makes
  the *first* build noticeably slower, but every build after that gives
  near-release runtime performance for iterative dev work, since Bevy itself
  is doing the heavy lifting each frame.
- **The mold linker config lives in `.cargo/config.toml`, not
  `Cargo.toml`.** Cargo silently ignores a `[target.*]` linker table placed in
  `Cargo.toml` — it only takes effect from `.cargo/config.toml`. (The sibling
  project `bouncing-balls-bevy` has this table in its `Cargo.toml` and has
  therefore never actually used mold, with no warning of any kind. See
  `docs/bevy-learnings.md`.)

## WebAssembly readiness

The wasm build pipeline now exists — see "Web / Docker" above for how to
build and run it. This section is the architectural background: WASM was a
constraint that shaped dependency choices and architecture up front, so that
the wasm target required no rewrite of the simulation when it was added:

- **`2d`-only Bevy feature profile.** `default-features = false, features =
  ["2d"]` keeps `bevy_pbr`, `bevy_ui`, `bevy_text` and `bevy_audio` out of the
  dependency graph and out of the eventual wasm bundle.
- **No asset files.** The mesh is a procedural `Triangle2d`, and the colour
  palette is built from `ColorMaterial` handles at startup — no `AssetServer`
  round-trip is needed in a browser.
- **Explicitly seeded RNG.** All randomness goes through a `ChaCha8Rng` seeded
  from `--seed` (or the wall clock natively); nothing calls `thread_rng()`,
  which would pull in `getrandom` in a way that does not build for
  `wasm32-unknown-unknown` without extra configuration.
- **`clap` and the `dev` feature are gated off wasm.** `clap` is behind
  `cfg(not(target_family = "wasm"))` because a browser has no `argv`, and
  `bevy/dynamic_linking` (behind the `dev` feature) does not exist on wasm.

**What every wasm build needs:** `getrandom` cannot actually be kept out of a
Bevy dependency graph. `ahash` (via `winit`) and `uuid` (via `bevy_asset`)
both pull it in regardless of anything this crate does. So building for
`wasm32-unknown-unknown` needs

```sh
RUSTFLAGS='--cfg getrandom_backend="wasm_js"'
```

set at build time, purely to satisfy Bevy's own transitive dependencies. What
this crate controls is not adding a *second* `getrandom` edge or a second
`rand_core` of its own — verified with `cargo tree -p rand@0.10 --depth 1 -e
normal`. See the design spec's "Invariants this design depends on" section for
the full detail.

## Further reading

- [Design spec](docs/superpowers/specs/2026-09-12-boids-flocking-design.md) —
  architecture, scheduling, the full CLI surface, and the invariants this
  design depends on.
- [Web/Docker design
  spec](docs/superpowers/specs/2026-09-13-wasm-docker-deploy-design.md) — the
  wasm build, the nginx configuration, the Dockerfile, and the invariants that
  design depends on.
- [`docs/bevy-learnings.md`](docs/bevy-learnings.md) — a running log of
  verified Bevy 0.19 API facts and gotchas found while building this project.
