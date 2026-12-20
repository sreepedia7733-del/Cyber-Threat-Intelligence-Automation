use std::{
    fs,
    path::{Path, PathBuf},
};

use anyhow::{Context, Result};

use crate::media;
use crate::publication;
use crate::subtitles;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

const STAGES: [&str; 13] = [
    "structure",
    "storyboard",
    "visual-assets",
    "validate-visuals",
    "animate-scenes",
    "sync-narration",
    "subtitles",
    "transitions",
    "assemble",
    "end-card",
    "quality-check",
    "publication-package",
    "export",
];

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StageRecord {
    pub name: String,
    pub status: String,
    pub artifact: Option<String>,
    pub updated_at: DateTime<Utc>,
    pub message: String,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct PipelineState {
    pub reporting_date: String,
    pub stages: Vec<StageRecord>,
}

impl PipelineState {
    fn new(date: &str) -> Self {
        Self {
            reporting_date: date.to_string(),
            stages: STAGES
                .iter()
                .map(|name| StageRecord {
                    name: (*name).to_string(),
                    status: "pending".to_string(),
                    artifact: None,
                    updated_at: Utc::now(),
                    message: "Waiting for prerequisites".to_string(),
                })
                .collect(),
        }
    }
}

pub fn status(root: &Path, date: &str) -> Result<()> {
    let state = load_state(root, date)?;
    println!("Production status for {}", state.reporting_date);
    for stage in state.stages {
        println!("{:18} {:12} {}", stage.name, stage.status, stage.message);
    }
    Ok(())
}

pub fn run_stage(root: &Path, date: &str, stage: &str, input: Option<&Path>) -> Result<PathBuf> {
    let index = STAGES
        .iter()
        .position(|name| *name == stage)
        .with_context(|| {
            format!(
                "unknown stage '{stage}'. Valid stages: {}",
                STAGES.join(", ")
            )
        })?;
    let mut state = load_state(root, date)?;
    if index > 0 {
        let previous = &state.stages[index - 1];
        anyhow::ensure!(
            previous.status == "completed",
            "stage '{}' cannot run: prerequisite '{}' is {}",
            stage,
            previous.name,
            previous.status
        );
    }
    let stage_dir = root.join(date).join(stage);
    fs::create_dir_all(&stage_dir)?;
    let artifact = stage_dir.join(format!("{stage}.json"));
    state.stages[index].status = "in_progress".to_string();
    state.stages[index].updated_at = Utc::now();
    state.stages[index].message = "Stage started".to_string();
    save_state(root, date, &state)?;

    let result = build_stage_artifact(stage, input, &artifact);
    match result {
        Ok(()) => {
            state.stages[index].status = "completed".to_string();
            state.stages[index].artifact = Some(artifact.display().to_string());
            state.stages[index].updated_at = Utc::now();
            state.stages[index].message = "Artifact created and validated".to_string();
            save_state(root, date, &state)?;
            Ok(artifact)
        }
        Err(error) => {
            state.stages[index].status = "failed".to_string();
            state.stages[index].updated_at = Utc::now();
            state.stages[index].message = error.to_string();
            save_state(root, date, &state)?;
            Err(error)
        }
    }
}

fn build_stage_artifact(stage: &str, input: Option<&Path>, output: &Path) -> Result<()> {
    let input_text = if let Some(path) = input {
        Some(
            fs::read_to_string(path)
                .with_context(|| format!("read stage input {}", path.display()))?,
        )
    } else {
        None
    };
    if stage == "validate-visuals" {
        let manifest = input.context("validate-visuals requires --input <scene-manifest.json>")?;
        media::validate_whiteboard_assets(manifest)?;
        let record = serde_json::json!({
            "stage": stage,
            "created_at": Utc::now(),
            "manifest": manifest,
            "status": "completed",
            "note": "Every SVG title, PPM header, dimensions and pixel payload passed validation."
        });
        fs::write(output, serde_json::to_vec_pretty(&record)?)?;
        return Ok(());
    }

    if stage == "visual-assets" {
        let script = input.context("visual-assets requires --input <approved-script>")?;
        let asset_dir = output
            .parent()
            .context("stage artifact has no parent directory")?
            .join("assets");
        let manifest = media::generate_whiteboard_assets(script, &asset_dir)?;
        let record = serde_json::json!({
            "stage": stage,
            "created_at": Utc::now(),
            "manifest": manifest,
            "status": "completed",
            "note": "Original SVG and PPM whiteboard assets generated from the approved script."
        });
        fs::write(output, serde_json::to_vec_pretty(&record)?)?;
        return Ok(());
    }

    if stage == "animate-scenes" {
        let manifest = input.context("animate-scenes requires --input <scene-manifest.json>")?;
        let video = output.with_extension("mp4");
        let rendered = media::animate_whiteboard_scenes(manifest, &video, None)?;
        let record = serde_json::json!({
            "stage": stage,
            "created_at": Utc::now(),
            "video": rendered,
            "status": "completed",
            "note": "H.264 scene video rendered and checked with ffprobe."
        });
        fs::write(output, serde_json::to_vec_pretty(&record)?)?;
        return Ok(());
    }

    if stage == "assemble" {
        let date_dir = output
            .parent()
            .and_then(Path::parent)
            .context("could not locate production date directory")?;
        let sync_path = date_dir.join("sync-narration").join("sync-narration.json");
        let subtitle_path = date_dir.join("subtitles").join("subtitles.json");
        let sync: serde_json::Value =
            serde_json::from_slice(&fs::read(&sync_path).with_context(|| {
                format!(
                    "read synchronized narration artifact {}",
                    sync_path.display()
                )
            })?)?;
        let subtitles: serde_json::Value = serde_json::from_slice(
            &fs::read(&subtitle_path)
                .with_context(|| format!("read subtitle artifact {}", subtitle_path.display()))?,
        )?;
        let video = sync["video"]
            .as_str()
            .context("sync-narration artifact has no video path")?;
        let srt = subtitles["subtitle_file"]
            .as_str()
            .context("subtitle artifact has no SRT path")?;
        let assembled = output.with_extension("mp4");
        let rendered =
            media::assemble_captioned_video(Path::new(video), Path::new(srt), &assembled)?;
        let record = serde_json::json!({
            "stage": stage,
            "created_at": Utc::now(),
            "video": rendered,
            "subtitles": srt,
            "status": "completed",
            "note": "Narrated H.264 video assembled with burned-in English subtitles and validated with ffprobe."
        });
        fs::write(output, serde_json::to_vec_pretty(&record)?)?;
        return Ok(());
    }

    if stage == "subtitles" {
        let script = input.context("subtitles requires --input <approved-narration.txt>")?;
        let date_dir = output
            .parent()
            .and_then(Path::parent)
            .context("could not locate production date directory")?;
        let sync_record = date_dir.join("sync-narration").join("sync-narration.json");
        let sync: serde_json::Value = serde_json::from_slice(
            &fs::read(&sync_record)
                .with_context(|| format!("read narration artifact {}", sync_record.display()))?,
        )?;
        let audio = sync["audio"]
            .as_str()
            .context("sync-narration artifact has no audio path")?;
        let srt = output.with_extension("srt");
        subtitles::generate_subtitles(script, Path::new(audio), &srt)?;
        let record = serde_json::json!({
            "stage": stage,
            "created_at": Utc::now(),
            "subtitle_file": srt,
            "audio": audio,
            "status": "completed",
            "note": "English SRT generated, validated, and timed proportionally to narration duration; sentence-level forced alignment is not yet available."
        });
        fs::write(output, serde_json::to_vec_pretty(&record)?)?;
        return Ok(());
    }

    if stage == "quality-check" {
        let date_dir = output
            .parent()
            .and_then(Path::parent)
            .context("could not locate production date directory")?;
        let end_card_path = date_dir.join("end-card").join("end-card.json");
        let subtitle_path = date_dir.join("subtitles").join("subtitles.json");
        let end_card: serde_json::Value = serde_json::from_slice(
            &fs::read(&end_card_path)
                .with_context(|| format!("read end-card artifact {}", end_card_path.display()))?,
        )?;
        let subtitles: serde_json::Value = serde_json::from_slice(
            &fs::read(&subtitle_path)
                .with_context(|| format!("read subtitle artifact {}", subtitle_path.display()))?,
        )?;
        let video = end_card["video"]
            .as_str()
            .context("end-card artifact has no final video path")?;
        let srt = subtitles["subtitle_file"]
            .as_str()
            .context("subtitle artifact has no subtitle file path")?;
        let report = media::quality_check_final_video(Path::new(video), Path::new(srt))?;
        let record = serde_json::json!({
            "stage": stage,
            "created_at": Utc::now(),
            "video": video,
            "quality_report": report,
            "status": "completed",
            "note": "Final video passed technical stream, resolution, duration, file integrity and subtitle timing checks."
        });
        fs::write(output, serde_json::to_vec_pretty(&record)?)?;
        return Ok(());
    }

    if stage == "publication-package" {
        let report = input.context("publication-package requires --input <verified-research-report.json>")?;
        let date_dir = output.parent().and_then(Path::parent).context("could not locate production date directory")?;
        let quality_path = date_dir.join("quality-check").join("quality-check.json");
        let quality: serde_json::Value = serde_json::from_slice(&fs::read(&quality_path).with_context(|| format!("read quality-check artifact {}", quality_path.display()))?)?;
        anyhow::ensure!(quality["quality_report"]["status"] == "passed", "publication package requires a passed final-video quality check");
        let video = quality["video"].as_str().context("quality-check artifact has no final video path")?;
        let package_dir = output.parent().context("publication stage has no output directory")?;
        let metadata = publication::generate_package(report, Path::new(video), package_dir)?;
        let record = serde_json::json!({
            "stage": stage, "created_at": Utc::now(), "metadata": metadata,
            "thumbnail": package_dir.join("thumbnail.png"), "status": "completed",
            "note": "Local thumbnail and YouTube metadata generated from analyst-verified stories. Manual review is required; no upload was performed."
        });
        fs::write(output, serde_json::to_vec_pretty(&record)?)?;
        return Ok(());
    }
    if stage == "end-card" {
        let date_dir = output
            .parent()
            .and_then(Path::parent)
            .context("could not locate production date directory")?;
        let assembled_path = date_dir.join("assemble").join("assemble.json");
        let assembled: serde_json::Value = serde_json::from_slice(
            &fs::read(&assembled_path)
                .with_context(|| format!("read assembled video artifact {}", assembled_path.display()))?,
        )?;
        let video = assembled["video"]
            .as_str()
            .context("assemble artifact has no video path")?;
        let final_video = output.with_extension("mp4");
        let rendered = media::append_end_card(Path::new(video), &final_video)?;
        let record = serde_json::json!({
            "stage": stage,
            "created_at": Utc::now(),
            "video": rendered,
            "status": "completed",
            "note": "Five-second CTIA Like, Share and Subscribe end card appended; H.264 video and AAC audio verified."
        });
        fs::write(output, serde_json::to_vec_pretty(&record)?)?;
        return Ok(());
    }

    if stage == "sync-narration" {
        let audio = input.context("sync-narration requires --input <narration.wav>")?;
        let date_dir = output
            .parent()
            .and_then(Path::parent)
            .context("could not locate production date directory")?;
        let visual_record = date_dir.join("visual-assets").join("visual-assets.json");
        let record: serde_json::Value =
            serde_json::from_slice(&fs::read(&visual_record).with_context(|| {
                format!("read visual asset artifact {}", visual_record.display())
            })?)?;
        let manifest = record["manifest"]
            .as_str()
            .context("visual-assets artifact has no scene manifest path")?;
        let narrated = output.with_extension("mp4");
        let rendered =
            media::animate_whiteboard_scenes(Path::new(manifest), &narrated, Some(audio))?;
        let artifact = serde_json::json!({
            "stage": stage,
            "created_at": Utc::now(),
            "video": rendered,
            "audio": audio,
            "status": "completed",
            "note": "Scenes re-rendered to the narration duration; ffprobe confirmed H.264 video and AAC narration streams. Scene timing is distributed evenly pending per-scene narration timestamps."
        });
        fs::write(output, serde_json::to_vec_pretty(&artifact)?)?;
        return Ok(());
    }

    let data = serde_json::json!({
        "stage": stage,
        "created_at": Utc::now(),
        "input_file": input.map(|p| p.display().to_string()),
        "input_text": input_text,
        "status": "completed",
        "note": stage_note(stage),
    });
    let serialized = serde_json::to_string_pretty(&data)?;
    let parsed: serde_json::Value = serde_json::from_str(&serialized)?;
    anyhow::ensure!(parsed["stage"] == stage, "stage artifact validation failed");
    fs::write(output, serialized)?;
    Ok(())
}

fn stage_note(stage: &str) -> &'static str {
    match stage {
        "structure" => "Create ordered intro, story, SOC analysis, takeaway and end-card sections.",
        "storyboard" => "Define scene order, narration references and visual descriptions.",
        "visual-assets" => "Record generated or supplied illustration, diagram and icon assets.",
        "validate-visuals" => {
            "Review visual relevance, spelling, consistency and factual alignment."
        }
        "animate-scenes" => "Record rendered scene clips and their source asset references.",
        "sync-narration" => "Align scene durations with the approved narration audio.",
        "subtitles" => "Record synchronized English subtitle files and technical term checks.",
        "transitions" => "Record transitions and licensed or original background audio.",
        "assemble" => "Assemble validated scene clips in storyboard order.",
        "end-card" => "Append the Like, Share and Subscribe end card.",
        "quality-check" => "Check playback, audio, subtitles, black frames and missing media.",
        "publication-package" => "Generate a local thumbnail and YouTube SEO draft from analyst-verified stories.",
        "export" => "Record final publication-ready MP4 and reviewed publication metadata.",
        _ => "Unknown stage.",
    }
}

fn load_state(root: &Path, date: &str) -> Result<PipelineState> {
    let path = state_path(root, date);
    if path.exists() {
        let raw = fs::read_to_string(&path)?;
        Ok(serde_json::from_str(&raw).context("invalid production state file")?)
    } else {
        Ok(PipelineState::new(date))
    }
}

fn save_state(root: &Path, date: &str, state: &PipelineState) -> Result<()> {
    let path = state_path(root, date);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let temp = path.with_extension("json.tmp");
    fs::write(&temp, serde_json::to_vec_pretty(state)?)?;
    fs::rename(temp, path)?;
    Ok(())
}

fn state_path(root: &Path, date: &str) -> PathBuf {
    root.join(date).join("pipeline-state.json")
}
