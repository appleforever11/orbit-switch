//! The desktop preview and the NRO share the same pixel renderer.
#![cfg_attr(target_os = "none", no_std)]
#[cfg(all(feature = "online", feature = "preview"))]
compile_error!("Preview builds must be offline");
pub const MODEL: u8 = if cfg!(feature = "switch2") { 2 } else { 1 };
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
#[cfg(all(feature = "online", target_os = "none"))]
mod https;
#[cfg(all(feature = "online", target_os = "none"))]
mod install;
#[cfg(all(feature = "unified", any(feature = "preview", feature = "online")))]
compile_error!("The unified companion is offline only");
#[cfg(target_os = "none")]
mod capture;
#[cfg(all(target_os = "none", not(feature = "unified")))]
mod orbit;
pub mod screen;
#[cfg(feature = "online")]
pub mod update;
