//! pnpm as a Node.js version manager, through `pnpm runtime` (pnpm 11 and later).
//!
//! pnpm installs Node.js as the global package `node`, so there is exactly one
//! global version: installing another replaces it.

mod backend;
mod detection;
mod provider;
mod remote;

pub use backend::PnpmBackend;
pub use provider::PnpmProvider;
