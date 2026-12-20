use std::path::PathBuf;

use clap::{Parser, Subcommand};

#[derive(Debug, Parser)]
#[command(
    name = "cyber-intel",
    version,
    about = "Cyber Threat Intelligence Automation"
)]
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
    /// Show production stage status for a reporting date.\n    PipelineStatus {\n        #[arg(long)]\n        date: String,\n        #[arg(long, default_value = "output/production")]\n        root: PathBuf,\n    },\n    /// Run one resumable production stage after its prerequisite has completed.\n    RunStage {\n        #[arg(long)]\n        date: String,\n        #[arg(long)]\n        stage: String,\n        #[arg(long, default_value = "output/production")]\n        root: PathBuf,\n        #[arg(long)]\n        input: Option<PathBuf>,\n    },\n    /// Mark a candidate verified after an analyst reviews independent evidence.
    VerifyStory {
        #[arg(long)]
        report: PathBuf,
        #[arg(long)]
        story_id: String,
        #[arg(long)]
        primary_evidence_url: String,
        #[arg(long)]
        corroborating_evidence_url: String,
        #[arg(long)]
        analyst_notes: String,
        #[arg(long)]
        soc_analysis: String,
        /// Comma-separated ATT&CK technique IDs, e.g. T1566,T1059.001.
        #[arg(long, value_delimiter = ',')]
        mitre_attack: Vec<String>,
        /// Explicit analyst attestation that the evidence and claims were reviewed.
        #[arg(long)]
        analyst_confirmed: bool,
    },
}
