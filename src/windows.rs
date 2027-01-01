#![windows_subsystem = "windows"]
#![cfg_attr(windows, allow(dead_code))]
#[cfg(not(windows))]
fn main() {}
#[cfg(windows)]
#[path = "dockless/drive.rs"]
mod drive;
#[cfg(windows)]
#[path = "dockless/names.rs"]
mod names;
#[cfg(windows)]
#[path = "win/ultrahand.rs"]
mod ultrahand;
#[cfg(windows)]
#[path = "dockless/wire.rs"]
mod wire;
#[cfg(windows)]
include!("win/app.rs");
