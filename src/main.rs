//! Thin entry point: parse, validate, run.

fn main() {
    let config = boid_flocking_v2::cli::parse();

    if let Err(error) = config.validate() {
        eprintln!("error: {error}");
        std::process::exit(2);
    }

    println!("seed: {}", config.seed);
    boid_flocking_v2::run(config);
}
