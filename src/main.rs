mod cli;
mod config;

use anyhow::Result;
use clap::Parser;
use tracing_subscriber::EnvFilter;

use crate::cli::{Cli, Commands};

fn main() -> Result<()> {
    let cli = Cli::parse();
    tracing_subscriber::fmt()
        .with_env_filter(EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")))
        .init();

    match cli.command {
        Commands::ValidateConfig { path } => {
            let config = config::AppConfig::load(&path)?;
            println!("Configuration valid: {}", path.display());
            println!("Timezone: {}", config.application.timezone);
            println!("Publication target: {}", config.publication.time);
        }
        Commands::Status => {
            println!("Cyber Threat Intelligence Automation");
            println!("Phase 1 foundation initialized. Production integrations are not enabled.");
        }
    }

    Ok(())
}
