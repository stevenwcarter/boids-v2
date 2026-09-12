//! A 2D boids flocking simulation.
//!
//! The crate is a library so integration tests can build a headless `App`;
//! `main.rs` is a thin wrapper that parses the CLI and calls [`run`].

pub mod boid;
pub mod config;
pub mod debug;
pub mod flocking;
pub mod input;
pub mod render;
pub mod spatial;

#[cfg(not(target_family = "wasm"))]
pub mod cli;
