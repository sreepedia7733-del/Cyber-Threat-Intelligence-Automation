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
        toml::from_str(&raw).with_context(|| format!("invalid TOML in {}", path.display()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_valid_configuration() {
        let raw = r#"
[application]
name = "Cyber Threat Intelligence Automation"
timezone = "Asia/Kolkata"
language = "en"

[publication]
time = "06:00"
minimum_verified_stories = 5
maximum_stories = 7
"#;
        let config: AppConfig = toml::from_str(raw).expect("configuration should parse");
        assert_eq!(config.application.timezone, "Asia/Kolkata");
        assert_eq!(config.publication.minimum_verified_stories, 5);
    }
}
