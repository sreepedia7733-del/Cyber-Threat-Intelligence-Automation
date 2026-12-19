use std::{fs, path::Path};

use anyhow::{Context, Result};
use serde::Deserialize;

#[derive(Debug, Deserialize)]
pub struct AppConfig {
    pub application: Application,
    pub publication: Publication,
}

#[derive(Debug, Deserialize)]
pub struct Application {
    pub name: String,
    pub timezone: String,
    pub language: String,
}

#[derive(Debug, Deserialize)]
pub struct Publication {
    pub time: String,
    pub minimum_verified_stories: usize,
    pub maximum_stories: usize,
}

impl AppConfig {
    pub fn load(path: &Path) -> Result<Self> {
        let raw = fs::read_to_string(path)
            .with_context(|| format!("failed to read config file {}", path.display()))?;
        let config: Self =
            toml::from_str(&raw).with_context(|| format!("invalid TOML in {}", path.display()))?;
        anyhow::ensure!(
            config.application.timezone == "Asia/Kolkata",
            "Phase 2 reporting window is currently fixed to Asia/Kolkata"
        );
        anyhow::ensure!(
            config.publication.minimum_verified_stories > 0
                && config.publication.minimum_verified_stories
                    <= config.publication.maximum_stories,
            "minimum_verified_stories must be > 0 and <= maximum_stories"
        );
        Ok(config)
    }
}
