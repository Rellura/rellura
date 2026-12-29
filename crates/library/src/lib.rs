// SPDX-License-Identifier: GPL-3.0-or-later
//! Local collection: folders, tags, and search in one SQLite file.
//!
//! A scan runs on the caller's thread with its own connection, so the window can
//! read and search meanwhile.

#![forbid(unsafe_code)]

mod cover;
mod details;
mod error;
mod scan;
mod schema;
mod store;

pub use cover::read_cover;
pub use details::{read_details, FileDetails};
pub use error::LibraryError;
pub use scan::{read_tags, Scan, ScanProblem, ScanProgress, ScanReport, Tag};
pub use schema::adopt_collection;
pub use store::{Library, Provider, Track};
