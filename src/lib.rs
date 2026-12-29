//! Chromabi engine: finds the Mabinogi Dyeing Form in a captured frame, reads
//! the game's result codes and checks them against the user's targets.

pub mod color;
pub mod cursor;
pub mod detect;
pub mod frame;
pub mod hotkey;
pub mod madye;
pub mod ocr;
pub mod overlay;
pub mod plan;
pub mod session;
pub mod sim;
pub mod store;
pub mod target;
#[cfg(windows)]
pub mod win;

pub use color::Rgb;
pub use frame::Frame;
pub use target::{Target, Tolerance};
