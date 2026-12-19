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
