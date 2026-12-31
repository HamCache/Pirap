#![forbid(unsafe_code)]

pub mod actions;
pub mod desk;
#[cfg(any(feature = "dev", debug_assertions))]
pub mod dev;
pub mod icons;
pub mod model;
pub mod parts;
#[cfg(feature = "perf")]
pub mod perf;
pub mod screens;
pub mod shell;
pub mod text;
pub mod theme;
pub mod window;
