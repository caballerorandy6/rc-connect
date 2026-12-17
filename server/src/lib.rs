pub mod access;
pub mod activity;
pub mod audio;
pub mod audit;
pub mod auth;
pub mod call_log;
pub mod calls;
pub mod clock;
pub mod config;
pub mod error;
pub mod finance;
pub mod hours;
pub mod inbox;
pub mod money;
pub mod monitoring;
pub mod records;
pub mod routes;
pub mod seed;
pub mod settings;
pub mod simulator;
pub mod tasks;
pub mod texting;
pub mod voice;

/// Migraciones incluidas en el programa.
pub static MIGRATOR: sqlx::migrate::Migrator = sqlx::migrate!();
