use std::{fs, path::Path, process::Command};

use anyhow::{Context, Result};

/// Build readable SRT captions from the approved narration script.
///
/// Cue timing is estimated from each cue's word share of the measured narration
/// duration. This is deterministic and keeps captions within the audio, but it
/// is not phoneme- or sentence-aligned forced alignment.
pub fn generate_subtitles(script: &Path, audio: &Path, output: &Path) -> Result<()> {
    let source = fs::read_to_string(script)
        .with_context(|| format!("read approved narration script {}", script.display()))?;
    anyhow::ensure!(!source.trim().is_empty(), "narration script is empty");
    anyhow::ensure!(
        audio.is_file(),
        "narration audio does not exist: {}",
        audio.display()
    );

    let probe = Command::new("ffprobe")
        .args([
            "-v",
            "error",
            "-show_entries",
            "format=duration",
            "-of",
            "default=noprint_wrappers=1:nokey=1",
        ])
        .arg(audio)
        .output()
        .context("run ffprobe to measure narration duration")?;
    anyhow::ensure!(
        probe.status.success(),
        "ffprobe could not inspect narration audio"
    );
    let duration: f64 = String::from_utf8_lossy(&probe.stdout)
        .trim()
        .parse()
        .context("ffprobe returned an invalid audio duration")?;
    anyhow::ensure!(
        duration.is_finite() && duration > 0.0,
        "narration duration must be positive"
    );

    let sentences = split_sentences(source.trim());
    let mut cues = Vec::new();
    for sentence in sentences {
        cues.extend(wrap_sentence(&sentence, 84));
    }
    anyhow::ensure!(
        !cues.is_empty(),
        "narration script produced no subtitle cues"
    );

    let total_words: usize = cues.iter().map(|cue| cue.split_whitespace().count()).sum();
    let mut elapsed = 0.0f64;
    let mut srt = String::new();
    for (index, cue) in cues.iter().enumerate() {
        let words = cue.split_whitespace().count().max(1);
        let start = elapsed;
        let end = if index + 1 == cues.len() {
            duration
        } else {
            elapsed + duration * words as f64 / total_words as f64
        };
        srt.push_str(&format!(
            "{}\n{} --> {}\n{}\n\n",
            index + 1,
            timestamp(start),
            timestamp(end),
            cue
        ));
        elapsed = end;
    }

    if let Some(parent) = output.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(output, &srt).with_context(|| format!("write subtitles {}", output.display()))?;
    validate_srt(output, duration)?;
    Ok(())
}

fn split_sentences(text: &str) -> Vec<String> {
    let mut result = Vec::new();
    let mut current = String::new();
    for ch in text.chars() {
        current.push(ch);
        if matches!(ch, '.' | '?' | '!' | ';') {
            let sentence = current.trim();
            if !sentence.is_empty() {
                result.push(sentence.to_string());
            }
            current.clear();
        }
    }
    if !current.trim().is_empty() {
        result.push(current.trim().to_string());
    }
    result
}

fn wrap_sentence(sentence: &str, max_chars: usize) -> Vec<String> {
    let mut cues = Vec::new();
    let mut line = String::new();
    for word in sentence.split_whitespace() {
        let next_len = line.chars().count() + usize::from(!line.is_empty()) + word.chars().count();
        if next_len > max_chars && !line.is_empty() {
            cues.push(std::mem::take(&mut line));
        }
        if !line.is_empty() {
            line.push(' ');
        }
        line.push_str(word);
    }
    if !line.is_empty() {
        cues.push(line);
    }
    cues
}

fn timestamp(seconds: f64) -> String {
    let millis = (seconds.max(0.0) * 1000.0).round() as u64;
    let hours = millis / 3_600_000;
    let minutes = (millis % 3_600_000) / 60_000;
    let secs = (millis % 60_000) / 1000;
    let remainder = millis % 1000;
    format!("{hours:02}:{minutes:02}:{secs:02},{remainder:03}")
}

fn validate_srt(path: &Path, audio_duration: f64) -> Result<()> {
    let content = fs::read_to_string(path)?;
    anyhow::ensure!(content.contains(" --> "), "SRT contains no timestamp cues");
    let cue_count = content
        .lines()
        .filter(|line| line.contains(" --> "))
        .count();
    anyhow::ensure!(cue_count > 0, "SRT contains no cues");
    anyhow::ensure!(!content.trim_end().is_empty(), "SRT is empty");
    let last_timestamp = content
        .lines()
        .filter_map(|line| line.split_once(" --> ").map(|(_, end)| end))
        .next_back()
        .context("SRT has no end timestamp")?;
    let parts: Vec<&str> = last_timestamp.split([':', ',']).collect();
    anyhow::ensure!(parts.len() == 4, "invalid final SRT timestamp");
    let end = parts[0].parse::<f64>()? * 3600.0
        + parts[1].parse::<f64>()? * 60.0
        + parts[2].parse::<f64>()?
        + parts[3].parse::<f64>()? / 1000.0;
    anyhow::ensure!(
        end <= audio_duration + 0.02,
        "subtitle timing exceeds narration duration"
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wraps_long_sentences_without_losing_words() {
        let text = "The security operations team investigated suspicious authentication activity across multiple cloud services.";
        let cues = wrap_sentence(text, 42);
        assert!(cues.len() > 1);
        assert_eq!(cues.join(" "), text);
        assert!(cues.iter().all(|cue| cue.chars().count() <= 100));
    }

    #[test]
    fn splits_sentences_and_formats_timestamps() {
        assert_eq!(
            split_sentences("First event. Second event!"),
            vec!["First event.", "Second event!"]
        );
        assert_eq!(timestamp(3661.234), "01:01:01,234");
    }

    #[test]
    fn generates_srt_that_fits_audio_when_ffprobe_available() {
        if Command::new("ffprobe").arg("-version").output().is_err()
            || Command::new("ffmpeg").arg("-version").output().is_err()
        {
            return;
        }
        let dir = tempfile::tempdir().expect("temp dir");
        let script = dir.path().join("script.txt");
        let audio = dir.path().join("audio.wav");
        let output = dir.path().join("captions.srt");
        fs::write(
            &script,
            "First incident update. Analysts reviewed the evidence and confirmed the impact.",
        )
        .expect("script");
        let result = Command::new("ffmpeg")
            .args([
                "-hide_banner",
                "-loglevel",
                "error",
                "-y",
                "-f",
                "lavfi",
                "-i",
                "sine=frequency=440:duration=3",
                "-c:a",
                "pcm_s16le",
            ])
            .arg(&audio)
            .output()
            .expect("create WAV");
        assert!(result.status.success());
        generate_subtitles(&script, &audio, &output).expect("generate SRT");
        let content = fs::read_to_string(output).expect("read SRT");
        assert!(content.contains("00:00:00,000 --> "));
        assert!(content.contains("Analysts reviewed"));
    }
}
