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

/// There is no wasm build pipeline for this project yet (see README's
/// "WebAssembly readiness"), but `cargo check --target wasm32-unknown-unknown`
/// still compiles the `[[bin]]` target alongside `--lib`, and `boid_flocking_v2::cli`
/// (which the native `main` above calls) is itself gated off wasm. A no-op
/// stub here is what keeps that plain `cargo check --target
/// wasm32-unknown-unknown` passing rather than requiring `--lib`.
#[cfg(target_family = "wasm")]
fn main() {}
