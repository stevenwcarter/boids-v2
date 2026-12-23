# Link Builder Page Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Add a static `/builder.html` page with sliders and inputs for the web build's 19 query parameters, an "Open simulation" link, a copyable URL, and a "tune" link from the sim page back to it.

**Architecture:** One hand-written `web/builder.html` (inline CSS and JS, no build step). Its controls are generated from a pipe-delimited parameter table embedded in the page. A Rust integration test reads that table and checks it against `SimConfig` and the CLI flag list; dependency-free Node tests exercise the page's DOM-free logic block.

**Tech Stack:** HTML/CSS/vanilla JS, Rust integration test (std only), `node:test`, Docker/nginx for serving.

**Spec:** `docs/superpowers/specs/2026-12-23-link-builder-design.md` — read it in full before starting any task. The parameter table rows, page layout and behaviour rules there are authoritative and are not repeated here.

## Global Constraints

- No Rust source under `src/` changes. The wasm bundle must be unaffected.
- No new dependency of any kind: nothing added to `Cargo.toml`, no `package.json`, no bundler. `Cargo.lock` must not change.
- No change to `web/default.conf`. `try_files` stays out (CLAUDE.md invariant 16).
- Overlays and pages are plain HTML, never `bevy_ui` (invariant 17).
- Nothing added to `index.html` may make `#boids-parent` size itself from its children (invariant 15).
- `builder.html` ships plain **and** gzipped in the image, like `index.html`.
- Page palette: background `#0b0e14`, text `#8b98ad`, emphasis `#cbd5e1`, borders `#1e2733`; font `14px/1.5 ui-monospace, SFMono-Regular, Menlo, monospace`.
- Run `cargo fmt --all` before every commit; there is no pre-commit hook.
- Commit messages end with `Co-Authored-By: Claude Fable 5.2 <noreply@anthropic.com>`.
- Gates before each commit: `cargo test`, `cargo clippy --all-targets -- -D warnings`, `cargo fmt --all --check`, and (from Task 2 on) `node --test tests/builder_logic.test.mjs`.

## Review Focus

Failure modes the spec implies that are most likely to bite a user. Each is pinned by a named test in the task that owns the code.

1. A pre-fill query with an inverted coupled pair (`?separation-radius=100&perception-radius=45`) must not yield a link the sim rejects — Task 2, `fromQuery repairs an inverted pair`.
2. A number box emptied, or given `abc`, `1e999`, or a non-integer for `boids`, must not reach the link — Task 2, `normalise rejects ...` tests.
3. A seed longer than 19 digits or with non-digits must be rejected, and a large valid seed must survive unrounded — Task 2, `normalise seed` tests.
4. The builder hosted under a sub-path (`https://h/demo/builder.html`) must link to `https://h/demo/`, not `https://h/` — Task 2, `simUrl keeps the directory`.
5. A value typed beyond the slider range but inside floor/ceil (`boids=20000`) must be kept and emitted, not clamped — Task 2, `normalise keeps values beyond the slider range`.

---

### Task 1: Parameter table and its drift guard

**Files:**
- Create: `web/builder.html` (minimal valid page containing only the table for now)
- Create: `tests/builder_page.rs`

**Interfaces:**
- Produces: in `web/builder.html`, a block `<script type="text/plain" id="param-table"> ... </script>` whose content is the pipe-delimited table defined in the spec ("The parameter table"): header line `key | kind | default | min | max | step | floor | ceil | group | label | hint`, then one line per row, 11 fields each, empty fields left blank between pipes. Task 2 builds the page around this block and must not change its rows.

- [ ] **Step 1: Write the failing tests** in `tests/builder_page.rs`.

File starts with `#![cfg(not(target_family = "wasm"))]` and a module doc comment saying why (it enumerates flags through `cli::Cli`, which is gated off wasm).

Helpers:
- `fn page() -> String` — reads `concat!(env!("CARGO_MANIFEST_DIR"), "/web/builder.html")`.
- `struct Row { key, kind, default: String, min, max, step, floor, ceil: Option<f64>, label: String }`
- `fn rows() -> Vec<Row>` — takes the text between `id="param-table">` and the next `</script>`, skips blank lines and the header, splits each line on `|`, trims, asserts exactly 11 fields (panic message names the line), parses the numeric columns (`""` → `None`).
- `fn warnings_for(pairs: &[(String, String)]) -> (SimConfig, Vec<String>)` — calls `boid_flocking_v2::params::config_from_pairs`.

Tests (names and assertions):

```rust
#[test] fn table_keys_match_the_cli_flags_the_web_honours()
// expected: BTreeSet of Cli::command().get_arguments().filter_map(|a| a.get_long())
//           minus "help", "version", "width", "height"
// actual:   BTreeSet of row keys; also assert rows().len() == actual.len() (no duplicate keys)
// assert_eq!(actual, expected)

#[test] fn table_defaults_reproduce_simconfig_default()
// pairs = every row with a non-empty default as (key, default); the seed row's default must be empty
// let (config, warnings) = warnings_for(&pairs);
// assert!(warnings.is_empty()); assert_eq!(config, SimConfig::default());

#[test] fn numeric_rows_are_internally_consistent()
// for kind "int" | "float": min, max, step are Some; min <= default <= max; step > 0;
//   floor.is_none_or(|f| f <= min); ceil.is_none_or(|c| max <= c)
// for kind "int": default, min, max, step, floor, ceil all have fract() == 0.0
// for other kinds: min, max, step, floor, ceil are all None

#[test] fn every_slider_extreme_is_a_configuration_the_sim_accepts()
// three pair lists over numeric rows: all at min; all at max; all at floor.unwrap_or(min)
// each: assert warnings_for(..).1.is_empty(), message names which list
// plus: [("edge-margin", ceil)] alone -> no warnings; assert that row's ceil is Some

#[test] fn rows_have_a_known_kind_and_a_label()
// kind in ["int","float","colour","bool","seed"]; !label.is_empty()
```

Format numbers for the pair lists with `format!("{}", value)` (an `f64` with zero fraction prints without a decimal point, which `usize` parsing needs).

- [ ] **Step 2: Run to verify failure**

Run: `cargo test --test builder_page`
Expected: every test fails/panics because `web/builder.html` does not exist.

- [ ] **Step 3: Create `web/builder.html`** as a minimal valid HTML5 document (`<!DOCTYPE html>`, `lang="en"`, charset, the same viewport meta and `<link rel="icon" href="data:,">` as `index.html`, `<title>Boids · link builder</title>`) whose body contains only the `param-table` block with the 19 rows from the spec's table. Labels are the human names (`Boids`, `Perception radius`, …); hints are the README "Meaning" column text for that flag, shortened if long, containing no `|`. The colour default is `0b0e14`, vsync `true`, seed empty.

- [ ] **Step 4: Run to verify pass**

Run: `cargo test --test builder_page`
Expected: 5 passed.

- [ ] **Step 5: Prove the guard has teeth**, then undo. Temporarily change one default in the table (e.g. `cohesion-weight` to `0.8`) and confirm `table_defaults_reproduce_simconfig_default` fails; temporarily delete one row and confirm `table_keys_match_...` fails. Restore both. Report the two failure messages.

- [ ] **Step 6: Gates and commit**

Run: `cargo fmt --all && cargo test && cargo clippy --all-targets -- -D warnings && RUSTFLAGS='--cfg getrandom_backend="wasm_js"' cargo clippy --target wasm32-unknown-unknown --all-targets -- -D warnings`
Expected: all clean (the wasm clippy run proves the `cfg` gate on the new test file).

```bash
git add web/builder.html tests/builder_page.rs
git commit -m "feat: add link builder parameter table with a drift guard"
```

---

### Task 2: The builder page

**Files:**
- Modify: `web/builder.html`
- Create: `tests/builder_logic.test.mjs`

**Interfaces:**
- Consumes: the `param-table` block from Task 1 (do not edit its rows).
- Produces: `<script id="builder-logic">` — a classic (non-module) script with **no DOM or `window` access**, defining one global `const BuilderLogic = { parseTable, defaults, normalise, couple, fromQuery, toQuery, simUrl }`:
  - `parseTable(text: string) -> Row[]` — `Row = { key, kind, def: string, min, max, step, floor, ceil: number|null, group, label, hint: string }`.
  - `defaults(rows) -> State` — `State` is a plain object `key -> string`; seed is `''`.
  - `normalise(row, raw: string) -> string|null` — the canonical URL form of `raw` if valid for the row, else `null`. Numeric kinds: trimmed, non-empty, `Number(raw)` finite, `>= floor` and `<= ceil` where set, integral for `int`; returns `String(Number(raw))`. `colour`: optional leading `#`, exactly 6 hex digits; returns lowercase without `#`. `bool`: exactly `'true'` or `'false'`. `seed`: `''` or `/^\d{1,19}$/`; returned unchanged.
  - `couple(state, touchedKey: string|null) -> State` — returns a new state with `separation-radius <= perception-radius` and `min-speed <= max-speed` enforced by moving the row that is **not** `touchedKey`. When `touchedKey` is neither row of a pair (or `null`), `perception-radius` and `max-speed` are the rows kept.
  - `fromQuery(rows, search: string) -> State` — defaults, overridden by each known key whose value `normalise`s (last occurrence wins), then `couple(state, null)`.
  - `toQuery(rows, state) -> string` — `''` or `k=v&k=v` via `URLSearchParams`, only rows whose value differs from `def` (numeric kinds compared as numbers), in table order.
  - `simUrl(pageHref: string, rows, state) -> string` — `new URL('./', pageHref)` with `toQuery` as its search.
- A second script does all DOM work using `BuilderLogic`.

- [ ] **Step 1: Write the failing tests** in `tests/builder_logic.test.mjs`.

Setup: read `web/builder.html` with `node:fs` relative to `import.meta.url`; extract the `builder-logic` and `param-table` blocks by string search; obtain the object with `new Function(logicSource + '\nreturn BuilderLogic;')()`; `const rows = L.parseTable(tableText)`; `const row = (key) => rows.find((r) => r.key === key)`. Use `node:test` and `node:assert/strict`.

Tests (name → assertions):

- `parseTable reads all 19 rows` → `rows.length === 19`; `row('boids')` deep-equals `{ key:'boids', kind:'int', def:'1500', min:100, max:10000, step:100, floor:1, ceil:null, group:'Flock', ... }` on those fields; `row('seed').def === ''`; `row('edge-margin').ceil === 359`.
- `defaults gives an empty query` → `L.toQuery(rows, L.defaults(rows)) === ''`.
- `normalise accepts and canonicalises numbers` → `('boids','3000') → '3000'`; `('cohesion-weight',' 0.90 ') → '0.9'`; `('separation-weight','-1') → '-1'` (no floor).
- `normalise keeps values beyond the slider range` → `('boids','20000') → '20000'`.
- `normalise rejects bad numbers` → `null` for each of: `('boids','')`, `('boids','abc')`, `('boids','1e999')`, `('boids','1500.5')`, `('boids','0')`, `('perception-radius','0')`, `('edge-margin','360')`, `('max-speed','NaN')`.
- `normalise colour` → `'#0B0E14' → '0b0e14'`; `'ff8800' → 'ff8800'`; `null` for `'fff'`, `'gggggg'`, `'#ff88001'`.
- `normalise bool` → `'true'`, `'false'` pass; `'1'`, `'TRUE'`, `''` → `null`.
- `normalise seed` → `'' → ''`; `'42' → '42'`; `'9007199254740993' → '9007199254740993'` (unrounded); `null` for a 20-digit string, `'-1'`, `'12a'`, `'1.5'`.
- `couple: raising separation drags perception up` → state with `separation-radius:'60'`, touched `'separation-radius'` → `perception-radius === '60'`, `separation-radius === '60'`.
- `couple: lowering perception drags separation down` → `perception-radius:'20'`, touched `'perception-radius'` → `separation-radius === '20'`.
- `couple: raising min-speed drags max-speed up` → `min-speed:'300'`, touched `'min-speed'` → `max-speed === '300'`.
- `couple: lowering max-speed drags min-speed down` → `max-speed:'50'`, touched `'max-speed'` → `min-speed === '50'`.
- `couple leaves a valid state alone and does not mutate its input` → result deep-equals defaults; input object unchanged after a call that does change something.
- `toQuery emits only changed keys in table order` → defaults with `cohesion-weight:'0.9'`, `boids:'3000'` → `'boids=3000&cohesion-weight=0.9'`.
- `toQuery treats numerically equal values as unchanged` → `separation-weight:'2.0'` → `''`.
- `toQuery formats colour, bool and seed` → `background:'ff8800'`, `vsync:'false'`, `seed:'42'` → `'background=ff8800&vsync=false&seed=42'`.
- `fromQuery applies valid values and drops the rest` → `'?boids=3000&boids=banana&nonsense=1&width=800&cohesion-weight=0.9'` → `boids === '3000'`, `cohesion-weight === '0.9'`, every other key equals its default, and the state has exactly the 19 table keys.
- `fromQuery repairs an inverted pair` → `'?separation-radius=100&perception-radius=45'` → `separation-radius === '45'`; `'?min-speed=500'` → `min-speed === '220'`.
- `fromQuery round-trips toQuery` → for a state with five changed keys, `L.fromQuery(rows, '?' + L.toQuery(rows, s))` deep-equals `s`.
- `simUrl keeps the directory` → `('https://h/demo/builder.html?boids=9', rows, defaults)` → `'https://h/demo/'`; with `boids:'3000'` → `'https://h/demo/?boids=3000'`; `('http://localhost:8080/builder.html', …)` → `'http://localhost:8080/'`.

- [ ] **Step 2: Run to verify failure**

Run: `node --test tests/builder_logic.test.mjs`
Expected: fails — no `builder-logic` block in the page yet.

- [ ] **Step 3: Implement `<script id="builder-logic">`** in `web/builder.html` per the Interfaces block.

- [ ] **Step 4: Run to verify pass**

Run: `node --test tests/builder_logic.test.mjs`
Expected: all tests pass.

- [ ] **Step 5: Build the page markup, CSS and DOM script** per the spec's "Page layout" and "Behaviour" sections. Decisions the spec leaves that are fixed here:
  - Element ids: `#groups` (container the fieldsets are generated into), `#reset`, `#link` (read-only `<input>`), `#copy`, `#open` (`<a target="_blank" rel="noopener">`).
  - Each generated control carries `data-key="<key>"`; range inputs also `data-role="slider"`, number/text/colour/checkbox inputs `data-role="value"`. Seed buttons: `data-role="dice"`, `data-role="clear"`.
  - A row whose value differs from its default gets class `changed` on its row element.
  - Number boxes revert on the `change` event (not `input`), so a half-typed value is not fought. While typing, a value that `normalise`s updates the link immediately; one that does not leaves the link as it was.
  - The dice uses `crypto.getRandomValues` (two 32-bit words combined below 2^53).
  - The colour input needs `#rrggbb`; the state holds bare lowercase hex.
  - Controls have accessible names (`aria-labelledby` the row label); the link field has `aria-label="Simulation link"`; the copy button's "Copied" feedback is in an `aria-live="polite"` region or the button's own text.
  - `<noscript>` message: the builder needs JavaScript; link to `./`.

- [ ] **Step 6: Syntax-check and re-run everything**

Run: `node --test tests/builder_logic.test.mjs && cargo test --test builder_page`
Expected: all pass (the Rust guard proves the table survived the edit).

Also extract each inline script to a temp file outside the repo and run `node --check` on it. Expected: no syntax errors.

- [ ] **Step 7: Commit**

```bash
git add web/builder.html tests/builder_logic.test.mjs
git commit -m "feat: add link builder page"
```

---

### Task 3: Wire the page into the sim and the image

**Files:**
- Modify: `web/index.html`
- Modify: `tests/builder_page.rs`
- Modify: `Dockerfile` (the `RUN cp web/index.html /dist/ ...` step and its comment)
- Modify: `scripts/verify-image.sh` (header comment list and the `/` section)

**Interfaces:**
- Consumes: `web/builder.html` existing at the image root as `/builder.html`.

- [ ] **Step 1: Write the failing test** — add to `tests/builder_page.rs`:

```rust
#[test] fn the_sim_page_links_to_the_builder()
// index = read web/index.html
// assert!(index.contains(r#"id="tune""#));
// assert!(index.contains(r#"href="builder.html""#));
// assert!(index.contains("'builder.html' + location.search"));
```

- [ ] **Step 2: Run to verify failure**

Run: `cargo test --test builder_page the_sim_page_links_to_the_builder`
Expected: FAIL.

- [ ] **Step 3: Add the tune link to `web/index.html`** per the spec's "The 'tune' link on the sim page": `<a id="tune" href="builder.html">tune</a>` after `#hint`; fixed `right: 12px; bottom: 12px`; same padding, border, radius and background as `#hint`; colour `#cbd5e1`; no underline; **no** fade animation; pointer events on (do not add it to the `#loading, #hint { pointer-events: none }` rule — give it its own `position: fixed`). In the module script, before `init()`: `document.getElementById('tune').href = 'builder.html' + location.search;`. Add a short comment noting it is a fixed-position sibling of `#boids-parent` and so cannot affect the canvas parent's size.

- [ ] **Step 4: Run to verify pass**

Run: `cargo test --test builder_page`
Expected: 6 passed.

- [ ] **Step 5: Ship the page in the image.** In the Dockerfile's final build-stage `RUN`, copy `web/builder.html` to `/dist/` and `gzip -9 -k` it alongside `index.html`; extend the comment above it to say both HTML pages keep plain and gzipped copies and why (tiny; consistent with `index.html`).

- [ ] **Step 6: Extend `scripts/verify-image.sh`.** After the existing `index.html` checks add: `GET /builder.html` returns `HTTP/1.1 200` with `Content-Type: text/html`; `builder.html` and `builder.html.gz` both exist under `/usr/share/nginx/html`; the served body contains `id="param-table"`. Use the script's existing `fail`/`ok` helpers and add a bullet to the header comment.

- [ ] **Step 7: Run the image verification**

Run: `scripts/verify-image.sh`
Expected: ends with `==> All checks passed.` including the new `ok:` lines. This builds the image and can take several minutes. If the Docker build itself cannot run on this machine (the Dockerfile's wasm-bindgen download is hard-coded to x86_64), do not work around it: run `bash -n scripts/verify-image.sh`, report exactly what failed and its output, and report status DONE_WITH_CONCERNS.

- [ ] **Step 8: Gates and commit**

Run: `cargo fmt --all && cargo test && cargo clippy --all-targets -- -D warnings && node --test tests/builder_logic.test.mjs`

```bash
git add web/index.html tests/builder_page.rs Dockerfile scripts/verify-image.sh
git commit -m "feat: link the sim page to the builder and ship it in the image"
```

---

## After the tasks (controller, not a subagent task)

- Browser check of the DOM wiring per the spec's "In a browser" list, serving `web/` statically.
- Final whole-branch review.
- Docs: README (a "Link builder" paragraph under "Web / Docker", `node --test tests/builder_logic.test.mjs` mention), CLAUDE.md (invariant 16 covers `builder.html`; `node --test tests/builder_logic.test.mjs` in Commands; note the table/`SimConfig` drift guard).
