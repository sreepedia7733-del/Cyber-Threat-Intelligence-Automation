use std::path::PathBuf;

use clap::{Parser, Subcommand};

#[derive(Debug, Parser)]
#[command(name = "cyber-intel", version, about = "Cyber Threat Intelligence Automation")]
pub struct Cli {
    #[command(subcommand)]
    pub command: Commands,
}

#[derive(Debug, Subcommand)]
pub enum Commands {
    /// Validate the application configuration.
    ValidateConfig {
        #[arg(long, default_value = "config/default.toml")]
        path: PathBuf,
    },
    /// Show the current pipeline status.
    Status,
    /// Collect candidate cybersecurity stories from enabled RSS feeds.
    Research {
        #[arg(long, default_value = "config/sources.toml")]
        sources: PathBuf,
        #[arg(long, default_value = ".")]
        config: PathBuf,
        /// Reporting date in YYYY-MM-DD format (Asia/Kolkata).
        #[arg(long)]
        date: Option<String>,
        #[arg(long, default_value = "output/research")]
        output: PathBuf,
    },
}
