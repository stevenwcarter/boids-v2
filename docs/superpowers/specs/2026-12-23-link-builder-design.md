# Link builder page — design

Date: 2026-12-23

## Intent

The web build accepts every simulation tunable as a URL query parameter, but
the only way to use that today is to hand-write a query string from the README
table. There is no tuning panel. A **link builder** page gives people sliders
and inputs for the parameters, opens the simulation in a new tab with the
chosen values, and shows a copyable link for sharing.

## Goals

- A static page, `web/builder.html`, served at `/builder.html` next to the sim.
- A control for each of the 19 parameters the web build honours (every CLI
  flag except `width`/`height`, which are inert on the web — invariant 18).
- An "Open simulation" action that opens the sim in a new tab with the chosen
  parameters.
- A read-only field showing the same URL, with a Copy button.
- A persistent "tune" link on the sim page that opens the builder pre-filled
  with the sim's current query parameters.
- The builder cannot produce a link the sim would reject.
- The builder's parameter names and defaults cannot silently drift from
  `SimConfig`.

## Non-goals

- A live preview of the simulation inside the builder (it would re-download
  and re-initialise the wasm bundle on every change).
- An in-simulation tuning panel; parameters are still applied only at load.
- Presets, saved configurations, or any server-side state.
- Touch-specific work beyond the page being usable at narrow widths.

## Anti-goals

- No Rust, wasm or `bevy_ui` involvement in the page (invariant 17: overlays
  and pages stay HTML). The wasm bundle must be byte-for-byte unaffected.
- No new runtime or dev dependency, no JS toolchain (no `package.json`, no
  bundler), no build step for the page. It is one hand-written file with inline CSS and JS, like `index.html`.
- No change to `web/default.conf`. In particular `try_files` stays out
  (invariant 16).
- The sim's `/` URL and existing shared links keep working unchanged.

## Constraints found in the code

- `params::config_from_pairs` falls back to `SimConfig::default()`
  **wholesale** when the combined config fails `SimConfig::validate()`, with
  only a console warning. The cross-field rules are:
  `separation-radius <= perception-radius`, `min-speed <= max-speed`, and
  `edge-margin < min(width, height) / 2`. `width`/`height` cannot be set on
  the web, so that last limit is always `720 / 2 = 360`.
- `tick-hz` has no upper limit in `validate()`, but an absurd rate makes
  Bevy's `Time::<Fixed>::from_hz` panic on a zero-length timestep, so the
  builder caps it at 1000.
- `boids` and `palette-steps` have no upper limit in `validate()` either; the
  builder caps them at 100000 and 4096 so a typo cannot ask the sim to spawn
  billions of entities.
- Single-field rules: `boids >= 1`, `palette-steps >= 1`, and
  `perception-radius`, `boid-size`, `tick-hz` strictly positive. Everything
  numeric must be finite.
- An unparseable single value is ignored with a warning and the rest still
  apply. `boids` and `palette-steps` parse as `usize`, so `1500.5` is
  unparseable; `seed` parses as `u64`; `vsync` as Rust `bool`
  (`true`/`false`); `background` as 6 hex digits with optional `#`/`0x`. The builder accepts
  the same prefixes when pre-filling and always emits bare lowercase hex.
- With no `seed` key the web build picks a clock-derived seed per load
  (`web.rs`). With one, the flock is reproducible.
- The Dockerfile copies `web/index.html` by name and gzips it with `-k`;
  nginx serves with `gzip_static always` + `gunzip on`.
- `Cargo.lock` has no `serde_json`.

## Approaches considered

1. **One hand-written static page with an embedded parameter table, plus a
   Rust test that reads the page and checks the table against `SimConfig`**
   (chosen). No build step, no bundle impact, fits how `index.html` is
   shipped. Costs a second transcription of names and defaults, which the
   test turns from prose-pinned into machine-checked.
2. **Generate the page (or a `params.json`) from `SimConfig` in the Docker
   build stage.** No duplication at all, but it needs a host-target Rust
   binary built inside a wasm-target build stage, and slider ranges, groups
   and labels are presentation data that do not belong in `SimConfig` anyway.
   Too much machinery for 19 rows.
3. **Build the form in wasm / Bevy.** Rejected outright: it pulls UI code and
   a font into the bundle, against invariant 17 and the feature profile.

The user handed over the how; approach 1 is Claude's call.

## Design

### Files

| File | Change |
| --- | --- |
| `web/builder.html` | New. The whole page: markup, inline CSS, inline JS, parameter table. |
| `web/index.html` | Add the persistent "tune" link and the two lines of script that give it the current query string. |
| `tests/builder_page.rs` | New. Host-only integration test guarding the parameter table. |
| `tests/builder_logic.test.mjs` | New. Dependency-free Node tests for the page's DOM-free logic. |
| `Dockerfile` | Copy and gzip `builder.html` alongside `index.html` (plain **and** `.gz`). |
| `scripts/verify-image.sh` | Assert `/builder.html` is served and ships in both forms. |
| `README.md`, `CLAUDE.md` | Document the page; extend invariant 16's "ships plain and gzipped" to `builder.html`. |

### The parameter table

The table is the single source the page's controls are generated from, and the
thing the Rust test reads. It lives in `builder.html` as a non-executed block:

```html
<script type="text/plain" id="param-table">
key | kind | default | min | max | step | floor | ceil | group | label | hint
boids | int | 1500 | 100 | 10000 | 100 | 1 | | Flock | Boids | Number of boids to simulate
...
</script>
```

One row per line, fields separated by `|` and trimmed, first non-blank line is
the header, blank lines ignored. Pipe-delimited text rather than JSON is a
deliberate call: both the page (`split`) and the Rust test (`split`) can read
it with no parser dependency, and `serde_json` is not in the lock.

Columns:

- `key` — the query parameter name, exactly as `params.rs` matches it.
- `kind` — `int`, `float`, `colour`, `bool` or `seed`.
- `default` — the `SimConfig::default()` value as it would be written in a
  URL (`0b0e14` for the colour, `true` for vsync, empty for seed).
- `min`, `max`, `step` — the slider's range (numeric kinds only).
- `floor`, `ceil` — hard limits for the number box; empty means none. The
  number box may go beyond the slider range but never beyond these.
- `group`, `label`, `hint` — presentation.

Rows (defaults must equal `SimConfig::default()`; ranges are Claude's call):

| key | kind | default | min | max | step | floor | ceil | group |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| boids | int | 1500 | 100 | 10000 | 100 | 1 | 100000 | Flock |
| perception-radius | float | 45 | 10 | 150 | 1 | 1 | | Flock |
| separation-radius | float | 40 | 0 | 150 | 1 | 0 | | Flock |
| separation-weight | float | 2 | 0 | 5 | 0.1 | | | Flock |
| alignment-weight | float | 1 | 0 | 5 | 0.1 | | | Flock |
| cohesion-weight | float | 0.6 | 0 | 5 | 0.1 | | | Flock |
| max-speed | float | 220 | 50 | 600 | 10 | 0 | | Motion |
| min-speed | float | 80 | 0 | 600 | 10 | 0 | | Motion |
| max-force | float | 400 | 50 | 2000 | 50 | 0 | | Motion |
| edge-margin | float | 120 | 0 | 350 | 10 | 0 | 359 | Edges |
| edge-turn-strength | float | 400 | 0 | 2000 | 50 | | | Edges |
| pointer-radius | float | 200 | 0 | 600 | 10 | 0 | | Pointer |
| pointer-strength | float | 600 | 0 | 3000 | 50 | | | Pointer |
| boid-size | float | 7 | 2 | 30 | 0.5 | 0.5 | | Look |
| palette-steps | int | 16 | 1 | 64 | 1 | 1 | 4096 | Look |
| background | colour | 0b0e14 | | | | | | Look |
| tick-hz | float | 60 | 10 | 240 | 5 | 1 | 1000 | Advanced |
| vsync | bool | true | | | | | | Advanced |
| seed | seed | *(empty)* | | | | | | Advanced |

Hints are the "Meaning" text from the README configuration table, shortened
where needed.

### Page layout

Dark, monospace, same colours as `index.html` (`#0b0e14` background,
`#8b98ad` text, `#cbd5e1` emphasis, `#1e2733` borders). Unlike the sim page
the body scrolls.

```
 Boids · link builder                                   [ Reset to defaults ]

 FLOCK
   Boids               [=====o--------------]  [ 1500 ]
   Perception radius   [====o---------------]  [ 45   ]
   Separation radius   [===o----------------]  [ 40   ]
   ...
 MOTION / EDGES / POINTER / LOOK / ADVANCED

 ───────────────────────────────────────── (pinned to the window bottom) ───
 https://host/?boids=3000&cohesion-weight=0.9                    [ Copy ]
                                                   [ Open simulation ↗ ]
```

- Each group is a `<fieldset>` with a `<legend>`.
- Numeric rows: a label, an `<input type="range">` and an
  `<input type="number">`, both labelled by the row's label. The hint is shown
  as small text under the label.
- `background`: `<input type="color">`.
- `vsync`: a checkbox.
- `seed`: a text input (`inputmode="numeric"`, placeholder "random each
  load") with a dice button beside it and a clear button.
- A row whose value differs from its default is visibly marked (a brighter
  label), so it is obvious what the link will carry.
- The link bar is `position: sticky; bottom: 0` with an opaque background.
- Below ~640px the slider and number box wrap under the label.

### Behaviour

**State.** One in-memory map of `key -> value string` initialised from the
table's defaults, then overridden by the builder's own query string (see
"Pre-fill"). Every control change updates the map, enforces the constraints
below, and re-renders the link.

**Slider and number box.** They mirror each other. Moving the slider sets the
number box. Typing in the number box sets the slider (clamped visually to the
slider's range; the value itself may lie outside it). On `change`, a number
box holding something that is not a finite number, or is outside
`floor`/`ceil`, or is non-integral for an `int` row, reverts to the value the row
had before the edit began (not the last valid keystroke: backspacing `45` to
empty must not leave `4`). `int` rows use a number-box step of `1` even when the slider step
is coarser. While a box holds an invalid value it carries
`aria-invalid="true"` and a distinct border.

**Coupled rows.** Applied after every change, moving the *other* row, never
the one the user is touching:

- `separation-radius > perception-radius`: if the user moved separation,
  raise perception to match; if they moved perception, lower separation.
- `min-speed > max-speed`: same rule, the row not being touched follows.

Because of `floor`/`ceil` and these two couplings, every reachable state
passes `SimConfig::validate()`.

**Seed.** Empty means the key is omitted and the sim picks a new flock each
load. The dice button fills in a random integer below 2^53. Only 1–19 decimal
digits are accepted (always within `u64`); anything else reverts to the value the
field had before the edit began, like the number boxes. The value is carried as a string end to end so large seeds are
not rounded.

**The link.** `new URL('./', location.href)` gives the sim's URL wherever the
pair of pages is hosted. Its query string holds only the keys whose value
differs from the table default, in table order, built with `URLSearchParams`.
With nothing changed the link is the bare sim URL. Formats: numbers as
`String(Number(value))`, colour as 6 lowercase hex digits with no `#`, vsync
as `true`/`false`, seed as its digits.

**Open simulation.** A real `<a target="_blank" rel="noopener">` whose `href`
is kept equal to the link, styled as the primary button. A plain link avoids
popup blockers and supports middle-click.

**Copy.** Uses `navigator.clipboard.writeText`; if that is unavailable or
rejects, falls back to selecting the read-only field and
`document.execCommand('copy')`. The button reads "Copied" for about 1.5s. The
read-only field selects its whole contents on focus.

**Reset to defaults.** Restores every row to its table default (seed empty).

**Pre-fill.** On load the builder reads its own `location.search`. For each
known key whose value is valid for that row (same rules as typing it), the
value is applied; invalid values and unknown keys (including `width` and
`height`) are dropped silently. The couplings are then applied once, treating
`perception-radius` and `max-speed` as the rows to keep. The builder does not
rewrite its own URL as controls change.

### The "tune" link on the sim page

`index.html` gains `<a id="tune" href="builder.html">tune</a>`, fixed at the
bottom-right corner, styled like the hint box, with `pointer-events` enabled
and no fade. The module script sets
`tune.href = 'builder.html' + location.search` before `init()`. It opens in
the same tab. It is a fixed-position sibling of `#boids-parent`, so it does
not affect the canvas parent's size (invariant 15).

### Serving

`builder.html` is copied into `/dist` and gzipped with `-k` in the same
Dockerfile `RUN` as `index.html`, so it ships plain and gzipped. No nginx
config change: the default static handler already serves it.

`scripts/verify-image.sh` gains, next to the `index.html` checks:
`GET /builder.html` returns 200 `text/html`, and both `builder.html` and
`builder.html.gz` exist in the image.

## Testing

**`tests/builder_page.rs`** (host only, `#![cfg(not(target_family = "wasm"))]`,
because it enumerates flags through `cli::Cli`). It reads `web/builder.html`
relative to `CARGO_MANIFEST_DIR`, extracts the `param-table` block, and
asserts:

1. The set of keys equals the set of `Cli` long flags minus `help`,
   `version`, `width`, `height`. A flag added to the CLI without a builder
   row fails here, as does a typo'd or stale row.
2. Passing every row's `key=default` (seed omitted) to
   `params::config_from_pairs` yields exactly `SimConfig::default()` with no
   warnings.
3. For numeric rows: `min <= default <= max`, `step > 0`, `floor <= min` and
   `max <= ceil` where present; for `int` rows all of those are integers.
4. Three whole-table configurations each produce **no warnings at all** from
   `config_from_pairs` (so they parse and pass validation): every numeric row
   at `min`; every numeric row at `max`; every numeric row at its `floor`
   (rows without one at `min`). Plus `edge-margin` alone at its `ceil`.
5. `kind` is one of the five known kinds, and no row has a blank `label`.
6. `web/index.html` contains a link to `builder.html`.

**`tests/builder_logic.test.mjs`** (Node's built-in `node:test`, zero
dependencies, run with `node --test tests/builder_logic.test.mjs`). The page keeps all of its
DOM-free logic in one block, `<script id="builder-logic">`, which defines a
single global `BuilderLogic`. The test file reads `web/builder.html`, extracts
that block and the `param-table` block, evaluates the logic, and tests it
against the real table: value validation per kind, both couplings in both
directions, link building (only changed keys, table order, formats), and
pre-fill (invalid values, unknown keys, an inverted coupled pair). This is
not a JS toolchain: no `package.json`, no bundler, nothing shipped. `cargo
test` does not run it; CLAUDE.md's command list gains the one line.

**In a browser.** The DOM wiring is not covered by the Node tests. Before the
branch is finished, the page is served statically from `web/` and checked by
hand in Chrome: sliders and number boxes mirror each other; typing an invalid
value reverts; seed dice/clear; colour; vsync; copy; reset; the changed-row
marker; pre-fill from a query string; narrow-width layout; no console errors.
The tune link is checked for carrying the query string across.

**Image.** `scripts/verify-image.sh` is run after the Dockerfile change, per
CLAUDE.md.

## Left to the builder

- Exact CSS, spacing and the visual treatment of the "changed" marker, within
  the palette above.
- Hint wording, shortened from the README table.
- Internal structure of the page's script.
