//! `firefox-tabs`: save the open Firefox tabs, each with its back/forward history, to private
//! JSON snapshots, and open saved tabs again in new Firefox windows. Linux only (snap, .deb or
//! tarball, and Flatpak Firefox). Designed for direct use and for AI agents (`--json`).

pub mod cli;
pub mod open;
pub mod profile;
pub mod session;
pub mod snapshot;
