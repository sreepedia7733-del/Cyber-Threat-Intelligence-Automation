# Cyber Threat Intelligence Automation

A Rust-based cybersecurity intelligence research and YouTube production pipeline.

**Repository:** [sreepedia7733-del/Cyber-Threat-Intelligence-Automation](https://github.com/sreepedia7733-del/Cyber-Threat-Intelligence-Automation)

## Pipeline

Research → Analyst verification → Narration → Whiteboard video → Subtitles → End card → Quality check → Thumbnail + SEO package → Manual review → YouTube scheduling.

The workflow is designed to persist each stage and resume from the last successful stage. Publishing must be gated by verification and at least one verified story, with no more than 10 stories included in a research report.

## Phase plan

1. **Foundation:** Rust application, configuration, tests and CI.
2. **Research and verification engine (current):** RSS candidate discovery, IST reporting window, evidence metadata, deterministic story IDs and a strict non-automatic verification state.
3. Google Sheets integration and durable workflow state.
4. Narration and audio generation.
5. Whiteboard video production and end card.
6. **Thumbnail and SEO metadata:** local thumbnail PNG, verified-story title/description, tags, hashtags, evidence links and draft chapters. Manual review required.
7. YouTube upload and scheduling (not implemented; no automatic publishing).
8. End-to-end testing, recovery and daily automation.

## Phase 2: research

Run the collector:

```bash
cargo run -- research --date 2026-12-19
```

Omit `--date` to automatically use the previous Asia/Kolkata calendar date. The source registry is `config/sources.toml`; application settings are in `config/default.toml`. Each report is capped at 10 stories (the most recently published candidates within the reporting window). Output is written to `output/research/research-YYYY-MM-DD.json`.

The collection window is the complete reporting date from 00:00:00 IST inclusive to the following midnight exclusive. Each record keeps publication and feed-update timestamps separately. The actual incident date is left unset unless later established by research; it must not be inferred from the article date.

### Verification and publishing safeguards

- RSS is a discovery mechanism, not proof that a claim is true.
- Every collected story starts as `pending_review`; the collector never auto-verifies stories.
- Analysts must validate claims against primary evidence and independent corroboration, record evidence URLs, and document unresolved contradictions.
- Preserve original publication date, latest update date, and actual incident date as distinct fields.
- SOC analysis and MITRE ATT&CK technique IDs are deliberately left empty until supported by evidence. Do not guess mappings.
- The publication gate counts only records whose verification status is explicitly `verified`. The research-only collector cannot pass that gate by itself.
- Feed failures are logged and do not discard results from successful sources.

To verify a candidate after human review, run:

```bash
cargo run -- verify-story \
  --report output/research/research-2026-12-19.json \
  --story-id YOUR_STORY_ID \
  --primary-evidence-url https://vendor.example/advisory \
  --corroborating-evidence-url https://independent.example/report \
  --analyst-notes "Claims checked against primary and independent evidence." \
  --soc-analysis "Describe affected assets, attack path, impact, detections and response." \
  --mitre-attack T1190,T1059.001 \
  --analyst-confirmed
```

Verification requires two HTTPS evidence URLs on different hosts, analyst notes, SOC analysis and explicit analyst confirmation. ATT&CK IDs are optional; include only techniques supported by evidence. This is analyst-attested verification, not automated fact-checking: the analyst must confirm that evidence actually substantiates the claims. The command records evidence, SOC analysis and technique IDs, then recalculates the configured one-story gate.

**Current limitation:** RSS collection and human-led verification are implemented. Automated claim validation, automated SOC enrichment, persistent multi-stage workflow state, and publishing are not yet implemented. These belong to later phases.

## Requirements

- Rust stable toolchain
- Cargo
- Network access to configured RSS feeds

## Local checks

```bash
cargo fmt --all -- --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test --all-targets
cargo build --release
cargo run -- status
cargo run -- validate-config
```

## Schedule and security

Target publication time: **06:00 Asia/Kolkata (IST)**, equivalent to **00:30 UTC**. Production scheduling remains disabled until later phases are implemented and tested.

Never commit API keys, OAuth tokens, passwords or `.env` files. Prefer free/open-source components unless a paid service is explicitly approved; the Google Gemini TTS narration backend is one such explicitly approved paid, hosted service, configured solely via the `GEMINI_API_KEY` environment variable.

## Resumable video production stages

The Rust CLI exposes one stage at a time. Every stage writes a JSON artifact and updates `output/production/YYYY-MM-DD/pipeline-state.json`. A stage can run only after its immediate prerequisite is marked completed. If a stage fails, its failure is persisted; completed stages are not automatically repeated.

```bash
cargo run -- pipeline-status --date 2026-12-19
cargo run -- run-stage --date 2026-12-19 --stage structure --input approved-script.txt
cargo run -- run-stage --date 2026-12-19 --stage storyboard
cargo run -- run-stage --date 2026-12-19 --stage visual-assets --input approved-script.txt
cargo run -- run-stage --date 2026-12-19 --stage validate-visuals --input output/production/2026-12-19/visual-assets/assets/scene-manifest.json
cargo run -- run-stage --date 2026-12-19 --stage animate-scenes --input output/production/2026-12-19/visual-assets/assets/scene-manifest.json
cargo run -- narrate --input approved-narration.txt --output output/audio/narration.wav --engine gemini --voice Kore
cargo run -- run-stage --date 2026-12-19 --stage sync-narration --input output/audio/narration.wav
cargo run -- run-stage --date 2026-12-19 --stage subtitles
cargo run -- run-stage --date 2026-12-19 --stage transitions
cargo run -- run-stage --date 2026-12-19 --stage assemble
cargo run -- run-stage --date 2026-12-19 --stage end-card
cargo run -- run-stage --date 2026-12-19 --stage quality-check
cargo run -- run-stage --date 2026-12-19 --stage export
```

**Implementation boundary:** the `visual-assets` stage now calls the real whiteboard SVG/PPM generator and requires the approved script as its input. The `validate-visuals` stage checks each SVG title and every PPM header, dimensions and pixel payload. The `animate-scenes` stage calls FFmpeg with a slow Ken Burns-style camera move and requires the generated `scene-manifest.json` as its input; the resulting MP4 is inspected with `ffprobe`. The `sync-narration` stage muxes the WAV narration to the rendered MP4 and verifies H.264 video plus AAC audio. Earlier orchestration stages and later narration, subtitle, transition, assembly, end-card and export stages still need production-grade implementations. A successful scene-only MP4 is not yet the complete narrated episode.

## Narration reference audio

The user supplied an energetic Indian English female voice reference. It is intended as a style reference for future narration (clear diction, confident energy and natural emphasis), not as the narration track for every episode. The uploaded MP3 must be placed in the repository's local `assets/voice-reference/` folder by the project owner before a GitHub-hosted workflow can access it. Do not commit it until its redistribution rights are confirmed. The current source-only GitHub file editor cannot upload binary audio.


## Real whiteboard assets and FFmpeg scene animation

Install FFmpeg locally (Ubuntu: `sudo apt-get install ffmpeg`; macOS: `brew install ffmpeg`; Windows: install an FFmpeg build and add its `bin` directory to PATH).

Generate original whiteboard assets from an approved script. Each non-empty line becomes a scene (up to 10 scenes); each scene produces an editable SVG and a PPM raster frame on a light grid-paper background with black/grey line art and blue accents:

```bash
cargo run -- whiteboard-assets --input approved-script.txt --output output/production/assets
```

Generate narration from an approved English script using the hosted Google Gemini TTS API. Export an API key first:

```bash
export GEMINI_API_KEY="your-key-here"   # never commit this; keep it out of source control
cargo run -- narrate --input approved-narration.txt --output output/audio/narration.wav --engine gemini --voice Kore
cargo run -- generate-subtitles --input approved-narration.txt --audio output/audio/narration.wav --output output/audio/subtitles.srt
```

The default `gemini` engine calls the Gemini TTS API (`gemini-2.5-flash-preview-tts` by default, configurable with `--model-id`) directly over HTTPS from the Rust CLI and requires network access and a billed `GEMINI_API_KEY`. The API returns raw PCM audio, which the CLI wraps into a standard WAV file. Choose any Gemini prebuilt voice name with `--voice` (for example `Kore` or `Puck`); see Google's Gemini API documentation for the full voice list. Use `--engine espeak-ng --voice en-in+f3 --speed 155 --pitch 55` for a fully offline, no-API-key fallback.

Subtitle cues are wrapped for readability and timed proportionally to the measured WAV duration using each cue's word count. This is deterministic and keeps the final cue inside the audio, but it is not forced alignment; exact word-level timing still needs a dedicated offline aligner.

Animate the generated frames into an H.264 MP4 and add the WAV narration. Scene durations are distributed across the narration duration:

```bash
cargo run -- animate-scenes --manifest output/production/assets/scene-manifest.json --output output/production/scenes.mp4 --audio output/audio/narration.wav
```

The animation command checks that FFmpeg is available, validates the manifest and all frame files, and fails rather than marking success if FFmpeg fails or no MP4 is produced. These commands are also wired into the resumable stage engine. To run them through that engine, first complete the preceding `structure` and `storyboard` stages, then run `visual-assets --input approved-script.txt`. After `validate-visuals` is completed, run `animate-scenes --input output/production/YYYY-MM-DD/visual-assets/assets/scene-manifest.json`. The engine records the generated manifest and MP4 paths in stage artifacts. The current renderer draws scene headlines into video frames and checks the H.264 stream with `ffprobe`. The `subtitles` stage generates a validated English SRT from the approved narration script and the WAV recorded by `sync-narration`; the `assemble` stage burns those captions into the narrated MP4 and validates the resulting H.264/AAC streams. Subtitle timing is proportional rather than forced alignment. End-card production, final visual polish and full quality review remain separate work.

### CTIA narration voice reference

The supplied ~42-second recording is the style reference for future English narration: energetic and confident Indian English delivery, clear diction, natural pacing, and emphasis on cybersecurity terminology. It is not used as the episode's audio track. The reference file is not stored in GitHub; keep it locally under `assets/voice-reference/` and do not commit it without confirming redistribution rights. A TTS voice that reproduces the reference requires a compatible provider/model and explicit local configuration; the current free, offline renderer does not clone voices.


## Phase 5: thumbnail and YouTube SEO package

After the final video passes the quality-check stage, generate the local publication package from the analyst-reviewed research JSON:

```bash
cargo run -- run-stage --date 2026-12-19 --stage publication-package --input output/research/research-2026-12-19.json
```

The stage refuses to run unless the research report's publication gate is passed, the required number of stories are explicitly marked `verified`, and the final video quality report is passed. It creates these files under `output/production/YYYY-MM-DD/publication-package/`:

- `thumbnail.png`: locally rendered 1280×720 whiteboard-style thumbnail. It uses original CTIA artwork and FFmpeg; no image-generation API is called.
- `youtube-metadata.json`: draft title, description, tags, hashtags, chapters, source references, duration and verification disclaimer.
- `youtube-description.txt`: copy-ready description with story/source links and SOC analysis.

Chapter positions are evenly distributed estimates until scene-level narration markers are available. Review chapter positions and all generated metadata before upload. The title is capped at 100 characters and tags are capped below YouTube's 500-character combined tag limit. Metadata is marked `draft_review_required`. This stage does not upload, schedule or publish a video.
