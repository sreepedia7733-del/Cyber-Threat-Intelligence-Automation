use std::{
    collections::HashSet,
    fs,
    io::Cursor,
    path::{Path, PathBuf},
    time::Duration,
};

use anyhow::{Context, Result};
use chrono::{DateTime, NaiveDate, TimeZone, Utc};
use chrono_tz::Asia::Kolkata;
use feed_rs::parser;
use reqwest::blocking::Client;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tracing::{info, warn};

#[derive(Debug, Deserialize)]
pub struct SourceRegistry {
    pub sources: Vec<SourceConfig>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct SourceConfig {
    pub name: String,
    pub feed_url: String,
    pub source_type: String,
    pub trust_tier: String,
    pub enabled: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum VerificationStatus {
    PendingReview,
    Verified,
    Rejected,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EvidenceSource {
    pub publisher: String,
    pub url: String,
    pub source_type: String,
    pub trust_tier: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Story {
    pub story_id: String,
    pub title: String,
    pub summary: Option<String>,
    pub canonical_url: String,
    pub discovered_from: String,
    pub original_publication_at: Option<DateTime<Utc>>,
    pub latest_update_at: Option<DateTime<Utc>>,
    pub incident_at: Option<DateTime<Utc>>,
    pub reporting_date_ist: String,
    pub evidence: Vec<EvidenceSource>,
    pub verification_status: VerificationStatus,
    pub verification_notes: Vec<String>,
    pub soc_analysis: Option<String>,
    pub mitre_attack: Vec<String>,
}

#[derive(Debug, Serialize)]
pub struct ResearchReport {
    pub reporting_date_ist: String,
    pub window_start_utc: DateTime<Utc>,
    pub window_end_utc: DateTime<Utc>,
    pub sources_attempted: usize,
    pub sources_succeeded: usize,
    pub stories_discovered: usize,
    pub verified_stories: usize,
    pub publication_gate_passed: bool,
    pub stories: Vec<Story>,
}

pub fn collect(
    registry_path: &Path,
    reporting_date: NaiveDate,
    output_dir: &Path,
    minimum_verified_stories: usize,
) -> Result<PathBuf> {
    let raw = fs::read_to_string(registry_path)
        .with_context(|| format!("failed to read source registry {}", registry_path.display()))?;
    let registry: SourceRegistry =
        toml::from_str(&raw).context("invalid source registry TOML")?;

    let start_local = reporting_date
        .and_hms_opt(0, 0, 0)
        .context("invalid reporting date")?;
    let end_local = reporting_date
        .succ_opt()
        .context("reporting date out of range")?
        .and_hms_opt(0, 0, 0)
        .context("invalid reporting date")?;
    let start_utc = Asia_Kolkata
        .from_local_datetime(&start_local)
        .single()
        .context("ambiguous reporting-window start")?
        .with_timezone(&Utc);
    let end_utc = Asia_Kolkata
        .from_local_datetime(&end_local)
        .single()
        .context("ambiguous reporting-window end")?
        .with_timezone(&Utc);

    let client = Client::builder()
        .timeout(Duration::from_secs(20))
        .user_agent("CyberThreatIntelligenceAutomation/0.1 (+RSS research client)")
        .build()
        .context("failed to create HTTP client")?;

    let enabled: Vec<_> = registry.sources.iter().filter(|s| s.enabled).collect();
    let mut stories = Vec::new();
    let mut succeeded = 0usize;
    let mut seen = HashSet::new();

    for source in &enabled {
        match fetch_source(&client, source, start_utc, end_utc) {
            Ok(items) => {
                succeeded += 1;
                for mut story in items {
                    if seen.insert(story.canonical_url.clone()) {
                        story.story_id = stable_id(&story.canonical_url);
                        stories.push(story);
                    }
                }
            }
            Err(error) => warn!(source = %source.name, error = %error, "RSS source failed; continuing"),
        }
    }

    stories.sort_by(|a, b| {
        b.original_publication_at
            .cmp(&a.original_publication_at)
            .then_with(|| a.title.cmp(&b.title))
    });

    // Discovery only creates candidates. No RSS item is automatically marked verified.
    let verified = stories
        .iter()
        .filter(|s| s.verification_status == VerificationStatus::Verified)
        .count();
    let report = ResearchReport {
        reporting_date_ist: reporting_date.to_string(),
        window_start_utc: start_utc,
        window_end_utc: end_utc,
        sources_attempted: enabled.len(),
        sources_succeeded: succeeded,
        stories_discovered: stories.len(),
        verified_stories: verified,
        publication_gate_passed: verified >= minimum_verified_stories,
        stories,
    };

    fs::create_dir_all(output_dir)
        .with_context(|| format!("failed to create output directory {}", output_dir.display()))?;
    let output_path = output_dir.join(format!("research-{}.json", reporting_date));
    let serialized = serde_json::to_string_pretty(&report)?;
    fs::write(&output_path, serialized)
        .with_context(|| format!("failed to write {}", output_path.display()))?;

    info!(
        discovered = report.stories_discovered,
        sources_ok = report.sources_succeeded,
        sources_attempted = report.sources_attempted,
        verified = report.verified_stories,
        gate = report.publication_gate_passed,
        "research collection completed"
    );
    Ok(output_path)
}

fn fetch_source(
    client: &Client,
    source: &SourceConfig,
    start: DateTime<Utc>,
    end: DateTime<Utc>,
) -> Result<Vec<Story>> {
    let response = client
        .get(&source.feed_url)
        .send()
        .with_context(|| format!("request failed for {}", source.feed_url))?
        .error_for_status()
        .with_context(|| format!("HTTP error for {}", source.feed_url))?;
    let bytes = response.bytes().context("failed to read RSS response")?;
    let feed = parser::parse(Cursor::new(bytes)).context("failed to parse RSS/Atom feed")?;
    let mut stories = Vec::new();

    for entry in feed.entries {
        let updated = entry.updated.clone();
        let published = entry.published.or(updated.clone());
        let Some(published) = published else {
            continue;
        };
        let published = published.with_timezone(&Utc);
        if published < start || published >= end {
            continue;
        }
        let Some(link) = entry.links.first().map(|link| link.href.clone()) else {
            continue;
        };
        let title = entry
            .title
            .map(|value| value.content)
            .unwrap_or_else(|| "Untitled security story".to_string());
        let summary = entry.summary.map(|value| value.content);
        let evidence = EvidenceSource {
            publisher: source.name.clone(),
            url: link.clone(),
            source_type: source.source_type.clone(),
            trust_tier: source.trust_tier.clone(),
        };
        stories.push(Story {
            story_id: String::new(),
            title,
            summary,
            canonical_url: link,
            discovered_from: source.name.clone(),
            original_publication_at: Some(published),
            latest_update_at: updated.map(|value| value.with_timezone(&Utc)),
            incident_at: None,
            reporting_date_ist: published.with_timezone(&Asia_Kolkata).date_naive().to_string(),
            evidence: vec![evidence],
            verification_status: VerificationStatus::PendingReview,
            verification_notes: vec![
                "Candidate discovered from an RSS feed; factual claims have not been independently verified."
                    .to_string(),
                "Confirm the underlying incident using primary evidence and independent corroboration."
                    .to_string(),
            ],
            soc_analysis: None,
            mitre_attack: Vec::new(),
        });
    }
    Ok(stories)
}

fn stable_id(value: &str) -> String {
    let digest = Sha256::digest(value.as_bytes());
    format!("{:x}", digest)[..16].to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::{Datelike, Timelike};

    #[test]
    fn reporting_window_is_full_ist_calendar_day() {
        let date = NaiveDate::from_ymd_opt(2026, 12, 19).unwrap();
        let start = Asia_Kolkata
            .from_local_datetime(&date.and_hms_opt(0, 0, 0).unwrap())
            .single()
            .unwrap()
            .with_timezone(&Utc);
        let end = Asia_Kolkata
            .from_local_datetime(
                &date.succ_opt().unwrap().and_hms_opt(0, 0, 0).unwrap(),
            )
            .single()
            .unwrap()
            .with_timezone(&Utc);
        assert_eq!(end - start, chrono::Duration::hours(24));
        assert_eq!(start.hour(), 18);
        assert_eq!(start.day(), 18);
    }

    #[test]
    fn story_id_is_stable() {
        assert_eq!(stable_id("https://example.com/a"), stable_id("https://example.com/a"));
        assert_ne!(stable_id("https://example.com/a"), stable_id("https://example.com/b"));
    }
}
