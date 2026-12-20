use std::{fs, path::{Path, PathBuf}, process::Command};

use anyhow::{bail, Context, Result};

/// Generate local offline speech with eSpeak NG. This is a generic TTS voice,
/// not a clone or conversion of the supplied voice-reference recording.
pub fn generate_narration(input: &Path, output: &Path, voice: &str, speed: u16, pitch: u8) -> Result<PathBuf> {
    let text = fs::read_to_string(input).with_context(|| format!("read narration script {}", input.display()))?;
    anyhow::ensure!(!text.trim().is_empty(), "narration script is empty");
    anyhow::ensure!((100..=220).contains(&speed), "speech speed must be between 100 and 220 words per minute");
    anyhow::ensure!((0..=99).contains(&pitch), "pitch must be between 0 and 99");
    if let Some(parent) = output.parent() { fs::create_dir_all(parent)?; }

    // Use the supported SSML subset to preserve paragraph pauses and avoid a
    // flat, uninterrupted read. This improves pacing, not voice identity.
    let spoken = to_ssml(text.trim());
    let result = Command::new("espeak-ng")
        .args(["-m", "-v", voice, "-s", &speed.to_string(), "-p", &pitch.to_string(), "-g", "2", "-w"])
        .arg(output)
        .arg(spoken)
        .output()
        .context("execute espeak-ng; install eSpeak NG and ensure it is on PATH")?;
    if !result.status.success() {
        bail!("eSpeak NG failed: {}", String::from_utf8_lossy(&result.stderr));
    }
    anyhow::ensure!(output.is_file() && fs::metadata(output)?.len() > 44, "TTS did not create a WAV file");
    let header = fs::read(output)?;
    anyhow::ensure!(header.starts_with(b"RIFF") && header.get(8..12) == Some(b"WAVE"), "TTS output is not a valid WAV file");
    let probe = Command::new("ffprobe")
        .args(["-v", "error", "-show_entries", "format=duration", "-of", "default=noprint_wrappers=1:nokey=1"])
        .arg(output)
        .output()
        .context("run ffprobe to validate narration WAV")?;
    anyhow::ensure!(probe.status.success(), "ffprobe could not inspect narration WAV");
    let duration = String::from_utf8_lossy(&probe.stdout).trim().parse::<f64>()
        .context("ffprobe returned invalid narration duration")?;
    anyhow::ensure!(duration > 0.5, "narration WAV is unexpectedly short");
    Ok(output.to_path_buf())
}


fn to_ssml(text: &str) -> String {
    let paragraphs: Vec<String> = text
        .split("\n\n")
        .map(str::trim)
        .filter(|paragraph| !paragraph.is_empty())
        .map(|paragraph| {
            paragraph
                .replace('&', "&amp;")
                .replace('<', "&lt;")
                .replace('>', "&gt;")
        })
        .collect();
    format!("<speak>{}</speak>", paragraphs.join("<break time=\\"350ms\\"/>"))
}
\n#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ssml_escapes_markup_and_adds_paragraph_pauses() {
        let markup = to_ssml("First <alert> & update.\\n\\nSecond paragraph.");
        assert!(markup.contains("&lt;alert&gt; &amp; update."));
        assert!(markup.contains("<break time=\\"350ms\\"/>"));
    }
    use tempfile::tempdir;

    #[test]
    fn rejects_empty_narration_script() {
        let dir = tempdir().expect("temporary directory");
        let input = dir.path().join("empty.txt");
        fs::write(&input, "  ").expect("script");
        assert!(generate_narration(&input, &dir.path().join("out.wav"), "en-in+f3", 155, 55).is_err());
    }

    #[test]
    fn generates_valid_wav_when_tts_is_installed() {
        if Command::new("espeak-ng").arg("--version").output().is_err() { return; }
        if Command::new("ffprobe").arg("-version").output().is_err() { return; }
        let dir = tempdir().expect("temporary directory");
        let input = dir.path().join("script.txt");
        let output = dir.path().join("voice.wav");
        fs::write(&input, "This is a cybersecurity narration test.").expect("script");
        generate_narration(&input, &output, "en-in+f3", 155, 55).expect("narration");
    }
}
