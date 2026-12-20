use std::{
    collections::BTreeSet,
    fs,
    path::{Path, PathBuf},
    process::Command,
};

use anyhow::{Context, Result};
use chrono::NaiveDate;
use serde_json::{json, Value};

use crate::media;

const MAX_TITLE_CHARS: usize = 100;

pub fn generate_package(report_path: &Path, video_path: &Path, output_dir: &Path) -> Result<PathBuf> {
    let report: Value = serde_json::from_slice(
        &fs::read(report_path).with_context(|| format!("read research report {}", report_path.display()))?,
    )
    .context("parse research report JSON")?;

    let minimum = report["minimum_verified_stories"].as_u64().unwrap_or(1) as usize;
    let gate_passed = report["publication_gate_passed"].as_bool().unwrap_or(false);
    let stories = report["stories"]
        .as_array()
        .context("research report has no stories array")?;
    let verified: Vec<&Value> = stories
        .iter()
        .filter(|story| story["verification_status"].as_str() == Some("verified"))
        .collect();

    anyhow::ensure!(gate_passed, "publication gate has not passed; verify stories before creating a publication package");
    anyhow::ensure!(verified.len() >= minimum, "only {} verified stories are available; {} required", verified.len(), minimum);
    anyhow::ensure!(video_path.is_file(), "final video does not exist: {}", video_path.display());

    let reporting_date = report["reporting_date_ist"]
        .as_str()
        .context("research report has no reporting_date_ist")?;
    NaiveDate::parse_from_str(reporting_date, "%Y-%m-%d")
        .context("research reporting_date_ist must use YYYY-MM-DD")?;
    let duration = probe_duration(video_path)?;
    anyhow::ensure!(duration >= 1.0, "final video is too short to publish");

    let lead = verified[0]["title"]
        .as_str()
        .filter(|title| !title.trim().is_empty())
        .context("lead verified story has no title")?;
    let title = youtube_title(lead);
    let thumbnail_title = verified
        .iter()
        .take(2)
        .filter_map(|story| story["title"].as_str())
        .collect::<Vec<_>>()
        .join("  •  ");
    let thumbnail_path = output_dir.join("thumbnail.png");

    fs::create_dir_all(output_dir)?;
    media::generate_thumbnail(&thumbnail_title, &thumbnail_path)?;

    let chapters = build_chapters(&verified, duration);
    let hashtags = vec![
        "#Cybersecurity".to_string(),
        "#ThreatIntelligence".to_string(),
        "#InfoSec".to_string(),
    ];
    let tags = build_tags(&verified);
    let description = build_description(reporting_date, &verified, &chapters, &hashtags);

    let metadata_path = output_dir.join("youtube-metadata.json");
    let description_path = output_dir.join("youtube-description.txt");
    let metadata = json!({
        "status": "draft_review_required",
        "reporting_date_ist": reporting_date,
        "title": title,
        "description": description,
        "tags": tags,
        "hashtags": hashtags,
        "chapters": chapters,
        "thumbnail": thumbnail_path,
        "final_video": video_path,
        "duration_seconds": duration,
        "verified_story_count": verified.len(),
        "publication_gate_passed": gate_passed,
        "verification_disclaimer": "Stories are marked verified only after analyst attestation against primary evidence and independent corroboration. This package does not represent automated fact-checking.",
        "chapter_timing_note": "Story chapter positions are evenly distributed estimates. Review them against the final narration before upload."
    });
    fs::write(&metadata_path, serde_json::to_vec_pretty(&metadata)?)?;
    fs::write(&description_path, description)?;
    Ok(metadata_path)
}

fn youtube_title(lead: &str) -> String {
    let suffix = " | Cybersecurity News";
    let budget = MAX_TITLE_CHARS.saturating_sub(suffix.chars().count());
    let clean = lead.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut head: String = clean.chars().take(budget).collect();
    while head.ends_with(char::is_whitespace) {
        head.pop();
    }
    format!("{head}{suffix}")
}

fn build_chapters(stories: &[&Value], duration: f64) -> Vec<Value> {
    let intro = 0.0;
    let usable = (duration - 5.0).max(0.0);
    let mut chapters = vec![json!({"time_seconds": intro, "timestamp": "00:00", "title": "Introduction"})];
    if stories.is_empty() {
        return chapters;
    }

    let start = (duration * 0.04).min(30.0);
    let span = (usable - start).max(0.0);
    for (index, story) in stories.iter().enumerate() {
        let seconds = start + span * index as f64 / stories.len() as f64;
        let title = story["title"].as_str().unwrap_or("Verified security update");
        chapters.push(json!({
            "time_seconds": seconds.round(),
            "timestamp": chapter_timestamp(seconds),
            "title": title.chars().take(72).collect::<String>()
        }));
    }
    chapters
}

fn chapter_timestamp(seconds: f64) -> String {
    let total = seconds.max(0.0).floor() as u64;
    let hours = total / 3600;
    let minutes = (total % 3600) / 60;
    let secs = total % 60;
    if hours > 0 {
        format!("{hours}:{minutes:02}:{secs:02}")
    } else {
        format!("{minutes:02}:{secs:02}")
    }
}

fn build_tags(stories: &[&Value]) -> Vec<String> {
    let mut tags = BTreeSet::from([
        "cybersecurity".to_string(),
        "cyber security news".to_string(),
        "threat intelligence".to_string(),
        "SOC analysis".to_string(),
        "incident response".to_string(),
        "information security".to_string(),
        "MITRE ATT&CK".to_string(),
        "CTIA".to_string(),
    ]);
    for story in stories {
        if let Some(title) = story["title"].as_str() {
            for word in title.split(|ch: char| !ch.is_ascii_alphanumeric()) {
                let word = word.to_ascii_lowercase();
                if word.len() >= 4 {
                    tags.insert(word);
                }
            }
        }
        if let Some(techniques) = story["mitre_attack"].as_array() {
            for technique in techniques.iter().filter_map(Value::as_str) {
                tags.insert(technique.to_string());
            }
        }
    }
    let mut result = Vec::new();
    let mut length = 0usize;
    for tag in tags {
        let added = tag.chars().count() + usize::from(!result.is_empty());
        if length + added > 480 {
            break;
        }
        length += added;
        result.push(tag);
    }
    result
}

fn build_description(
    date: &str,
    stories: &[&Value],
    chapters: &[Value],
    hashtags: &[String],
) -> String {
    let mut text = format!(
        "Cybersecurity and threat-intelligence briefing for {date} (Asia/Kolkata).\n\nThis episode covers analyst-verified security stories, their operational impact, SOC observations, and defensive takeaways. Story verification is based on analyst review of primary evidence and independent corroboration; it is not automated fact-checking.\n\nCHAPTERS\n"
    );
    for chapter in chapters {
        text.push_str(&format!(
            "{} {}\n",
            chapter["timestamp"].as_str().unwrap_or("00:00"),
            chapter["title"].as_str().unwrap_or("Update")
        ));
    }
    text.push_str("\nSTORIES AND SOURCES\n");
    for (index, story) in stories.iter().enumerate() {
        text.push_str(&format!(
            "\n{}. {}\n",
            index + 1,
            story["title"].as_str().unwrap_or("Verified security update")
        ));
        if let Some(analysis) = story["soc_analysis"].as_str() {
            text.push_str(&format!("SOC analysis: {}\n", analysis.trim()));
        }
        if let Some(url) = story["canonical_url"].as_str() {
            text.push_str(&format!("Story: {url}\n"));
        }
        if let Some(evidence) = story["evidence"].as_array() {
            for item in evidence {
                if let Some(url) = item["url"].as_str() {
                    text.push_str(&format!("Evidence: {url}\n"));
                }
            }
        }
        if let Some(techniques) = story["mitre_attack"].as_array() {
            let ids: Vec<&str> = techniques.iter().filter_map(Value::as_str).collect();
            if !ids.is_empty() {
                text.push_str(&format!("MITRE ATT&CK: {}\n", ids.join(", ")));
            }
        }
    }
    text.push_str("\nDISCLAIMER\nThis briefing is for security awareness and defensive education. Confirm applicability and indicators in your own environment before taking action. MITRE ATT&CK mappings are included only where supplied by the analyst.\n\n");
    text.push_str(&hashtags.join(" "));
    text
}

fn probe_duration(video: &Path) -> Result<f64> {
    let output = Command::new("ffprobe")
        .args([
            "-v", "error", "-show_entries", "format=duration",
            "-of", "default=noprint_wrappers=1:nokey=1",
        ])
        .arg(video)
        .output()
        .context("run ffprobe to measure final video duration")?;
    anyhow::ensure!(output.status.success(), "ffprobe could not inspect final video");
    let duration: f64 = String::from_utf8_lossy(&output.stdout)
        .trim()
        .parse()
        .context("ffprobe returned an invalid video duration")?;
    anyhow::ensure!(duration.is_finite() && duration > 0.0, "invalid final video duration");
    Ok(duration)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn title_stays_within_youtube_limit() {
        let title = youtube_title(&"Security update ".repeat(20));
        assert!(title.chars().count() <= MAX_TITLE_CHARS);
        assert!(title.ends_with("| Cybersecurity News"));
    }

    #[test]
    fn chapter_timestamps_are_formatted_for_long_videos() {
        assert_eq!(chapter_timestamp(3661.0), "1:01:01");
        assert_eq!(chapter_timestamp(125.0), "02:05");
    }

    #[test]
    fn chapters_start_at_zero_and_include_each_verified_story() {
        let stories = vec![
            json!({"title":"First incident"}),
            json!({"title":"Second incident"}),
        ];
        let refs: Vec<&Value> = stories.iter().collect();
        let chapters = build_chapters(&refs, 1200.0);
        assert_eq!(chapters.len(), 3);
        assert_eq!(chapters[0]["timestamp"], "00:00");
    }
}
