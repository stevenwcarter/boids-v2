//! Thin entry point: parse, validate, run.

#[cfg(not(target_family = "wasm"))]
fn main() {
    let config = boid_flocking_v2::cli::parse();

    if let Err(error) = config.validate() {
        eprintln!("error: {error}");
        std::process::exit(2);
    }

    println!("seed: {}", config.seed);
    boid_flocking_v2::run(config);
}

/// The wasm build never runs this binary: `wasm-bindgen` post-processes the
/// `cdylib` produced by `--lib`, and `src/web.rs`'s `#[wasm_bindgen(start)]`
/// is the real browser entry point (see README's "Web / Docker"). But `cargo
/// check`/`clippy --target wasm32-unknown-unknown --all-targets` still
/// compiles the `[[bin]]` target alongside `--lib`, and `boid_flocking_v2::cli`
/// (which the native `main` above calls) is itself gated off wasm. A no-op
/// stub here is what keeps that `--all-targets` invocation compiling rather
/// than requiring `--lib` only.
#[cfg(target_family = "wasm")]
fn main() {}
