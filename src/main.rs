mod audio;
mod cli;
mod config;
mod media;
mod pipeline;
mod publication;
mod research;
mod subtitles;

use anyhow::{Context, Result};
use chrono::{NaiveDate, Utc};
use chrono_tz::Asia::Kolkata;
use clap::Parser;
use tracing_subscriber::EnvFilter;

use crate::cli::{Cli, Commands};

fn main() -> Result<()> {
    let cli = Cli::parse();
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")),
        )
        .init();

    match cli.command {
        Commands::ValidateConfig { path } => {
            let config = config::AppConfig::load(&path)?;
            println!("Configuration valid: {}", path.display());
            println!("Application: {}", config.application.name);
            println!("Language: {}", config.application.language);
            println!("Timezone: {}", config.application.timezone);
            println!("Publication target: {}", config.publication.time);
            println!(
                "Verified-story threshold: {} of up to {} stories",
                config.publication.minimum_verified_stories, config.publication.maximum_stories
            );
        }
        Commands::Status => {
            println!("Cyber Threat Intelligence Automation");
            println!("Research engine available; stories require independent verification.");
        }
        Commands::Research {
            sources,
            config: config_dir,
            date,
            output,
        } => {
            let config_path = config_dir.join("config/default.toml");
            let app_config = config::AppConfig::load(&config_path).with_context(|| {
                format!("load application config from {}", config_path.display())
            })?;
            let reporting_date = match date {
                Some(value) => NaiveDate::parse_from_str(&value, "%Y-%m-%d")
                    .with_context(|| format!("date must be YYYY-MM-DD, got {value}"))?,
                None => Utc::now()
                    .with_timezone(&Kolkata)
                    .date_naive()
                    .pred_opt()
                    .context("could not calculate previous IST reporting date")?,
            };
            let output_path = research::collect(
                &sources,
                reporting_date,
                &output,
                app_config.publication.minimum_verified_stories,
                app_config.publication.maximum_stories,
            )?;
            println!("Research report written to {}", output_path.display());
            println!("Discovered stories remain pending review until an analyst verifies them.");
        }
        Commands::PipelineStatus { date, root } => {
            pipeline::status(&root, &date)?;
        }
        Commands::RunStage {
            date,
            stage,
            root,
            input,
        } => {
            let artifact = pipeline::run_stage(&root, &date, &stage, input.as_deref())?;
            println!("Stage completed: {}", artifact.display());
        }
        Commands::WhiteboardAssets { input, output } => {
            let manifest = media::generate_whiteboard_assets(&input, &output)?;
            println!("Whiteboard assets created: {}", manifest.display());
        }
        Commands::AnimateScenes {
            manifest,
            output,
            audio,
        } => {
            let video = media::animate_whiteboard_scenes(&manifest, &output, audio.as_deref())?;
            println!("Animated scene video created: {}", video.display());
        }
        Commands::Narrate {
            input,
            output,
            engine,
            voice,
            speed,
            pitch,
            model_id,
        } => {
            let options = audio::NarrationOptions {
                engine: &engine,
                voice: &voice,
                speed,
                pitch,
                model_id: &model_id,
            };
            let wav = audio::generate_narration(&input, &output, &options)?;
            println!("Narration WAV created: {}", wav.display());
            if engine == "gemini" {
                println!("Voice backend: Google Gemini TTS ({voice}, model {model_id}); hosted API, requires GEMINI_API_KEY.");
            } else {
                println!("Voice backend: eSpeak NG ({voice}); offline synthetic fallback.");
            }
            println!("The supplied recording remains a voice-style reference and is not used as episode audio.");
        }
        Commands::GenerateSubtitles {
            input,
            audio,
            output,
        } => {
            subtitles::generate_subtitles(&input, &audio, &output)?;
            println!(
                "English SRT subtitles created and validated: {}",
                output.display()
            );
            println!("Timing is estimated from cue word counts and total narration duration.");
        }
        Commands::VerifyStory {
            report,
            story_id,
            primary_evidence_url,
            corroborating_evidence_url,
            analyst_notes,
            soc_analysis,
            mitre_attack,
            analyst_confirmed,
        } => {
            let (verified, gate) = research::verify_story(research::VerificationInput {
                report_path: &report,
                story_id: &story_id,
                primary_url: &primary_evidence_url,
                corroborating_url: &corroborating_evidence_url,
                analyst_notes: &analyst_notes,
                soc_analysis: &soc_analysis,
                mitre_attack: &mitre_attack,
                analyst_confirmed,
            })?;
            println!("Story verified. Verified stories in report: {verified}");
            println!(
                "Configured publication gate: {}",
                if gate { "PASSED" } else { "NOT PASSED" }
            );
        }
    }

    Ok(())
}
