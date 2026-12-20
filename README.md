# Cyber Threat Intelligence Automation

A Rust-based cybersecurity intelligence research and YouTube production pipeline.

**Repository:** [sreepedia7733-del/Cyber-Threat-Intelligence-Automation](https://github.com/sreepedia7733-del/Cyber-Threat-Intelligence-Automation)

## Pipeline

Research → Verification → Persistent story records → Narration → Audio → Whiteboard video → End card → Thumbnail → SEO metadata → YouTube scheduling.

The workflow is designed to persist each stage and resume from the last successful stage. Publishing must be gated by verification and at least one verified story, with no more than 10 stories included in a research report.

## Phase plan

1. **Foundation:** Rust application, configuration, tests and CI.
2. **Research and verification engine (current):** RSS candidate discovery, IST reporting window, evidence metadata, deterministic story IDs and a strict non-automatic verification state.
3. Google Sheets integration and durable workflow state.
4. Narration and audio generation.
5. Whiteboard video production and end card.
6. Thumbnail and SEO metadata.
7. YouTube upload and scheduling.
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

Never commit API keys, OAuth tokens, passwords or `.env` files. Prefer free/open-source components unless a paid service is explicitly approved.

## Resumable video production stages

The Rust CLI exposes one stage at a time. Every stage writes a JSON artifact and updates `output/production/YYYY-MM-DD/pipeline-state.json`. A stage can run only after its immediate prerequisite is marked completed. If a stage fails, its failure is persisted; completed stages are not automatically repeated.

```bash
cargo run -- pipeline-status --date 2026-12-19
cargo run -- run-stage --date 2026-12-19 --stage structure --input approved-script.txt
cargo run -- run-stage --date 2026-12-19 --stage storyboard
cargo run -- run-stage --date 2026-12-19 --stage visual-assets
cargo run -- run-stage --date 2026-12-19 --stage validate-visuals
cargo run -- run-stage --date 2026-12-19 --stage animate-scenes
cargo run -- run-stage --date 2026-12-19 --stage sync-narration --input narration.mp3
cargo run -- run-stage --date 2026-12-19 --stage subtitles
cargo run -- run-stage --date 2026-12-19 --stage transitions
cargo run -- run-stage --date 2026-12-19 --stage assemble
cargo run -- run-stage --date 2026-12-19 --stage end-card
cargo run -- run-stage --date 2026-12-19 --stage quality-check
cargo run -- run-stage --date 2026-12-19 --stage export
```

**Implementation boundary:** this first staged engine establishes persistent stage status, prerequisite enforcement, artifact checkpoints and restart visibility. It does not yet generate illustrations, animate scenes, mix audio or render an MP4. Those media operations must be implemented and validated as actual FFmpeg/asset-generation adapters before production can be called complete. The stage artifacts are orchestration records, not finished media.

## Narration reference audio

The user supplied an energetic Indian English female voice reference. It is intended as a style reference for future narration (clear diction, confident energy and natural emphasis), not as the narration track for every episode. The uploaded MP3 must be placed in the repository's local `assets/voice-reference/` folder by the project owner before a GitHub-hosted workflow can access it. Do not commit it until its redistribution rights are confirmed. The current source-only GitHub file editor cannot upload binary audio.


## Real whiteboard assets and FFmpeg scene animation

Install FFmpeg locally (Ubuntu: `sudo apt-get install ffmpeg`; macOS: `brew install ffmpeg`; Windows: install an FFmpeg build and add its `bin` directory to PATH).

Generate original whiteboard assets from an approved script. Each non-empty line becomes a scene (up to 10 scenes); each scene produces an editable SVG and a PPM raster frame on a light grid-paper background with black/grey line art and blue accents:

```bash
cargo run -- whiteboard-assets --input approved-script.txt --output output/production/assets
```

Animate the generated frames into an H.264 MP4:

```bash
cargo run -- animate-scenes --manifest output/production/assets/scene-manifest.json --output output/production/scenes.mp4
```

The animation command checks that FFmpeg is available, validates the manifest and all frame files, and fails rather than marking success if FFmpeg fails or no MP4 is produced. These commands are real media operations, separate from the still-placeholder generic stage records; integration into the resumable 12-stage state machine and richer per-story illustrations remain in progress.

### CTIA narration voice reference

The supplied ~42-second recording is the style reference for future English narration: energetic and confident Indian English delivery, clear diction, natural pacing, and emphasis on cybersecurity terminology. It is not used as the episode's audio track. The reference file is not stored in GitHub; keep it locally under `assets/voice-reference/` and do not commit it without confirming redistribution rights. A TTS voice that reproduces the reference requires a compatible provider/model and explicit local configuration; the current free, offline renderer does not clone voices.
