# Cyber Threat Intelligence Automation

A Rust-based foundation for a cybersecurity intelligence research and YouTube production pipeline.

**Repository:** [sreepedia7733-del/Cyber-Threat-Intelligence-Automation](https://github.com/sreepedia7733-del/Cyber-Threat-Intelligence-Automation)

## Pipeline

Research → Verification → Persistent story records → Narration → Audio → Whiteboard video → End card → Thumbnail → SEO metadata → YouTube scheduling.

The workflow is designed to persist each stage and resume from the last successful stage. Publishing must be gated by verification and a minimum of five verified stories.

## Phase plan

1. **Foundation (current):** Rust application, configuration, tests and CI.
2. Research and verification engine.
3. Google Sheets integration and durable workflow state.
4. Narration and audio generation.
5. Whiteboard video production and end card.
6. Thumbnail and SEO metadata.
7. YouTube upload and scheduling.
8. End-to-end testing, recovery and daily automation.

## Requirements

- Rust stable toolchain
- Cargo

## Run locally

```bash
cargo run -- status
cargo run -- validate-config
cargo fmt --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test
```

## Schedule and safety

The target publication time is **06:00 Asia/Kolkata (IST)**, equivalent to **00:30 UTC**. The production workflow is intentionally manual-only in Phase 1. No live research, paid API, or YouTube publishing integration is activated.

## Configuration and secrets

Non-secret settings live in `config/`. Never commit API keys, OAuth tokens, passwords or `.env` files. Future integrations should use GitHub Actions secrets or an explicitly approved secret store.

## Design principles

- Rust for core application logic and orchestration.
- Prefer free/open-source components unless a paid service is explicitly approved.
- Verify claims against primary sources and preserve source URLs and timestamps.
- Do not publish unverified stories.
- Make each pipeline stage idempotent and recoverable.
