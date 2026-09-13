# WebAssembly Build and Container Deployment — Design

**Date:** 2026-09-13
**Status:** Approved
**Builds on:** `docs/superpowers/specs/2026-09-12-boids-flocking-design.md`

## Purpose

Serve the existing boids simulation as a web page from a small container: a
full-browser-tab canvas, a static `nginx:alpine-slim` image, and a
self-contained multi-stage build.

The simulation itself does not change. The 2026-09-12 design deliberately
constrained dependencies and architecture so this would be possible without
rewriting anything; this document is that plan being cashed in.

## Non-goals

- No change to simulation behaviour, steering, or tuned defaults.
- No touch input. The pointer interaction reads `MouseButton` and
  `cursor_position`, so on phones and tablets the simulation renders and flocks
  but tapping does nothing. This is a stated, documented limitation.
- No server-side anything. The image is static files behind nginx.
- No CI pipeline, no registry push, no orchestration manifests.
- No `bevy_ui`. The loading indicator and controls hint are plain HTML/CSS
  overlays, so the `ui` feature stays out of the bundle.
- No content-hashed filenames. See "Caching" for why, and what it costs.

## Success criteria

1. `docker build -t boids .` succeeds from a clean checkout with no host-side
   build step first.
2. `docker run --rm -p 8080:80 boids` serves a page whose canvas fills the
   browser tab and shows boids flocking.
3. The browser console is free of errors and panics.
4. `curl -sI -H 'Accept-Encoding: gzip' localhost:8080/<wasm>` returns
   `Content-Encoding: gzip` and `Content-Type: application/wasm`.
5. Query parameters change the simulation: `?boids=3000` visibly differs from
   `?boids=200`.
6. A malformed parameter (`?boids=banana`) still produces a running page, with
   a console warning naming the offending parameter.
7. The final image is under 30 MB uncompressed, measured as
   `docker export <container> | wc -c` — not `docker image inspect
   --format '{{.Size}}'`, which reports storage-driver-dependent (often
   compressed) bytes and understates real content size on installs using the
   containerd snapshotter.
8. `cargo test` still passes and `cargo clippy --all-targets -- -D warnings`
   and `cargo fmt --all --check` are still clean on the host build.
9. Resizing the browser window resizes the simulation world; boids continue to
   use the full area and do not escape it.

---

## Verified facts this design rests on

Checked before writing, not recalled:

| Fact | How verified |
| --- | --- |
| `nginx:alpine-slim` is built `--with-http_gzip_static_module` | `docker run --rm nginx:alpine-slim nginx -V` |
| `application/wasm wasm;` is already in that image's `mime.types` | `grep -i wasm /etc/nginx/mime.types` in the image |
| Image is nginx 1.31.5, 7.9 MB compressed | as above; Docker Hub tag API |
| `wasm-bindgen-0.2.128-x86_64-unknown-linux-musl.tar.gz` and its `.sha256sum` exist | HTTP 200 on both |
| Our `Cargo.lock` pins `wasm-bindgen 0.2.128` | `grep -A1 'name = "wasm-bindgen"' Cargo.lock` |
| `rust:1.98.1-slim-trixie` exists and matches the local toolchain | Docker Hub tag API; `rustc --version` |
| `Window::canvas: Option<String>`, `fit_canvas_to_parent: bool`, `prevent_default_event_handling: bool` | `bevy_window-0.19.1/src/window.rs:248-266` |

Two consequences worth stating, because the sibling project
`~/src/bevy/bouncing-balls-bevy` gets both wrong:

- Its `nginx.conf` declares `application/wasm` in a `types { }` block **twice**.
  Modern nginx already knows the type; both blocks are redundant.
- It sets `daemon off;` in the config *and* overrides `CMD ["nginx"]`. The
  official image's entrypoint already runs `nginx -g "daemon off;"`. Keeping
  the stock entrypoint and not setting `daemon` is simpler and keeps the
  image's signal handling and template processing intact.

---

## Crate configuration

### Library shape

```toml
[lib]
crate-type = ["cdylib", "rlib"]
```

`cdylib` is what `wasm-bindgen` post-processes; `rlib` keeps the binary target
and the existing 107 tests linking. Both are required — dropping `rlib` breaks
`cargo test`.

### wasm-only dependencies

```toml
[target.'cfg(target_family = "wasm")'.dependencies]
wasm-bindgen = "0.2.128"
console_error_panic_hook = "0.1"
web-sys = { version = "0.3", features = [
    "Window", "Location", "UrlSearchParams", "Performance", "console",
] }
```

`wasm-bindgen` is pinned to the version already in `Cargo.lock` as a transitive
dependency of Bevy, so declaring it directly cannot introduce a second copy.
The build verifies the CLI matches — see "Version lockstep".

`console_error_panic_hook` turns an opaque `unreachable executed` into a real
Rust panic message with a location. It runs before the abort under
`panic = "abort"`.

`web-sys` features are the minimum for reading `window.location.search` and
`performance.now()`. Adding features is not free — each one expands generated
bindings — so the list stays explicit and short.

### The wasm release profile

```toml
[profile.wasm-release]
inherits = "release"
opt-level = "z"
lto = true
codegen-units = 1
panic = "abort"
```

Measured on a comparable Bevy app in `~/src/bevy/wasm-arena`: `release` 41.6 MB;
`wasm-release` 48.4 MB raw (fat LTO inlines, producing longer symbols);
`release` + section stripping 24.0 MB; **`wasm-release` + section stripping
16.6 MB**. Fat LTO only pays off once the name section is dropped, because that
section is roughly two-thirds of the raw binary.

This project should land smaller — it is 2d-only with no `bevy_pbr`, `bevy_ui`,
`bevy_text` or `bevy_audio`.

The cost of `--remove-name-section` is unsymbolicated Rust frames in browser
stack traces. Dropping the two `--remove-*` flags restores them while
debugging.

---

## The wasm entry point

`src/main.rs`'s wasm arm is currently `fn main() {}` — a deliberate no-op stub
added so the binary target would compile for wasm. It is not the entry point
and never was. This design adds the real one.

### `src/params.rs` — new, platform-free

The parsing logic lives here rather than in the wasm module, so it is testable
on the host. This mirrors how `cli.rs` is a thin `clap` layer over a
platform-free `SimConfig`.

```rust
/// Build a `SimConfig` from URL query pairs.
///
/// Never fails. An unknown key, an unparseable value, or a value that makes
/// the configuration invalid produces a warning and leaves that field at its
/// default, because a running simulation with a warning beats a blank page.
pub fn config_from_pairs<I>(pairs: I) -> (SimConfig, Vec<String>)
where
    I: IntoIterator<Item = (String, String)>;
```

Key names are the CLI flag names without the leading `--`: `boids`,
`max-speed`, `separation-radius`, `tick-hz`, `seed`, and so on — one name per
tunable, so the web surface and the CLI surface cannot drift in naming.

`width` and `height` are **accepted and ignored on the web**, with a warning.
The canvas size is owned by the browser viewport via `fit_canvas_to_parent`, so
honouring them would produce a canvas that disagrees with `WorldBounds` on the
very next frame.

After per-field parsing, the assembled config is run through the existing
`SimConfig::validate()`. If it fails — for example `?separation-radius=999`
exceeding `perception_radius` — the whole config falls back to
`SimConfig::default()` with a warning naming the validation error. The page
always runs.

### `src/web.rs` — new, `#[cfg(target_family = "wasm")]`

A thin shim. It carries no logic of its own:

1. `console_error_panic_hook::set_once()`
2. Read `window.location.search` into `UrlSearchParams`, collect it into
   `(String, String)` pairs.
3. `params::config_from_pairs(...)`, logging each returned warning with
   `web_sys::console::warn_1`. **Not Bevy's `warn!`** — parsing happens before
   `run()` builds the `App`, so `LogPlugin` does not exist yet and a `warn!`
   at this point goes nowhere. This is why `web-sys` needs the `console`
   feature.
4. Seed: if `?seed=` was absent, derive one from `performance.now()` so each
   page load differs. With `?seed=` present, use it verbatim — the page is then
   reproducible, which is the same guarantee the native binary gives at fixed
   frame pacing.
5. Call `crate::run(config)`.

Exposed as `#[wasm_bindgen(start)]`, so it runs automatically when the module
initialises and `index.html` needs no explicit call beyond `init()`.

### `run()` gains a web branch

`run()` stays the single entry point for both targets. Under
`#[cfg(target_family = "wasm")]` the primary window gains:

```rust
canvas: Some("#boids".to_owned()),
fit_canvas_to_parent: true,
prevent_default_event_handling: false,
```

- `canvas` is a CSS selector, so the app mounts into the existing element
  rather than creating one.
- `fit_canvas_to_parent` is what actually makes the simulation fill the tab: it
  resizes the canvas *backing store* to the parent, so the render is crisp
  rather than a CSS-stretched low-resolution buffer. `WorldBounds` already
  syncs from the window each frame, so the simulation world follows
  automatically and success criterion 9 falls out of existing code.
- `prevent_default_event_handling` defaults to **true**, which swallows F5,
  Ctrl+R and F12 whenever the canvas has focus. On a full-tab page that is
  hostile, so it is turned off. Space still reaches the app; with
  `overflow: hidden` on the page there is nothing for it to scroll.
- **The same flag also gates the `contextmenu` event**, not just the keys
  above -- confirmed against
  `winit-0.30.13/src/platform_impl/web/web_sys/canvas.rs:434-441`, where
  `on_context_menu` calls `event.prevent_default()` behind the identical
  `prevent_default` cell. Turning the flag off (as this design does) means
  winit stops suppressing the browser's native right-click menu, which
  breaks "right-drag repel" until the page itself prevents `contextmenu` --
  see `web/index.html`'s listener.

`resolution` is not set on the web path — the canvas is sized by CSS and the
parent element.

---

## The page

`web/index.html`, hand-written, no framework.

```
<div id="boids-parent">      position: fixed; inset: 0
  <canvas id="boids">        display: block; width/height 100%
</div>
<div id="loading">           centred; removed by JS after init()
<div id="hint">              corner overlay; CSS-fades out after 5s
```

**The parent element must not derive its size from its children.** Bevy's own
documentation warns that such a parent creates a feedback loop in which the
canvas grows on every resize. `position: fixed; inset: 0` sizes the parent from
the viewport alone, which breaks the loop.

`html, body { margin: 0; overflow: hidden; background: #0b0e14; }` — the
background matches the simulation's default clear colour so there is no flash
of white before the first frame.

The controls hint lists: drag to attract, right-drag to repel, Space to pause,
`.` to step, `G` for the debug overlay. It is `pointer-events: none` so it
cannot intercept a drag, and fades via a CSS animation with no JS timer.

The module script is minimal:

```html
<script type="module">
  import init from './boid_flocking_v2.js';
  init().then(() => document.getElementById('loading')?.remove())
        .catch((e) => { /* show the error in the loading element */ });
</script>
```

The `catch` matters: a wasm that fails to instantiate otherwise leaves
"loading boids…" on screen forever with the real error only in the console.

---

## nginx configuration

Only `conf.d/default.conf` is replaced. The image's own `nginx.conf` is left
alone, which keeps its entrypoint, signal handling and template processing
intact — and is a smaller change than the sibling project's whole-file
override.

```nginx
server {
    listen 80;
    server_name _;
    root /usr/share/nginx/html;
    index index.html;

    server_tokens off;
    gzip_static always;
    gunzip on;

    location / {
        add_header Cache-Control "no-cache" always;
    }
}
```

`gzip_static always` serves the pre-compressed `.gz` unconditionally — for
*every* request, regardless of the client's `Accept-Encoding` header — rather
than nginx's more common `gzip_static on`, which falls back to a plain
original when the client can't accept gzip. There is no plain original to
fall back to: the wasm and js ship `.gz`-only (see "Invariants," #5).
`gunzip on` is what makes that safe: for the rare client that cannot decode
gzip, it decompresses the stored `.gz` on the fly. Compression itself still
happens once at image build time, not per request.

**`try_files $uri $uri/ =404;` must not be reintroduced into this `location`
block.** `try_files` stats the *plain* `$uri` itself before the static
content handler gets a chance to substitute `$uri.gz`, so with the wasm and
js shipped gzip-only it 404s them outright — regardless of what
`Accept-Encoding` says — rather than falling through to `gzip_static`/
`gunzip` (verified against the running container). Leaving `try_files` out
lets the default static handler resolve the request and transparently check
for the `.gz`, which is exactly what `gzip_static always` needs. A request
for a path missing in both plain and `.gz` form still 404s via that default
handler; a directory with no index file returns 403, since `autoindex` is
off (also verified in a running container).

No `types { }` block: the image already maps `.wasm` to `application/wasm`.
No `daemon off;`: the official entrypoint supplies it.

### Caching

`Cache-Control: no-cache` means "revalidate before reusing", not "do not
cache". nginx serves `ETag` and `Last-Modified` by default, so a repeat visitor
gets a 304 and re-downloads nothing while a redeploy is picked up immediately.

The alternative — long `max-age` — requires content-hashed filenames to avoid
serving a stale wasm after redeploy. Hashing is not worth the build complexity
for a single-page demo, and a stale simulation is a worse failure than one
extra conditional request. Revisit if this is ever put behind a CDN.

---

## Dockerfile

```dockerfile
# syntax=docker/dockerfile:1.7
FROM rust:1.98.1-slim-trixie AS build
```

**Stage 1 — build**

1. `apt-get install --no-install-recommends curl ca-certificates` (the slim
   image has neither), then `rustup target add wasm32-unknown-unknown`.
2. **Version lockstep.** Copy `Cargo.lock` alone, read the `wasm-bindgen`
   version out of it — a `[ -n "$WB" ] || exit 1` guard fails the build
   loudly if that grep comes back empty, rather than silently constructing a
   broken download URL — then download
   `wasm-bindgen-<V>-x86_64-unknown-linux-musl.tar.gz` plus its published
   `.sha256sum`, verify, *then* extract. Never pipe an unverified tarball into
   `tar`. Deriving the version from the lockfile rather than pinning it twice
   means the CLI can never drift from the crate — the single most common wasm
   build failure. A version with no musl release fails the build loudly. The
   release asset is hardcoded to `x86_64-unknown-linux-musl`; building this
   image on or for arm64 will need a `TARGETARCH` branch here to select the
   matching wasm-bindgen release asset — not implemented.
3. Copy the source, then:
   ```
   RUSTFLAGS='--cfg getrandom_backend="wasm_js"' \
     cargo build --lib --profile wasm-release --target wasm32-unknown-unknown
   ```
   The `RUSTFLAGS` is **mandatory**, not optional tuning: `getrandom` is in the
   graph via Bevy's own `ahash` (through `winit`) and `uuid` (through
   `bevy_asset`), regardless of this crate's own dependency hygiene. Without
   the cfg, the build fails to compile for `wasm32-unknown-unknown`.
4. `wasm-bindgen --target web --no-typescript --remove-name-section
   --remove-producers-section --out-dir /dist <wasm>`. `--no-typescript`
   means no `.d.ts` files ship; nothing in this project consumes them.
5. Copy `web/index.html` into `/dist`, then `gzip -9 -k` it, keeping the
   plain original alongside the `.gz` (see "Invariants," #5). Then
   `gzip -9` — no `-k` — the `.wasm` and `.js`: those two ship gzip-only, so
   there is no plain copy left on disk for either.

BuildKit cache mounts on `/usr/local/cargo/registry`, `/usr/local/cargo/git`
and `/src/target` make rebuilds after a source-only change fast. The first
build compiles all of Bevy for wasm and will take several minutes.

**Stage 2 — serve**

```dockerfile
FROM nginx:1.31-alpine-slim
COPY --from=build /dist /usr/share/nginx/html
COPY web/default.conf /etc/nginx/conf.d/default.conf
EXPOSE 80
```

The base image is pinned to `nginx:1.31-alpine-slim` rather than the
floating `alpine-slim` tag used during exploration (see "Verified facts"),
so a later rebuild cannot silently land on a different nginx minor version.

No `CMD` override — the base image's entrypoint is correct.

A `HEALTHCHECK` is included. Verified in the image: `wget` is present at
`/usr/bin/wget` (`curl` is not), so the probe is

```dockerfile
HEALTHCHECK --interval=30s --timeout=3s --start-period=5s \
  CMD wget -q --spider http://127.0.0.1/ || exit 1
```

No package is added to the final image for this.

### `.dockerignore`

`target/`, `.git/`, `docs/`, `.superpowers/`, `*.md`. The sibling project
ignores only `target`, so its build context carries the entire git history.
`Cargo.lock` must **not** be ignored — the build reads it for the wasm-bindgen
version.

---

## Testing strategy

The honest split: the parameter layer is unit-testable, and everything else is
verified by building the image and loading the page.

### Unit tests — `src/params.rs`, run on the host

- No parameters yields exactly `SimConfig::default()` (modulo `seed`).
- Each tunable parses and overrides its default; assert on a representative
  sample across the integer, float and boolean flags rather than all 21.
- An unknown key produces a warning naming the key, and does not alter the
  config.
- An unparseable value (`boids=banana`) warns, names the key, and leaves that
  field default.
- `width` and `height` warn that they are ignored on the web.
- A parameter set that fails `SimConfig::validate()` — e.g.
  `separation-radius=999` — returns `SimConfig::default()` and a warning
  containing the validation error text.
- Warnings are returned, not printed, so the tests assert on them directly.

### Integration — the container

Scripted and run by the implementer, with real output recorded:

1. `docker build` succeeds from a clean context.
2. Final image size under 30 MB, measured via `docker export <container> |
   wc -c` (uncompressed content), not `docker image inspect
   --format '{{.Size}}'`, which is storage-driver dependent — on installs
   using the containerd snapshotter it reports compressed layer bytes and
   understates real content size.
3. `curl -sI localhost:8080/` → 200, `Content-Type: text/html`.
4. `curl -sI -H 'Accept-Encoding: gzip' .../<wasm>` → `Content-Encoding: gzip`,
   `Content-Type: application/wasm`.
5. The same URL **without** `Accept-Encoding: gzip` → 200 and no
   `Content-Encoding`. This no longer proves a stored plain original exists —
   the wasm ships gzip-only, so there isn't one. The 200 instead comes from
   `gunzip on` decompressing the `.gz` on the fly for a client that (per its
   request) cannot accept gzip. The assertion that now matters is the body
   length: it must come back as the full decompressed size (21,812,537 bytes
   at the time of writing; this number moves whenever the compiled wasm
   does, which is why `scripts/verify-image.sh` derives it from the image
   under test — by gunzipping the `.gz` actually shipped — rather than
   hardcoding it), not the roughly 4.9 MB compressed size. A mislabelled or
   misconfigured gzip response — served straight off disk with the wrong
   headers — would also return 200 with no `Content-Encoding`, just with the
   compressed bytes read verbatim: silent corruption that a status-code-only
   check would never catch. That is the failure mode this check exists to
   catch.
6. `curl -sI` a missing path → 404, not the index.

### Browser verification

Docker and Chrome automation are both available on this machine, so the page is
actually loaded, not merely served:

- Navigate to the running container.
- Read the console; assert no errors and no panics.
- Screenshot, confirming boids are visible and fill the viewport.
- Load `?boids=200` and `?boids=3000` and confirm the difference is visible.
- Load `?boids=banana` and confirm the page still runs and the console carries
  the warning.

This closes the visual-verification gap left open by the 2026-09-12 work, where
no display was available.

---

## Invariants this design depends on

Additions to the list in the 2026-09-12 spec.

1. **`RUSTFLAGS=--cfg getrandom_backend="wasm_js"` is mandatory for any wasm
   build of this crate.** It is Bevy's transitive `getrandom`, not ours, so no
   amount of dependency hygiene here removes the requirement. Anyone adding a
   wasm build path must carry the flag.
2. **The wasm-bindgen CLI must match the `wasm-bindgen` crate exactly.** The
   build derives the CLI version from `Cargo.lock` so this cannot silently
   drift. Do not hard-code the version in the Dockerfile.
3. **`crate-type` must keep `rlib` alongside `cdylib`**, or the binary target
   and the whole test suite stop linking.
4. **The canvas's parent must not size itself from its children.** Bevy warns
   that this makes `fit_canvas_to_parent` grow the canvas every resize.
   `position: fixed; inset: 0` is what prevents it.
5. **`index.html` ships both plain and `.gz`; the wasm and js ship `.gz`
   only.** `index.html` is tiny (2 KB, nil saving) and nginx's `index
   index.html;` internal redirect expects the plain file to exist, so it
   keeps both. The wasm and js are gzip-only — `gzip_static always` serves
   the `.gz` unconditionally and `gunzip on` decompresses on the fly for the
   rare client that cannot accept gzip — because shipping raw originals for
   assets that large would nearly double the image size for no benefit.
6. **The overlays stay HTML, not `bevy_ui`.** Adding `bevy_ui` would pull
   `bevy_text` and the default font back into the bundle, undoing the feature
   trimming the 2026-09-12 design paid for.
7. **`width` and `height` are inert on the web.** The viewport owns the canvas
   size; honouring them would fight `fit_canvas_to_parent` and desync
   `WorldBounds`.

---

## Deliverables

1. `web/index.html`, `web/default.conf`.
2. `Dockerfile`, `.dockerignore`.
3. `src/params.rs` (platform-free, unit-tested), `src/web.rs` (wasm shim).
4. `Cargo.toml`: `[lib] crate-type`, wasm dependencies, `wasm-release` profile.
5. `run()` web branch in `src/lib.rs`.
6. `README.md`: a Web/Docker section covering build, run, query parameters, the
   image size, and the no-touch limitation.
7. `CLAUDE.md`: the new invariants above, condensed.
