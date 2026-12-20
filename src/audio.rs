use std::{
    env, fs,
    path::{Path, PathBuf},
    process::Command,
    time::Duration,
};

use anyhow::{bail, Context, Result};
use base64::{engine::general_purpose::STANDARD, Engine as _};
use reqwest::blocking::Client;
use serde_json::{json, Value};

/// Environment variable holding the Gemini API key. Never hardcode a key or commit one.
const GEMINI_API_KEY_ENV: &str = "GEMINI_API_KEY";

/// Settings for narration synthesis.
pub struct NarrationOptions<'a> {
    pub engine: &'a str,
    pub voice: &'a str,
    /// eSpeak NG only: words per minute.
    pub speed: u16,
    /// eSpeak NG only: pitch from 0 to 99.
    pub pitch: u8,
    /// Gemini only: the Gemini TTS model ID.
    pub model_id: &'a str,
}

/// Generate narration audio. The default engine calls the hosted Google Gemini TTS API;
/// eSpeak NG remains available as an offline fallback with no network dependency.
/// The supplied recording is a style reference only and is never used as episode audio.
pub fn generate_narration(
    input: &Path,
    output: &Path,
    options: &NarrationOptions<'_>,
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

    match options.engine {
        "gemini" => generate_gemini_narration(text.trim(), output, options)?,
        "espeak-ng" => generate_espeak_narration(&text, output, options)?,
        other => bail!("unknown TTS engine '{other}'; use 'gemini' or 'espeak-ng'"),
    }

    anyhow::ensure!(
        output.is_file() && fs::metadata(output)?.len() > 44,
        "TTS did not create a WAV file"
    );
    let header = fs::read(output)?;
    anyhow::ensure!(
        header.starts_with(b"RIFF") && header.get(8..12) == Some(b"WAVE"),
        "TTS output is not a valid WAV file"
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
        .arg(output)
        .output()
        .context("run ffprobe to validate narration WAV")?;
    anyhow::ensure!(
        probe.status.success(),
        "ffprobe could not inspect narration WAV"
    );
    let duration = String::from_utf8_lossy(&probe.stdout)
        .trim()
        .parse::<f64>()
        .context("ffprobe returned invalid narration duration")?;
    anyhow::ensure!(duration > 0.5, "narration WAV is unexpectedly short");
    Ok(output.to_path_buf())
}

/// Call the hosted Google Gemini TTS API and write its PCM audio out as a WAV file.
fn generate_gemini_narration(
    text: &str,
    output: &Path,
    options: &NarrationOptions<'_>,
) -> Result<()> {
    anyhow::ensure!(
        !options.voice.trim().is_empty(),
        "Gemini voice name must not be empty"
    );
    anyhow::ensure!(
        !options.model_id.trim().is_empty(),
        "Gemini model ID must not be empty"
    );
    let api_key = env::var(GEMINI_API_KEY_ENV).with_context(|| {
        format!("{GEMINI_API_KEY_ENV} is not set; export a Gemini API key to use the gemini engine")
    })?;
    anyhow::ensure!(!api_key.trim().is_empty(), "{GEMINI_API_KEY_ENV} is empty");

    let url = format!(
        "https://generativelanguage.googleapis.com/v1beta/models/{}:generateContent",
        options.model_id
    );
    let body = json!({
        "contents": [{"parts": [{"text": text}]}],
        "generationConfig": {
            "responseModalities": ["AUDIO"],
            "speechConfig": {
                "voiceConfig": {
                    "prebuiltVoiceConfig": {"voiceName": options.voice}
                }
            }
        }
    });

    let client = Client::builder()
        .timeout(Duration::from_secs(120))
        .build()
        .context("build Gemini TTS HTTP client")?;
    let response = client
        .post(&url)
        .header("x-goog-api-key", api_key)
        .json(&body)
        .send()
        .context("call Gemini TTS API")?;

    let status = response.status();
    let payload: Value = response
        .json()
        .context("parse Gemini TTS response as JSON")?;
    if !status.is_success() {
        let message = payload
            .get("error")
            .and_then(|error| error.get("message"))
            .and_then(Value::as_str)
            .unwrap_or("unknown error");
        bail!("Gemini TTS request failed ({status}): {message}");
    }

    let part = payload
        .get("candidates")
        .and_then(|candidates| candidates.get(0))
        .and_then(|candidate| candidate.get("content"))
        .and_then(|content| content.get("parts"))
        .and_then(|parts| parts.get(0))
        .context("Gemini TTS response did not include audio content")?;
    let inline_data = part
        .get("inlineData")
        .context("Gemini TTS response part did not include inline audio data")?;
    let mime_type = inline_data
        .get("mimeType")
        .and_then(Value::as_str)
        .unwrap_or("audio/L16;rate=24000");
    let sample_rate = parse_pcm_sample_rate(mime_type)?;
    let base64_audio = inline_data
        .get("data")
        .and_then(Value::as_str)
        .context("Gemini TTS response inline data had no base64 audio")?;
    let pcm = STANDARD
        .decode(base64_audio)
        .context("decode base64 audio returned by Gemini TTS")?;
    anyhow::ensure!(!pcm.is_empty(), "Gemini TTS returned empty audio");

    write_pcm_as_wav(&pcm, sample_rate, output)
}

/// Gemini TTS returns raw PCM with a mime type like "audio/L16;codec=pcm;rate=24000".
fn parse_pcm_sample_rate(mime_type: &str) -> Result<u32> {
    mime_type
        .split(';')
        .find_map(|segment| segment.trim().strip_prefix("rate="))
        .context("Gemini TTS audio mime type did not include a sample rate")?
        .parse::<u32>()
        .context("Gemini TTS audio sample rate was not a valid number")
}

/// Wrap 16-bit little-endian mono PCM samples in a standard WAV container.
fn write_pcm_as_wav(pcm: &[u8], sample_rate: u32, output: &Path) -> Result<()> {
    let spec = hound::WavSpec {
        channels: 1,
        sample_rate,
        bits_per_sample: 16,
        sample_format: hound::SampleFormat::Int,
    };
    let mut writer = hound::WavWriter::create(output, spec)
        .with_context(|| format!("create WAV writer for {}", output.display()))?;
    for chunk in pcm.chunks_exact(2) {
        let sample = i16::from_le_bytes([chunk[0], chunk[1]]);
        writer
            .write_sample(sample)
            .context("write narration PCM sample")?;
    }
    writer.finalize().context("finalize narration WAV file")?;
    Ok(())
}

/// Offline fallback narration using the local eSpeak NG binary. No network access required.
fn generate_espeak_narration(
    text: &str,
    output: &Path,
    options: &NarrationOptions<'_>,
) -> Result<()> {
    anyhow::ensure!(
        (100..=220).contains(&options.speed),
        "eSpeak speed must be between 100 and 220 words per minute"
    );
    anyhow::ensure!(options.pitch <= 99, "eSpeak pitch must be between 0 and 99");
    let result = Command::new("espeak-ng")
        .args([
            "-v",
            options.voice,
            "-s",
            &options.speed.to_string(),
            "-p",
            &options.pitch.to_string(),
            "-g",
            "2",
            "-w",
        ])
        .arg(output)
        .arg(text.trim())
        .output()
        .context("execute espeak-ng; install eSpeak NG and ensure it is on PATH")?;
    if !result.status.success() {
        bail!(
            "eSpeak NG failed: {}",
            String::from_utf8_lossy(&result.stderr)
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    fn espeak_options<'a>(voice: &'a str, speed: u16, pitch: u8) -> NarrationOptions<'a> {
        NarrationOptions {
            engine: "espeak-ng",
            voice,
            speed,
            pitch,
            model_id: "gemini-2.5-flash-preview-tts",
        }
    }

    #[test]
    fn rejects_empty_narration_script() {
        let dir = tempdir().expect("temporary directory");
        let input = dir.path().join("empty.txt");
        fs::write(&input, "  ").expect("script");
        let options = espeak_options("en-in+f3", 155, 55);
        assert!(generate_narration(&input, &dir.path().join("out.wav"), &options).is_err());
    }

    #[test]
    fn rejects_unknown_engine() {
        let dir = tempdir().expect("temporary directory");
        let input = dir.path().join("script.txt");
        fs::write(&input, "Hello").expect("script");
        let options = NarrationOptions {
            engine: "unknown",
            voice: "female",
            speed: 155,
            pitch: 55,
            model_id: "gemini-2.5-flash-preview-tts",
        };
        assert!(generate_narration(&input, &dir.path().join("out.wav"), &options).is_err());
    }

    #[test]
    fn rejects_gemini_engine_with_empty_voice() {
        // Voice is validated before the API key is read, so this stays offline
        // and does not depend on (or mutate) the process environment.
        let dir = tempdir().expect("temporary directory");
        let input = dir.path().join("script.txt");
        fs::write(&input, "Hello from cybersecurity narration.").expect("script");
        let options = NarrationOptions {
            engine: "gemini",
            voice: "",
            speed: 155,
            pitch: 55,
            model_id: "gemini-2.5-flash-preview-tts",
        };
        let error = generate_narration(&input, &dir.path().join("out.wav"), &options).unwrap_err();
        assert!(error.to_string().contains("voice"));
    }

    #[test]
    fn rejects_gemini_engine_without_api_key() {
        // Only meaningful when the environment doesn't already define a key; skip rather
        // than mutate shared process environment state across parallel test threads.
        if env::var(GEMINI_API_KEY_ENV).is_ok() {
            return;
        }
        let dir = tempdir().expect("temporary directory");
        let input = dir.path().join("script.txt");
        fs::write(&input, "Hello from cybersecurity narration.").expect("script");
        let options = NarrationOptions {
            engine: "gemini",
            voice: "Kore",
            speed: 155,
            pitch: 55,
            model_id: "gemini-2.5-flash-preview-tts",
        };
        let error = generate_narration(&input, &dir.path().join("out.wav"), &options).unwrap_err();
        assert!(error.to_string().contains(GEMINI_API_KEY_ENV));
    }

    #[test]
    fn parses_sample_rate_from_pcm_mime_type() {
        assert_eq!(
            parse_pcm_sample_rate("audio/L16;codec=pcm;rate=24000").unwrap(),
            24_000
        );
        assert!(parse_pcm_sample_rate("audio/L16;codec=pcm").is_err());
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
        let options = espeak_options("en-in+f3", 155, 55);
        generate_narration(&input, &output, &options).expect("narration");
    }
}
