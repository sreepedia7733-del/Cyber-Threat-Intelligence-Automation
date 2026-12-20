use std::{fs, path::{Path, PathBuf}, process::Command};

use anyhow::{bail, Context, Result};

/// Generate narration locally. The default neural backend uses a small
/// Indian-English female ONNX voice; eSpeak NG remains available as fallback.
/// The supplied recording is a style reference only and is never used as audio.
pub fn generate_narration(
    input: &Path,
    output: &Path,
    engine: &str,
    voice: &str,
    speed: u16,
    pitch: u8,
    neural_speed: f32,
    model_id: &str,
    tts_script: &Path,
) -> Result<PathBuf> {
    let text = fs::read_to_string(input)
        .with_context(|| format!("read narration script {}", input.display()))?;
    anyhow::ensure!(!text.trim().is_empty(), "narration script is empty");
    if let Some(parent) = output.parent() {
        fs::create_dir_all(parent)?;
    }
    if output.exists() {
        fs::remove_file(output).with_context(|| format!("replace {}", output.display()))?;
    }

    match engine {
        "neural" => {
            anyhow::ensure!((0.5..=1.5).contains(&neural_speed), "neural speed must be between 0.5 and 1.5");
            anyhow::ensure!(tts_script.is_file(), "neural TTS adapter not found: {}", tts_script.display());
            let python = if cfg!(windows) { "python" } else { "python3" };
            let result = Command::new(python)
                .arg(tts_script)
                .arg("--input").arg(input)
                .arg("--output").arg(output)
                .arg("--model-id").arg(model_id)
                .arg("--voice").arg(voice)
                .arg("--speed").arg(neural_speed.to_string())
                .output()
                .context("run neural TTS adapter; install requirements-tts.txt first")?;
            if !result.status.success() {
                bail!("neural TTS failed: {}", String::from_utf8_lossy(&result.stderr));
            }
        }
        "espeak-ng" => {
            anyhow::ensure!((100..=220).contains(&speed), "eSpeak speed must be between 100 and 220 words per minute");
            anyhow::ensure!(pitch <= 99, "eSpeak pitch must be between 0 and 99");
            let result = Command::new("espeak-ng")
                .args(["-v", voice, "-s", &speed.to_string(), "-p", &pitch.to_string(), "-g", "2", "-w"])
                .arg(output)
                .arg(text.trim())
                .output()
                .context("execute espeak-ng; install eSpeak NG and ensure it is on PATH")?;
            if !result.status.success() {
                bail!("eSpeak NG failed: {}", String::from_utf8_lossy(&result.stderr));
            }
        }
        other => bail!("unknown TTS engine '{other}'; use 'neural' or 'espeak-ng'"),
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

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn rejects_empty_narration_script() {
        let dir = tempdir().expect("temporary directory");
        let input = dir.path().join("empty.txt");
        fs::write(&input, "  ").expect("script");
        assert!(generate_narration(
            &input, &dir.path().join("out.wav"), "espeak-ng", "en-in+f3",
            155, 55, 1.0, "sulabhkatiyar/indic-tiny-tts-english",
            Path::new("scripts/neural_tts.py")
        ).is_err());
    }

    #[test]
    fn rejects_unknown_engine() {
        let dir = tempdir().expect("temporary directory");
        let input = dir.path().join("script.txt");
        fs::write(&input, "Hello").expect("script");
        assert!(generate_narration(
            &input, &dir.path().join("out.wav"), "unknown", "female",
            155, 55, 1.0, "sulabhkatiyar/indic-tiny-tts-english",
            Path::new("scripts/neural_tts.py")
        ).is_err());
    }

    #[test]
    fn generates_valid_espeak_wav_when_tts_is_installed() {
        if Command::new("espeak-ng").arg("--version").output().is_err()
            || Command::new("ffprobe").arg("-version").output().is_err()
        {
            return;
        }
        let dir = tempdir().expect("temporary directory");
        let input = dir.path().join("script.txt");
        let output = dir.path().join("voice.wav");
        fs::write(&input, "This is a cybersecurity narration test.").expect("script");
        generate_narration(
            &input, &output, "espeak-ng", "en-in+f3", 155, 55, 1.0,
            "sulabhkatiyar/indic-tiny-tts-english", Path::new("scripts/neural_tts.py")
        ).expect("narration");
    }
}
