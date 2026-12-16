//! Integration-style tests that need a PostgreSQL database.
//!
//! The crate is a binary, so a top-level `tests/` directory could not import
//! its code; these tests live inside the crate instead (`#[cfg(test)] mod tests;`
//! in `main.rs`). Each `#[sqlx::test]` gets its own temporary database, created
//! from `DATABASE_URL`, with the migrations of `./migrations` already applied.

mod access_control;
mod analysis;
mod analysis_history;
mod common;
mod e2e;
mod email_case;
mod exercise_catalog;
mod http;
mod patch_null;
mod program_endpoint;
mod program_repository;
mod program_start;
mod stats;
mod sync_support;
mod user_service;
mod workout_service;
mod workout_validation;
