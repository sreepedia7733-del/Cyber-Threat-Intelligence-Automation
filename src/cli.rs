use std::path::PathBuf;

use clap::{Parser, Subcommand};

#[derive(Debug, Parser)]
#[command(name = "cyber-intel", version, about = "Cybersecurity intelligence automation")]
pub struct Cli {
    #[command(subcommand)]
    pub command: Commands,
}

#[derive(Debug, Subcommand)]
pub enum Commands {
    /// Validate an application TOML configuration file.
    ValidateConfig {
        #[arg(short, long, default_value = "config/default.toml")]
        path: PathBuf,
    },
    /// Show the current application status.
    Status,
}
