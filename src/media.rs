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
        write_ppm_frame(&frame_path, index)?;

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

/// Animate generated whiteboard frames into an H.264 MP4 using local FFmpeg.
pub fn animate_whiteboard_scenes(manifest_path: &Path, output: &Path) -> Result<PathBuf> {
    let raw = fs::read_to_string(manifest_path)
        .with_context(|| format!("read scene manifest {}", manifest_path.display()))?;
    let manifest: SceneManifest = serde_json::from_str(&raw).context("parse scene manifest")?;
    validate_manifest(&manifest)?;
    ensure_ffmpeg()?;

    if let Some(parent) = output.parent() {
        fs::create_dir_all(parent)?;
    }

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
            manifest.frames_per_scene_seconds
        ));
    }

    let last = manifest.scenes.last().context("manifest has no scenes")?;
    concat.push_str(&format!(
        "file '{}'
",
        last.frame.replace('\\', "/").replace('\'', "'\\''")
    ));
    fs::write(&concat_path, concat)?;

    let result = Command::new("ffmpeg")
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
            "fps=30,format=yuv420p",
            "-c:v",
            "libx264",
            "-preset",
            "medium",
            "-movflags",
            "+faststart",
        ])
        .arg(output)
        .output()
        .context("execute FFmpeg; install FFmpeg and ensure it is on PATH")?;

    if !result.status.success() {
        bail!("FFmpeg failed: {}", String::from_utf8_lossy(&result.stderr));
    }

    anyhow::ensure!(
        output.is_file() && fs::metadata(output)?.len() > 1024,
        "FFmpeg did not create a valid non-empty MP4"
    );

    Ok(output.to_path_buf())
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

fn xml_escape(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

fn write_ppm_frame(path: &Path, scene: usize) -> Result<()> {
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

    // Connected-node diagram in charcoal and blue.
    line(&mut pixels, 420, 420, 640, 320, [55, 63, 72], 7);
    line(&mut pixels, 640, 320, 860, 420, [55, 63, 72], 7);
    line(&mut pixels, 420, 420, 640, 530, [55, 63, 72], 7);
    line(&mut pixels, 640, 530, 860, 420, [55, 63, 72], 7);
    circle(&mut pixels, 420, 420, 46, [40, 120, 200]);
    circle(&mut pixels, 640, 320, 46, [55, 63, 72]);
    circle(&mut pixels, 860, 420, 46, [55, 63, 72]);
    circle(&mut pixels, 640, 530, 46, [55, 63, 72]);
    circle(&mut pixels, 640, 320, 15, [40, 120, 200]);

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
