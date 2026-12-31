#![forbid(unsafe_code)]

pub mod actions;
pub mod desk;
#[cfg(any(feature = "dev", debug_assertions))]
pub mod dev;
pub mod model;
#[cfg(feature = "perf")]
pub mod perf;
pub mod screens;
pub mod shared;
pub mod shell;
pub mod window;
