#!/usr/bin/env python3
"""Offline Indian-English female neural TTS adapter for CTIA.

The Rust application owns orchestration and invokes this adapter. The model is
downloaded from Hugging Face on first use and cached locally; synthesis runs on
the local CPU using ONNX Runtime. No hosted inference API is called.
"""
from __future__ import annotations

import argparse
import sys
from pathlib import Path

import numpy as np
from huggingface_hub import snapshot_download


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--input", required=True, type=Path)
    parser.add_argument("--output", required=True, type=Path)
    parser.add_argument(
        "--model-id",
        default="sulabhkatiyar/indic-tiny-tts-english",
    )
    parser.add_argument("--voice", choices=("female", "male"), default="female")
    parser.add_argument("--speed", type=float, default=1.0)
    args = parser.parse_args()

    if not 0.5 <= args.speed <= 1.5:
        parser.error("--speed must be between 0.5 and 1.5")
    text = args.input.read_text(encoding="utf-8").strip()
    if not text:
        parser.error("narration input is empty")

    model_dir = snapshot_download(
        repo_id=args.model_id,
        ignore_patterns=["*.safetensors"],
    )
    sys.path.insert(0, model_dir)
    from indic_tiny_tts import TinyTTSOnnx

    tts = TinyTTSOnnx.from_pretrained(model_dir)
    chunks: list[np.ndarray] = []
    sample_rate = 24_000
    silence = np.zeros(int(sample_rate * 0.35), dtype=np.float32)
    paragraphs = [part.strip() for part in text.split("\n\n") if part.strip()]
    for index, paragraph in enumerate(paragraphs):
        audio = tts.synthesize(paragraph, voice=args.voice, speed=args.speed)
        if audio is None or len(audio) == 0:
            raise RuntimeError(f"TTS returned empty audio for paragraph {index + 1}")
        chunks.append(np.asarray(audio, dtype=np.float32))
        if index + 1 < len(paragraphs):
            chunks.append(silence)

    combined = np.concatenate(chunks)
    args.output.parent.mkdir(parents=True, exist_ok=True)
    tts.save_wav(combined, str(args.output))
    if not args.output.is_file() or args.output.stat().st_size <= 44:
        raise RuntimeError("TTS did not produce a valid WAV file")
    print(f"Generated {args.output} at {sample_rate} Hz")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
