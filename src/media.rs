use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
};

use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};

const WIDTH: usize = 1280;
const HEIGHT: usize = 720;
const SCENE_SECONDS: f32 = 4.0;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SceneAsset {
    pub index: usize,
    pub title: String,
    pub svg: String,
    pub frame: String,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct SceneManifest {
    pub version: u8,
    pub width: usize,
    pub height: usize,
    pub frames_per_scene_seconds: f32,
    pub scenes: Vec<SceneAsset>,
}

/// Turn an approved script into original, locally generated whiteboard assets.
/// Each non-empty line becomes a scene. No external image/API service is used.
pub fn generate_whiteboard_assets(script: &Path, output: &Path) -> Result<PathBuf> {
    let source = fs::read_to_string(script)
        .with_context(|| format!("read approved script {}", script.display()))?;
    let scenes: Vec<String> = source
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(|line| line.chars().take(110).collect::<String>())
        .take(10)
        .collect();

    if scenes.is_empty() {
        bail!("approved script contains no non-empty scene lines");
    }

    fs::create_dir_all(output)?;
    let mut assets = Vec::new();

    for (offset, title) in scenes.iter().enumerate() {
        let index = offset + 1;
        let svg_path = output.join(format!("scene-{index:03}.svg"));
        let frame_path = output.join(format!("scene-{index:03}.ppm"));

        fs::write(&svg_path, svg_scene(index, title))?;
        write_ppm_frame(&frame_path, index, title)?;

        assets.push(SceneAsset {
            index,
            title: title.clone(),
            svg: svg_path.display().to_string(),
            frame: frame_path.display().to_string(),
        });
    }

    let manifest = SceneManifest {
        version: 1,
        width: WIDTH,
        height: HEIGHT,
        frames_per_scene_seconds: SCENE_SECONDS,
        scenes: assets,
    };
    let manifest_path = output.join("scene-manifest.json");
    fs::write(&manifest_path, serde_json::to_vec_pretty(&manifest)?)?;
    validate_manifest(&manifest)?;

    Ok(manifest_path)
}

/// Validate generated SVG and PPM assets before they enter the animation stage.
pub fn validate_whiteboard_assets(manifest_path: &Path) -> Result<()> {
    let raw = fs::read_to_string(manifest_path).context("read scene manifest for validation")?;
    let manifest: SceneManifest = serde_json::from_str(&raw).context("parse scene manifest")?;
    validate_manifest(&manifest)?;
    let header = format!("P6\n{WIDTH} {HEIGHT}\n255\n");
    for scene in &manifest.scenes {
        let svg =
            fs::read_to_string(&scene.svg).with_context(|| format!("read SVG {}", scene.svg))?;
        anyhow::ensure!(
            svg.contains("<svg") && svg.contains(&xml_escape(&scene.title)),
            "SVG validation failed for scene {}",
            scene.index
        );
        let ppm = fs::read(&scene.frame).with_context(|| format!("read PPM {}", scene.frame))?;
        anyhow::ensure!(
            ppm.starts_with(header.as_bytes()),
            "PPM header invalid for scene {}",
            scene.index
        );
        anyhow::ensure!(
            ppm.len() == header.len() + WIDTH * HEIGHT * 3,
            "PPM pixel payload size invalid for scene {}",
            scene.index
        );
    }
    Ok(())
}

/// Animate generated whiteboard frames into an H.264 MP4 using local FFmpeg.
pub fn animate_whiteboard_scenes(
    manifest_path: &Path,
    output: &Path,
    narration: Option<&Path>,
) -> Result<PathBuf> {
    let raw = fs::read_to_string(manifest_path)
        .with_context(|| format!("read scene manifest {}", manifest_path.display()))?;
    let manifest: SceneManifest = serde_json::from_str(&raw).context("parse scene manifest")?;
    validate_manifest(&manifest)?;
    ensure_ffmpeg()?;

    if let Some(parent) = output.parent() {
        fs::create_dir_all(parent)?;
    }

    let narration_duration = if let Some(audio) = narration {
        anyhow::ensure!(
            audio.is_file(),
            "narration audio file does not exist: {}",
            audio.display()
        );
        Some(probe_duration(audio)?)
    } else {
        None
    };
    let scene_seconds = narration_duration
        .map(|duration| duration / manifest.scenes.len() as f64)
        .unwrap_or(manifest.frames_per_scene_seconds as f64);
    let scene_frames = (scene_seconds * 30.0).round().max(1.0) as u32;

    let concat_path = output.with_extension("concat.txt");
    let mut concat = String::new();
    for scene in &manifest.scenes {
        let frame = Path::new(&scene.frame);
        anyhow::ensure!(
            frame.is_file(),
            "missing whiteboard frame: {}",
            frame.display()
        );
        concat.push_str(&format!(
            "file '{}'
duration {:.3}
",
            frame
                .display()
                .to_string()
                .replace('\\', "/")
                .replace('\'', "'\\''"),
            scene_seconds
        ));
    }
    let last = manifest.scenes.last().context("manifest has no scenes")?;
    concat.push_str(&format!(
        "file '{}'
",
        last.frame.replace('\\', "/").replace('\'', "'\\''")
    ));
    fs::write(&concat_path, concat)?;

    let silent_output = if narration.is_some() {
        output.with_extension("silent.mp4")
    } else {
        output.to_path_buf()
    };
    let zoom_filter = format!(
        "zoompan=z='min(zoom+0.00025,1.035)':x='iw/2-(iw/zoom/2)':y='ih/2-(ih/zoom/2)':d={scene_frames}:s=1280x720:fps=30,fade=t=in:st=0:d=0.35,format=yuv420p"
    );
    let render = Command::new("ffmpeg")
        .args([
            "-hide_banner",
            "-loglevel",
            "error",
            "-y",
            "-f",
            "concat",
            "-safe",
            "0",
            "-i",
        ])
        .arg(&concat_path)
        .args([
            "-vf",
            &zoom_filter,
            "-c:v",
            "libx264",
            "-preset",
            "medium",
            "-movflags",
            "+faststart",
        ])
        .arg(&silent_output)
        .output()
        .context("execute FFmpeg; install FFmpeg and ensure it is on PATH")?;
    if !render.status.success() {
        bail!("FFmpeg failed: {}", String::from_utf8_lossy(&render.stderr));
    }
    anyhow::ensure!(
        silent_output.is_file() && fs::metadata(&silent_output)?.len() > 1024,
        "FFmpeg did not create a valid non-empty MP4"
    );

    if let Some(audio) = narration {
        let mux = Command::new("ffmpeg")
            .args(["-hide_banner", "-loglevel", "error", "-y", "-i"])
            .arg(&silent_output)
            .arg("-i")
            .arg(audio)
            .args([
                "-map",
                "0:v:0",
                "-map",
                "1:a:0",
                "-c:v",
                "copy",
                "-c:a",
                "aac",
                "-b:a",
                "192k",
                "-shortest",
                "-movflags",
                "+faststart",
            ])
            .arg(output)
            .output()
            .context("mux narration audio into the whiteboard video")?;
        if !mux.status.success() {
            bail!(
                "FFmpeg audio mux failed: {}",
                String::from_utf8_lossy(&mux.stderr)
            );
        }
        fs::remove_file(&silent_output).context("remove temporary silent video")?;
    }

    let probe = Command::new("ffprobe")
        .args([
            "-v",
            "error",
            "-show_entries",
            "stream=codec_type,codec_name,width,height",
            "-of",
            "csv=p=0",
        ])
        .arg(output)
        .output()
        .context("execute ffprobe to validate the rendered video")?;
    anyhow::ensure!(
        probe.status.success(),
        "ffprobe could not inspect the rendered MP4"
    );
    let stream_info = String::from_utf8_lossy(&probe.stdout);
    anyhow::ensure!(
        stream_info.contains("video")
            && stream_info.contains("h264")
            && stream_info.contains("1280")
            && stream_info.contains("720"),
        "rendered MP4 must contain a 1280x720 H.264 video stream; ffprobe reported: {stream_info}"
    );
    if narration.is_some() {
        anyhow::ensure!(
            stream_info.contains("audio") && stream_info.contains("aac"),
            "narrated video must contain an AAC audio stream; ffprobe reported: {stream_info}"
        );
    }
    let duration = probe_duration(output)?;
    let expected_minimum = narration_duration
        .unwrap_or(manifest.scenes.len() as f64 * manifest.frames_per_scene_seconds as f64)
        * 0.90;
    anyhow::ensure!(
        duration >= expected_minimum,
        "video duration {duration:.2}s is shorter than expected {expected_minimum:.2}s"
    );
    Ok(output.to_path_buf())
}

/// Burn validated English subtitles into a narrated MP4 and verify the result.
pub fn assemble_captioned_video(video: &Path, subtitles: &Path, output: &Path) -> Result<PathBuf> {
    anyhow::ensure!(
        video.is_file(),
        "source video does not exist: {}",
        video.display()
    );
    anyhow::ensure!(
        subtitles.is_file(),
        "subtitle file does not exist: {}",
        subtitles.display()
    );
    let subtitle_text = fs::read_to_string(subtitles)?;
    anyhow::ensure!(
        subtitle_text.contains(" --> "),
        "subtitle file contains no SRT cues"
    );
    ensure_ffmpeg()?;
    if let Some(parent) = output.parent() {
        fs::create_dir_all(parent)?;
    }

    let subtitle_path = subtitles.canonicalize()?;
    let escaped = subtitle_path
        .to_string_lossy()
        .replace('\\', "\\\\")
        .replace(':', "\\:")
        .replace('\'', "\\'");
    let filter = format!(
        "subtitles=filename='{escaped}':force_style='FontName=Arial,FontSize=22,PrimaryColour=&H00FFFFFF,OutlineColour=&H00101010,BorderStyle=1,Outline=2,Shadow=0,Alignment=2,MarginV=32'"
    );
    let render = Command::new("ffmpeg")
        .args(["-hide_banner", "-loglevel", "error", "-y", "-i"])
        .arg(video)
        .args([
            "-vf",
            &filter,
            "-map",
            "0:v:0",
            "-map",
            "0:a?",
            "-c:v",
            "libx264",
            "-preset",
            "medium",
            "-crf",
            "18",
            "-c:a",
            "copy",
            "-movflags",
            "+faststart",
        ])
        .arg(output)
        .output()
        .context("burn subtitles into the narrated video with FFmpeg")?;
    if !render.status.success() {
        bail!(
            "subtitle assembly failed: {}",
            String::from_utf8_lossy(&render.stderr)
        );
    }
    anyhow::ensure!(
        output.is_file() && fs::metadata(output)?.len() > 1024,
        "assembled video is empty"
    );
    let probe = Command::new("ffprobe")
        .args([
            "-v",
            "error",
            "-show_entries",
            "stream=codec_type,codec_name,width,height",
            "-of",
            "csv=p=0",
        ])
        .arg(output)
        .output()
        .context("probe assembled captioned video")?;
    anyhow::ensure!(
        probe.status.success(),
        "ffprobe could not inspect assembled video"
    );
    let streams = String::from_utf8_lossy(&probe.stdout);
    anyhow::ensure!(
        streams.contains("video") && streams.contains("h264"),
        "assembled video has no H.264 video stream: {streams}"
    );
    anyhow::ensure!(
        streams.contains("audio"),
        "assembled narrated video has no audio stream"
    );
    anyhow::ensure!(
        probe_duration(output)? > 0.5,
        "assembled video duration is invalid"
    );
    Ok(output.to_path_buf())
}

/// Append a five-second branded Like, Share and Subscribe end card.
pub fn append_end_card(video: &Path, output: &Path) -> Result<PathBuf> {
    anyhow::ensure!(video.is_file(), "assembled video does not exist: {}", video.display());
    ensure_ffmpeg()?;
    let source_probe = Command::new("ffprobe")
        .args(["-v", "error", "-show_entries", "stream=codec_type", "-of", "csv=p=0"])
        .arg(video)
        .output()
        .context("probe assembled video before adding end card")?;
    anyhow::ensure!(source_probe.status.success(), "could not probe assembled video");
    anyhow::ensure!(
        String::from_utf8_lossy(&source_probe.stdout).contains("audio"),
        "end-card input must contain narration audio"
    );

    if let Some(parent) = output.parent() {
        fs::create_dir_all(parent)?;
    }
    let temp_dir = output.parent().unwrap_or_else(|| Path::new("."));
    let card = temp_dir.join("ctia-end-card.ppm");
    let mut pixels = vec![250u8; WIDTH * HEIGHT * 3];
    for y in (0..HEIGHT).step_by(32) {
        for x in 0..WIDTH {
            set_pixel(&mut pixels, x, y, [232, 238, 243]);
        }
    }
    for x in (0..WIDTH).step_by(32) {
        for y in 0..HEIGHT {
            set_pixel(&mut pixels, x, y, [232, 238, 243]);
        }
    }
    rect(&mut pixels, 72, 66, 1136, 588, [255, 255, 255]);
    outline_rect(&mut pixels, 72, 66, 1136, 588, 5, [45, 52, 60]);
    rect(&mut pixels, 112, 142, 1056, 8, [40, 120, 200]);
    draw_text(&mut pixels, 310, 235, "CYBER THREAT INTELLIGENCE", 5, [37, 44, 52]);
    draw_text(&mut pixels, 470, 340, "LIKE  SHARE  SUBSCRIBE", 6, [40, 120, 200]);
    draw_text(&mut pixels, 390, 475, "STAY INFORMED  STAY SECURE", 4, [55, 63, 72]);
    let mut ppm = format!("P6\n{WIDTH} {HEIGHT}\n255\n").into_bytes();
    ppm.extend_from_slice(&pixels);
    fs::write(&card, ppm)?;

    let render = Command::new("ffmpeg")
        .args(["-hide_banner", "-loglevel", "error", "-y", "-i"])
        .arg(video)
        .args(["-loop", "1", "-framerate", "30", "-t", "5", "-i"])
        .arg(&card)
        .args([
            "-f", "lavfi", "-i", "anullsrc=r=48000:cl=stereo",
            "-filter_complex",
            "[0:v]setpts=PTS-STARTPTS[v0];[1:v]trim=duration=5,setpts=PTS-STARTPTS[v1];[v0][v1]concat=n=2:v=1:a=0[v];[0:a]asetpts=PTS-STARTPTS[a0];[2:a]atrim=duration=5,asetpts=PTS-STARTPTS[a1];[a0][a1]concat=n=2:v=0:a=1[a]",
            "-map", "[v]", "-map", "[a]", "-c:v", "libx264", "-preset", "medium",
            "-crf", "18", "-pix_fmt", "yuv420p", "-c:a", "aac", "-b:a", "192k",
            "-movflags", "+faststart",
        ])
        .arg(output)
        .output()
        .context("append branded end card with a silent audio tail")?;
    let _ = fs::remove_file(&card);
    if !render.status.success() {
        bail!("end-card rendering failed: {}", String::from_utf8_lossy(&render.stderr));
    }
    anyhow::ensure!(
        output.is_file() && fs::metadata(output)?.len() > 1024,
        "end-card video is empty"
    );
    let probe = Command::new("ffprobe")
        .args(["-v", "error", "-show_entries", "stream=codec_type,codec_name,width,height", "-of", "csv=p=0"])
        .arg(output)
        .output()
        .context("validate end-card video")?;
    anyhow::ensure!(probe.status.success(), "ffprobe could not inspect end-card video");
    let streams = String::from_utf8_lossy(&probe.stdout);
    anyhow::ensure!(
        streams.contains("video") && streams.contains("h264")
            && streams.contains("audio") && streams.contains("aac"),
        "end-card export must contain H.264 video and AAC audio: {streams}"
    );
    anyhow::ensure!(
        probe_duration(output)? >= probe_duration(video)? + 4.5,
        "end card was not appended for the expected duration"
    );
    Ok(output.to_path_buf())
}

/// Run final technical checks on the exported video and its subtitle source.
pub fn quality_check_final_video(video: &Path, subtitles: &Path) -> Result<serde_json::Value> {
    anyhow::ensure!(video.is_file(), "final video does not exist: {}", video.display());
    anyhow::ensure!(subtitles.is_file(), "subtitle file does not exist: {}", subtitles.display());
    let file_size = fs::metadata(video)?.len();
    anyhow::ensure!(file_size > 1024, "final video is unexpectedly small ({file_size} bytes)");
    let srt = fs::read_to_string(subtitles).context("read subtitle file for final QC")?;
    let cues = srt
        .split("\n\n")
        .filter(|block| block.contains(" --> "))
        .collect::<Vec<_>>();
    anyhow::ensure!(!cues.is_empty(), "subtitle file contains no timed cues");

    let probe = Command::new("ffprobe")
        .args([
            "-v", "error", "-show_entries",
            "format=duration:stream=codec_type,codec_name,width,height,duration,sample_rate,channels",
            "-of", "json",
        ])
        .arg(video)
        .output()
        .context("run ffprobe for final video quality check")?;
    anyhow::ensure!(probe.status.success(), "ffprobe failed on final video");
    let metadata: serde_json::Value = serde_json::from_slice(&probe.stdout)
        .context("parse ffprobe JSON for final video")?;
    let duration = metadata["format"]["duration"]
        .as_str()
        .and_then(|value| value.parse::<f64>().ok())
        .or_else(|| metadata["format"]["duration"].as_f64())
        .context("ffprobe did not return a valid video duration")?;
    anyhow::ensure!(duration >= 1.0, "final video duration is too short: {duration:.2}s");

    let streams = metadata["streams"]
        .as_array()
        .context("ffprobe did not return stream metadata")?;
    let video_stream = streams.iter()
        .find(|stream| stream["codec_type"] == "video")
        .context("final export has no video stream")?;
    let audio_stream = streams.iter()
        .find(|stream| stream["codec_type"] == "audio")
        .context("final export has no audio stream")?;
    anyhow::ensure!(video_stream["codec_name"] == "h264", "final video codec must be H.264");
    anyhow::ensure!(video_stream["width"] == WIDTH && video_stream["height"] == HEIGHT,
        "final video must be 1280x720");
    anyhow::ensure!(audio_stream["codec_name"] == "aac", "final audio codec must be AAC");

    let last_subtitle_end = cues.iter().filter_map(|cue| {
        let timing = cue.lines().find(|line| line.contains(" --> "))?;
        let end = timing.split(" --> ").nth(1)?.split_whitespace().next()?;
        let parts = end.split([':', ',']).collect::<Vec<_>>();
        if parts.len() != 4 { return None; }
        let hours = parts[0].parse::<f64>().ok()?;
        let minutes = parts[1].parse::<f64>().ok()?;
        let seconds = parts[2].parse::<f64>().ok()?;
        let millis = parts[3].parse::<f64>().ok()?;
        Some(hours * 3600.0 + minutes * 60.0 + seconds + millis / 1000.0)
    }).fold(0.0_f64, f64::max);
    anyhow::ensure!(last_subtitle_end > 0.0, "subtitle timing could not be parsed");
    anyhow::ensure!(last_subtitle_end <= duration + 0.5,
        "subtitle cues extend beyond the final video ({last_subtitle_end:.2}s > {duration:.2}s)");

    Ok(serde_json::json!({
        "status": "passed",
        "video": video,
        "subtitles": subtitles,
        "file_size_bytes": file_size,
        "duration_seconds": duration,
        "resolution": format!("{}x{}", WIDTH, HEIGHT),
        "video_codec": "h264",
        "audio_codec": "aac",
        "subtitle_cue_count": cues.len(),
        "last_subtitle_end_seconds": last_subtitle_end,
        "checks": [
            "video file exists and is non-empty",
            "H.264 video stream present",
            "1280x720 output resolution",
            "AAC audio stream present",
            "subtitle file contains timed cues",
            "subtitle timing does not exceed video duration"
        ]
    }))
}

fn probe_duration(path: &Path) -> Result<f64> {
    let result = Command::new("ffprobe")
        .args([
            "-v",
            "error",
            "-show_entries",
            "format=duration",
            "-of",
            "default=noprint_wrappers=1:nokey=1",
        ])
        .arg(path)
        .output()
        .context("execute ffprobe to inspect media duration")?;
    anyhow::ensure!(
        result.status.success(),
        "ffprobe could not inspect {}",
        path.display()
    );
    let duration = String::from_utf8_lossy(&result.stdout)
        .trim()
        .parse::<f64>()
        .context("ffprobe returned an invalid media duration")?;
    anyhow::ensure!(
        duration.is_finite() && duration > 0.0,
        "invalid media duration"
    );
    Ok(duration)
}

fn ensure_ffmpeg() -> Result<()> {
    let result = Command::new("ffmpeg")
        .arg("-version")
        .output()
        .context("FFmpeg is required for animation; install FFmpeg and add it to PATH")?;
    anyhow::ensure!(
        result.status.success(),
        "FFmpeg is installed but could not run"
    );
    Ok(())
}

fn validate_manifest(manifest: &SceneManifest) -> Result<()> {
    anyhow::ensure!(manifest.version == 1, "unsupported scene manifest version");
    anyhow::ensure!(
        !manifest.scenes.is_empty() && manifest.scenes.len() <= 10,
        "scene count must be between 1 and 10"
    );
    anyhow::ensure!(
        manifest.width == WIDTH && manifest.height == HEIGHT,
        "unexpected whiteboard frame dimensions"
    );
    Ok(())
}

fn svg_scene(index: usize, title: &str) -> String {
    let safe = xml_escape(title);
    format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="1280" height="720" viewBox="0 0 1280 720">
<rect width="1280" height="720" fill="#fbfcfd"/>
<defs><pattern id="grid" width="32" height="32" patternUnits="userSpaceOnUse"><path d="M32 0H0V32" fill="none" stroke="#e7edf2" stroke-width="1"/></pattern></defs>
<rect width="1280" height="720" fill="url(#grid)"/>
<rect x="72" y="66" width="1136" height="588" rx="24" fill="#fff" stroke="#252b33" stroke-width="5"/>
<path d="M112 146H1168" stroke="#2878c8" stroke-width="8" stroke-linecap="round"/>
<text x="112" y="120" font-family="Arial,sans-serif" font-size="25" font-weight="700" fill="#2878c8">CTIA • WHITEBOARD INTELLIGENCE • SCENE {index:02}</text>
<text x="112" y="226" font-family="Arial,sans-serif" font-size="39" font-weight="700" fill="#252b33">{safe}</text>
<g fill="none" stroke="#343b44" stroke-width="7" stroke-linecap="round" stroke-linejoin="round">
<path d="M420 420L640 320L860 420M420 420L640 530L860 420"/>
<circle cx="420" cy="420" r="48" fill="#eaf3fb"/><circle cx="640" cy="320" r="48" fill="#eaf3fb"/>
<circle cx="860" cy="420" r="48" fill="#eaf3fb"/><circle cx="640" cy="530" r="48" fill="#eaf3fb"/>
<path d="M640 288L663 320L640 352L617 320Z" fill="#2878c8"/>
</g>
<text x="112" y="610" font-family="Arial,sans-serif" font-size="22" fill="#59636e">Research • Detect • Analyse • Respond</text>
</svg>"##
    )
}


/// Render a local 1280x720 PNG thumbnail using the existing CTIA whiteboard artwork.
/// No hosted image service or external asset is required.
pub fn generate_thumbnail(title: &str, output: &Path) -> Result<PathBuf> {
    ensure_ffmpeg()?;
    if let Some(parent) = output.parent() {
        fs::create_dir_all(parent)?;
    }
    let ppm = output.with_extension("thumbnail.ppm");
    let heading = title.chars().take(86).collect::<String>();
    write_ppm_frame(&ppm, 1, &heading)?;
    let rendered = Command::new("ffmpeg")
        .args(["-hide_banner", "-loglevel", "error", "-y", "-i"])
        .arg(&ppm)
        .args(["-frames:v", "1", "-c:v", "png"])
        .arg(output)
        .output()
        .context("convert locally generated thumbnail frame to PNG with FFmpeg")?;
    if !rendered.status.success() {
        bail!("thumbnail PNG conversion failed: {}", String::from_utf8_lossy(&rendered.stderr));
    }
    anyhow::ensure!(output.is_file() && fs::metadata(output)?.len() > 1024, "thumbnail PNG is missing or too small");
    fs::remove_file(ppm)?;
    Ok(output.to_path_buf())
}

fn xml_escape(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

fn write_ppm_frame(path: &Path, scene: usize, title: &str) -> Result<()> {
    let mut pixels = vec![250u8; WIDTH * HEIGHT * 3];

    // Fine light-grey graph-paper grid.
    for y in (0..HEIGHT).step_by(32) {
        for x in 0..WIDTH {
            set_pixel(&mut pixels, x, y, [232, 238, 243]);
        }
    }
    for x in (0..WIDTH).step_by(32) {
        for y in 0..HEIGHT {
            set_pixel(&mut pixels, x, y, [232, 238, 243]);
        }
    }

    // White card and dark outline.
    rect(&mut pixels, 72, 66, 1136, 588, [255, 255, 255]);
    outline_rect(&mut pixels, 72, 66, 1136, 588, 5, [45, 52, 60]);
    rect(&mut pixels, 112, 142, 1056, 8, [40, 120, 200]);

    // Render a readable, scene-specific headline into the actual video frame.
    let title_chars: Vec<char> = title.chars().map(|c| c.to_ascii_uppercase()).collect();
    for (row, chunk) in title_chars.chunks(44).take(2).enumerate() {
        let line_text: String = chunk.iter().collect();
        draw_text(
            &mut pixels,
            112,
            190 + row * 48,
            &line_text,
            4,
            [37, 44, 52],
        );
    }
    draw_text(
        &mut pixels,
        112,
        620,
        &format!("CTIA  /  SCENE {scene:02}"),
        2,
        [40, 120, 200],
    );

    // Connected-node diagram in charcoal and blue. Its topology changes by scene
    // so consecutive scenes are not merely identical copies.
    let topic = title.to_ascii_lowercase();
    let layout = if ["phish", "email", "credential", "social engineering"]
        .iter()
        .any(|k| topic.contains(k))
    {
        0
    } else if ["ransom", "encrypt", "malware", "payload"]
        .iter()
        .any(|k| topic.contains(k))
    {
        1
    } else if ["vulnerab", "exploit", "patch", "cve"]
        .iter()
        .any(|k| topic.contains(k))
    {
        2
    } else if [
        "cloud",
        "identity",
        "account",
        "access",
        "network",
        "intrusion",
    ]
    .iter()
    .any(|k| topic.contains(k))
    {
        3
    } else {
        scene % 4
    };
    match layout {
        0 => {
            line(&mut pixels, 420, 420, 640, 320, [55, 63, 72], 7);
            line(&mut pixels, 640, 320, 860, 420, [55, 63, 72], 7);
            line(&mut pixels, 420, 420, 640, 530, [55, 63, 72], 7);
            line(&mut pixels, 640, 530, 860, 420, [55, 63, 72], 7);
            circle(&mut pixels, 420, 420, 46, [40, 120, 200]);
            circle(&mut pixels, 640, 320, 46, [55, 63, 72]);
            circle(&mut pixels, 860, 420, 46, [55, 63, 72]);
            circle(&mut pixels, 640, 530, 46, [55, 63, 72]);
        }
        1 => {
            for x in [390, 565, 740, 915] {
                rect(&mut pixels, x, 390, 110, 70, [225, 239, 250]);
                outline_rect(&mut pixels, x, 390, 110, 70, 4, [55, 63, 72]);
            }
            line(&mut pixels, 500, 425, 565, 425, [40, 120, 200], 8);
            line(&mut pixels, 675, 425, 740, 425, [40, 120, 200], 8);
            line(&mut pixels, 850, 425, 915, 425, [40, 120, 200], 8);
        }
        2 => {
            circle(&mut pixels, 640, 430, 105, [40, 120, 200]);
            circle(&mut pixels, 640, 430, 68, [55, 63, 72]);
            line(&mut pixels, 640, 325, 640, 250, [55, 63, 72], 8);
            line(&mut pixels, 545, 485, 465, 535, [55, 63, 72], 8);
            line(&mut pixels, 735, 485, 815, 535, [55, 63, 72], 8);
        }
        _ => {
            for (x, y) in [(440, 365), (840, 365), (640, 520)] {
                rect(&mut pixels, x - 48, y - 35, 96, 70, [225, 239, 250]);
                outline_rect(&mut pixels, x - 48, y - 35, 96, 70, 4, [55, 63, 72]);
            }
            line(&mut pixels, 488, 365, 792, 365, [40, 120, 200], 8);
            line(&mut pixels, 470, 400, 610, 485, [55, 63, 72], 8);
            line(&mut pixels, 810, 400, 670, 485, [55, 63, 72], 8);
        }
    }

    // Scene number marker.
    rect(
        &mut pixels,
        112,
        600,
        40 + (scene % 10) * 24,
        8,
        [40, 120, 200],
    );

    let mut file = format!("P6\n{WIDTH} {HEIGHT}\n255\n").into_bytes();
    file.extend_from_slice(&pixels);
    fs::write(path, file)?;
    Ok(())
}

fn draw_text(p: &mut [u8], x: usize, y: usize, text: &str, scale: usize, color: [u8; 3]) {
    let mut cursor = x;
    for ch in text.chars() {
        if ch == ' ' {
            cursor += 4 * scale;
            continue;
        }
        let rows = glyph(ch);
        for (row, bits) in rows.iter().enumerate() {
            for col in 0..5 {
                if bits & (1 << (4 - col)) != 0 {
                    rect(
                        p,
                        cursor + col * scale,
                        y + row * scale,
                        scale,
                        scale,
                        color,
                    );
                }
            }
        }
        cursor += 6 * scale;
        if cursor + 5 * scale >= WIDTH {
            break;
        }
    }
}

fn glyph(ch: char) -> [u8; 7] {
    match ch {
        'A' => [14, 17, 17, 31, 17, 17, 17],
        'B' => [30, 17, 17, 30, 17, 17, 30],
        'C' => [14, 17, 16, 16, 16, 17, 14],
        'D' => [30, 17, 17, 17, 17, 17, 30],
        'E' => [31, 16, 16, 30, 16, 16, 31],
        'F' => [31, 16, 16, 30, 16, 16, 16],
        'G' => [14, 17, 16, 23, 17, 17, 15],
        'H' => [17, 17, 17, 31, 17, 17, 17],
        'I' => [14, 4, 4, 4, 4, 4, 14],
        'J' => [7, 2, 2, 2, 18, 18, 12],
        'K' => [17, 18, 20, 24, 20, 18, 17],
        'L' => [16, 16, 16, 16, 16, 16, 31],
        'M' => [17, 27, 21, 21, 17, 17, 17],
        'N' => [17, 25, 21, 19, 17, 17, 17],
        'O' => [14, 17, 17, 17, 17, 17, 14],
        'P' => [30, 17, 17, 30, 16, 16, 16],
        'Q' => [14, 17, 17, 17, 21, 18, 13],
        'R' => [30, 17, 17, 30, 20, 18, 17],
        'S' => [15, 16, 16, 14, 1, 1, 30],
        'T' => [31, 4, 4, 4, 4, 4, 4],
        'U' => [17, 17, 17, 17, 17, 17, 14],
        'V' => [17, 17, 17, 17, 17, 10, 4],
        'W' => [17, 17, 17, 21, 21, 21, 10],
        'X' => [17, 17, 10, 4, 10, 17, 17],
        'Y' => [17, 17, 10, 4, 4, 4, 4],
        'Z' => [31, 1, 2, 4, 8, 16, 31],
        '0' => [14, 17, 19, 21, 25, 17, 14],
        '1' => [4, 12, 4, 4, 4, 4, 14],
        '2' => [14, 17, 1, 2, 4, 8, 31],
        '3' => [30, 1, 1, 14, 1, 1, 30],
        '4' => [2, 6, 10, 18, 31, 2, 2],
        '5' => [31, 16, 16, 30, 1, 1, 30],
        '6' => [14, 16, 16, 30, 17, 17, 14],
        '7' => [31, 1, 2, 4, 8, 8, 8],
        '8' => [14, 17, 17, 14, 17, 17, 14],
        '9' => [14, 17, 17, 15, 1, 1, 14],
        ':' => [0, 4, 4, 0, 4, 4, 0],
        '.' => [0, 0, 0, 0, 0, 6, 6],
        '-' => [0, 0, 0, 31, 0, 0, 0],
        '/' => [1, 2, 2, 4, 8, 8, 16],
        '?' => [14, 17, 1, 2, 4, 0, 4],
        _ => [0, 0, 0, 0, 0, 0, 0],
    }
}

fn set_pixel(p: &mut [u8], x: usize, y: usize, c: [u8; 3]) {
    if x < WIDTH && y < HEIGHT {
        let i = (y * WIDTH + x) * 3;
        p[i..i + 3].copy_from_slice(&c);
    }
}

fn rect(p: &mut [u8], x: usize, y: usize, w: usize, h: usize, c: [u8; 3]) {
    for yy in y..(y + h).min(HEIGHT) {
        for xx in x..(x + w).min(WIDTH) {
            set_pixel(p, xx, yy, c);
        }
    }
}

fn outline_rect(p: &mut [u8], x: usize, y: usize, w: usize, h: usize, t: usize, c: [u8; 3]) {
    rect(p, x, y, w, t, c);
    rect(p, x, y + h - t, w, t, c);
    rect(p, x, y, t, h, c);
    rect(p, x + w - t, y, t, h, c);
}

fn line(p: &mut [u8], x0: usize, y0: usize, x1: usize, y1: usize, c: [u8; 3], thickness: usize) {
    let dx = x1 as isize - x0 as isize;
    let dy = y1 as isize - y0 as isize;
    let steps = dx.unsigned_abs().max(dy.unsigned_abs()).max(1);

    for i in 0..=steps {
        let x = (x0 as isize + dx * i as isize / steps as isize).max(0) as usize;
        let y = (y0 as isize + dy * i as isize / steps as isize).max(0) as usize;
        let r = thickness / 2;
        rect(
            p,
            x.saturating_sub(r),
            y.saturating_sub(r),
            thickness,
            thickness,
            c,
        );
    }
}

fn circle(p: &mut [u8], cx: usize, cy: usize, radius: usize, c: [u8; 3]) {
    let mut x = radius as isize;
    let mut y = 0isize;
    let mut err = 0isize;

    while x >= y {
        for (dx, dy) in [
            (x, y),
            (y, x),
            (-y, x),
            (-x, y),
            (-x, -y),
            (-y, -x),
            (y, -x),
            (x, -y),
        ] {
            let px = cx as isize + dx;
            let py = cy as isize + dy;
            if px >= 0 && py >= 0 {
                set_pixel(p, px as usize, py as usize, c);
            }
        }
        y += 1;
        if err <= 0 {
            err += 2 * y + 1;
        }
        if err > 0 {
            x -= 1;
            err -= 2 * x + 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn generated_assets_include_title_and_valid_ppm_payload() {
        let dir = tempdir().expect("temporary directory");
        let script = dir.path().join("script.txt");
        let output = dir.path().join("assets");
        fs::write(&script, "Phishing incident analysis\nRansomware response")
            .expect("write script");

        let manifest_path = generate_whiteboard_assets(&script, &output).expect("generate assets");
        let manifest: SceneManifest =
            serde_json::from_slice(&fs::read(&manifest_path).expect("read manifest"))
                .expect("parse manifest");
        assert_eq!(manifest.scenes.len(), 2);

        let svg = fs::read_to_string(&manifest.scenes[0].svg).expect("read SVG");
        assert!(svg.contains("Phishing incident analysis"));
        let ppm = fs::read(&manifest.scenes[0].frame).expect("read PPM");
        let header = format!("P6\n{WIDTH} {HEIGHT}\n255\n");
        assert!(ppm.starts_with(header.as_bytes()));
        assert_eq!(ppm.len(), header.len() + WIDTH * HEIGHT * 3);
    }

    #[test]
    fn visual_validation_rejects_missing_scene_files() {
        let dir = tempdir().expect("temporary directory");
        let script = dir.path().join("script.txt");
        let assets = dir.path().join("assets");
        fs::write(&script, "Phishing email attack").expect("script");
        let manifest = generate_whiteboard_assets(&script, &assets).expect("assets");
        validate_whiteboard_assets(&manifest).expect("valid assets");
        fs::remove_file(assets.join("scene-001.ppm")).expect("remove frame");
        assert!(validate_whiteboard_assets(&manifest).is_err());
    }

    #[test]
    fn narration_render_produces_h264_video_with_aac_audio_when_ffmpeg_available() {
        if Command::new("ffmpeg").arg("-version").output().is_err()
            || Command::new("ffprobe").arg("-version").output().is_err()
        {
            return;
        }
        let dir = tempdir().expect("temporary directory");
        let script = dir.path().join("script.txt");
        let assets = dir.path().join("assets");
        let audio = dir.path().join("narration.wav");
        let narrated = dir.path().join("narrated.mp4");
        fs::write(&script, "Incident detection").expect("script");
        let manifest = generate_whiteboard_assets(&script, &assets).expect("assets");
        let tone = Command::new("ffmpeg")
            .args([
                "-hide_banner",
                "-loglevel",
                "error",
                "-y",
                "-f",
                "lavfi",
                "-i",
                "sine=frequency=440:duration=2",
                "-c:a",
                "pcm_s16le",
            ])
            .arg(&audio)
            .output()
            .expect("create sample WAV");
        assert!(tone.status.success());
        animate_whiteboard_scenes(&manifest, &narrated, Some(&audio)).expect("narrated render");
        let probe = Command::new("ffprobe")
            .args([
                "-v",
                "error",
                "-show_entries",
                "stream=codec_type,codec_name",
                "-of",
                "csv=p=0",
            ])
            .arg(&narrated)
            .output()
            .expect("probe narrated video");
        assert!(probe.status.success());
        let streams = String::from_utf8_lossy(&probe.stdout);
        assert!(streams.contains("h264"));
        assert!(streams.contains("aac"));
    }

    #[test]
    fn topic_titles_select_distinct_visual_layouts() {
        let dir = tempdir().expect("temporary directory");
        let script = dir.path().join("script.txt");
        let out = dir.path().join("assets");
        fs::write(
            &script,
            "Phishing email attack\nRansomware encryption\nCloud identity access",
        )
        .expect("script");
        let manifest = generate_whiteboard_assets(&script, &out).expect("assets");
        let data: SceneManifest =
            serde_json::from_slice(&fs::read(manifest).expect("manifest")).expect("json");
        assert_eq!(data.scenes.len(), 3);
        let first = fs::read(&data.scenes[0].frame).expect("first");
        let second = fs::read(&data.scenes[1].frame).expect("second");
        let third = fs::read(&data.scenes[2].frame).expect("third");
        assert_ne!(first, second);
        assert_ne!(second, third);
    }

    #[test]
    fn svg_text_is_escaped() {
        assert_eq!(xml_escape("<a & \"b\">"), "&lt;a &amp; &quot;b&quot;&gt;");
    }

    #[test]
    fn ffmpeg_exports_a_probeable_h264_video_when_available() {
        if Command::new("ffmpeg").arg("-version").output().is_err() {
            return;
        }
        let dir = tempdir().expect("temporary directory");
        let script = dir.path().join("script.txt");
        let assets = dir.path().join("assets");
        let output = dir.path().join("render.mp4");
        fs::write(&script, "Threat detection\nIncident response").expect("write script");
        let manifest = generate_whiteboard_assets(&script, &assets).expect("generate assets");
        let rendered = animate_whiteboard_scenes(&manifest, &output, None).expect("render MP4");
        assert!(rendered.is_file());
        assert!(fs::metadata(rendered).expect("MP4 metadata").len() > 1024);
    }

    #[test]
    fn final_quality_check_accepts_valid_video_and_subtitles() {
        if Command::new("ffmpeg").arg("-version").output().is_err()
            || Command::new("ffprobe").arg("-version").output().is_err()
        {
            return;
        }
        let dir = tempdir().expect("temporary directory");
        let script = dir.path().join("script.txt");
        let assets = dir.path().join("assets");
        let audio = dir.path().join("narration.wav");
        let narrated = dir.path().join("narrated.mp4");
        let final_video = dir.path().join("final.mp4");
        let srt = dir.path().join("captions.srt");
        fs::write(&script, "Threat intelligence briefing").expect("script");
        let manifest = generate_whiteboard_assets(&script, &assets).expect("assets");
        let tone = Command::new("ffmpeg")
            .args([
                "-hide_banner", "-loglevel", "error", "-y", "-f", "lavfi", "-i",
                "sine=frequency=440:duration=2", "-c:a", "pcm_s16le",
            ])
            .arg(&audio)
            .output()
            .expect("create sample WAV");
        assert!(tone.status.success());
        animate_whiteboard_scenes(&manifest, &narrated, Some(&audio))
            .expect("render narrated video");
        append_end_card(&narrated, &final_video).expect("append end card");
        fs::write(&srt, "1\n00:00:00,000 --> 00:00:01,500\nThreat intelligence briefing\n")
            .expect("write SRT");
        let report = quality_check_final_video(&final_video, &srt).expect("quality check");
        assert_eq!(report["status"], "passed");
        assert_eq!(report["video_codec"], "h264");
        assert_eq!(report["audio_codec"], "aac");
        assert_eq!(report["subtitle_cue_count"], 1);
    }

    #[test]
    fn end_card_appends_five_seconds_and_preserves_audio_when_ffmpeg_available() {
        if Command::new("ffmpeg").arg("-version").output().is_err()
            || Command::new("ffprobe").arg("-version").output().is_err()
        {
            return;
        }
        let dir = tempdir().expect("temporary directory");
        let script = dir.path().join("script.txt");
        let assets = dir.path().join("assets");
        let audio = dir.path().join("narration.wav");
        let narrated = dir.path().join("narrated.mp4");
        let final_video = dir.path().join("final.mp4");
        fs::write(&script, "Threat intelligence briefing").expect("script");
        let manifest = generate_whiteboard_assets(&script, &assets).expect("assets");
        let tone = Command::new("ffmpeg")
            .args([
                "-hide_banner", "-loglevel", "error", "-y", "-f", "lavfi", "-i",
                "sine=frequency=440:duration=2", "-c:a", "pcm_s16le",
            ])
            .arg(&audio)
            .output()
            .expect("create sample WAV");
        assert!(tone.status.success());
        animate_whiteboard_scenes(&manifest, &narrated, Some(&audio))
            .expect("render narrated video");
        append_end_card(&narrated, &final_video).expect("append end card");
        assert!(probe_duration(&final_video).expect("final duration")
            >= probe_duration(&narrated).expect("source duration") + 4.5);
    }

    #[test]
    fn empty_script_is_rejected() {
        let dir = tempdir().expect("temporary directory");
        let script = dir.path().join("empty.txt");
        fs::write(&script, " \n\n").expect("write script");
        assert!(generate_whiteboard_assets(&script, &dir.path().join("out")).is_err());
    }
}
