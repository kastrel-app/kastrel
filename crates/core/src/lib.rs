//! Kastrel core: everything that is not UI.
//!
//! On-disk formats are kept compatible with r2modman 3.2.x (see `docs/spec_core.md`):
//! profiles, `mods.yml`, `_state` files, cache layout, `.r2z` exports and profile codes.

pub mod archipelago;
pub mod cfg;
pub mod configs;
pub mod deps;
pub mod detect;
pub mod download;
pub mod ecosystem;
pub mod error;
pub mod export;
pub mod fsutil;
pub mod install;
pub mod launch;
pub mod local_import;
pub mod manifest;
pub mod misc;
pub mod paths;
pub mod profile;
pub mod protocol;
pub mod sandbox;
pub mod settings;
pub mod thunderstore;
pub mod update;
pub mod version;
pub mod yaml;

#[cfg(test)]
pub(crate) mod tests;

pub use error::{Error, Result};

pub const APP_NAME: &str = "Kastrel";
pub const APP_VERSION: &str = env!("CARGO_PKG_VERSION");
