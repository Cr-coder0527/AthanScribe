#!/usr/bin/env python3
"""Reference AthanScribe sidecar transcriber.

AthanScribe's core never links ML runtimes. When a local model is selected the
desktop app runs this script through `python3` for each 16 kHz mono WAV chunk:

    python3 athanscribe_sidecar.py \
        --backend seamless|onnx|gguf|custom_sidecar \
        --audio chunk.wav --start-ms 0 --end-ms 60000 --language my \
        --model /path/to/model [--vocab /path/to/vocab.json] [extra args...]

Protocol
--------
stdout: a single JSON object (UTF-8, canonical Myanmar Unicode):

    {"segments": [
        {"start_ms": 0, "end_ms": 4120, "text": "...", "speaker": null}
    ]}

Timestamps are absolute on the job timeline (the chunk's `--start-ms` offset
plus any offset reported by the model). stderr is free-form; a non-zero exit
code is surfaced to the UI as a transcription error, so error messages should
be short and actionable.

Backends (optional third-party packages; install what you use)
--------------------------------------------------------------
- `seamless` (SeamlessM4T v2): requires `transformers`, `torch`,
  `soundfile`; downloads/loads the Hugging Face model directory given by
  `--model` (e.g. a local clone of `facebook/seamless-m4t-v2-large`).
- `onnx` (Whisper fine-tune exported to ONNX): requires `optimum`,
  `onnxruntime`, `transformers`; loads the ONNX directory given by
  `--model`.
- `gguf` (whisper.cpp GGUF): requires a `whisper-cli` binary (override with
  `ATHANSCRIBE_WHISPER_CLI`); runs it with `-oj` and parses its JSON output.

If a backend's runtime is missing the script exits non-zero with a message
telling the user what to install; the desktop app shows that message.
"""

import argparse
import json
import os
import shutil
import subprocess
import sys
import tempfile


def emit(segments):
    json.dump({"segments": segments}, sys.stdout, ensure_ascii=False)
    sys.stdout.write("\n")


def fail(message, code=2):
    sys.stderr.write(message.strip() + "\n")
    sys.exit(code)


def parse_args():
    parser = argparse.ArgumentParser(description="AthanScribe reference sidecar")
    parser.add_argument(
        "--backend",
        default="seamless",
        choices=["seamless", "onnx", "gguf", "custom_sidecar"],
    )
    parser.add_argument("--audio", required=True)
    parser.add_argument("--model", required=True)
    parser.add_argument("--vocab", default=None)
    parser.add_argument("--start-ms", type=int, default=0)
    parser.add_argument("--end-ms", type=int, default=0)
    parser.add_argument("--language", default="my")
    args, extra = parser.parse_known_args()
    args.extra_args = extra
    return args


def transcribe_seamless(args):
    try:
        import torch
        import soundfile as sf
        from transformers import AutoModelForSpeechSeq2Seq, AutoProcessor
    except ImportError as exc:
        fail(
            "SeamlessM4T v2 backend needs the optional packages "
            "`transformers`, `torch` and `soundfile` "
            f"(pip install transformers torch soundfile): {exc}"
        )

    try:
        processor = AutoProcessor.from_pretrained(args.model)
        model = AutoModelForSpeechSeq2Seq.from_pretrained(args.model)
    except Exception as exc:  # noqa: BLE001 - surfaced to the UI
        fail(f"Could not load SeamlessM4T v2 model from `{args.model}`: {exc}")

    audio, sample_rate = sf.read(args.audio)
    if sample_rate != 16_000:
        fail(f"Expected 16 kHz mono audio, got {sample_rate} Hz")
    if getattr(audio, "ndim", 1) > 1:
        audio = audio.mean(axis=1)

    inputs = processor(audios=audio, sampling_rate=sample_rate, return_tensors="pt")
    with torch.no_grad():
        output = model.generate(**inputs, tgt_lang="mya", generate_speech=False)
    text = processor.decode(output[0].tolist()[0], skip_special_tokens=True)
    return [{"start_ms": args.start_ms, "end_ms": args.end_ms, "text": text.strip(), "speaker": None}]


def load_ctc_vocab(path):
    with open(path, encoding="utf-8") as handle:
        raw = json.load(handle)
    if isinstance(raw, dict):
        tokens = {int(value): key for key, value in raw.items()}
    elif isinstance(raw, list):
        tokens = {index: token for index, token in enumerate(raw)}
    else:
        fail(f"Unsupported vocab.json format in `{path}`; expected a mapping of token -> id")
    return tokens


def transcribe_onnx_ctc(args):
    """Greedy CTC decoding for ONNX exports with embedded log-mel features.

    Input: 16 kHz mono float32 samples in -1..1 with shape [1, samples].
    Output: per-frame syllable ids -> collapse repeats, drop blank 0, look up
    in vocab.json, join tokens with spaces.
    """
    try:
        import numpy as np
        import onnxruntime as ort
        import soundfile as sf
    except ImportError as exc:
        fail(
            "ONNX CTC backend needs the optional packages `onnxruntime`, `numpy` "
            f"and `soundfile` (pip install onnxruntime numpy soundfile): {exc}"
        )

    tokens = load_ctc_vocab(args.vocab)
    audio, sample_rate = sf.read(args.audio, dtype="float32")
    if sample_rate != 16_000:
        fail(f"Expected 16 kHz mono audio, got {sample_rate} Hz")
    if getattr(audio, "ndim", 1) > 1:
        audio = audio.mean(axis=1)
    if len(audio) < 8_000:  # upstream: clips under 0.5 s give an empty transcript
        return []

    try:
        session = ort.InferenceSession(args.model, providers=["CPUExecutionProvider"])
        input_name = session.get_inputs()[0].name
        logits = session.run(None, {input_name: audio.reshape(1, -1).astype(np.float32)})[0]
    except Exception as exc:  # noqa: BLE001 - surfaced to the UI
        fail(f"ONNX CTC inference failed with `{args.model}`: {exc}")

    if logits.ndim == 3:
        logits = logits[0]
    ids = logits.argmax(axis=-1)

    pieces = []
    previous = -1
    for idx in ids.tolist():
        idx = int(idx)
        if idx != previous:
            if idx != 0:
                token = str(tokens.get(idx, "")).strip()
                if token and token not in ("<blank>", "<pad>", "<s>", "</s>"):
                    pieces.append(token)
            previous = idx
    text = " ".join(pieces)
    return [{"start_ms": args.start_ms, "end_ms": args.end_ms, "text": text, "speaker": None}]


def transcribe_onnx(args):
    if args.vocab:
        return transcribe_onnx_ctc(args)
    try:
        from optimum.onnxruntime import ORTModelForSpeechSeq2Seq
        from transformers import AutoProcessor, pipeline
    except ImportError as exc:
        fail(
            "ONNX backend needs the optional packages `optimum`, `onnxruntime` "
            f"and `transformers` (pip install optimum[onnxruntime] transformers): {exc}"
        )

    try:
        processor = AutoProcessor.from_pretrained(args.model)
        model = ORTModelForSpeechSeq2Seq.from_pretrained(args.model)
    except Exception as exc:  # noqa: BLE001 - surfaced to the UI
        fail(f"Could not load ONNX Whisper model from `{args.model}`: {exc}")

    asr = pipeline(
        "automatic-speech-recognition",
        model=model,
        tokenizer=processor.tokenizer,
        feature_extractor=processor.feature_extractor,
    )
    result = asr(args.audio, return_timestamps=True)
    segments = []
    chunks = result.get("chunks") if isinstance(result, dict) else None
    if chunks:
        for chunk in chunks:
            start, end = chunk.get("timestamp") or (0, args.end_ms - args.start_ms)
            segments.append(
                {
                    "start_ms": args.start_ms + int((start or 0) * 1000),
                    "end_ms": args.start_ms + int((end or 0) * 1000) if end else args.end_ms,
                    "text": (chunk.get("text") or "").strip(),
                    "speaker": None,
                }
            )
    else:
        segments.append(
            {
                "start_ms": args.start_ms,
                "end_ms": args.end_ms,
                "text": (result.get("text") if isinstance(result, dict) else str(result)).strip(),
                "speaker": None,
            }
        )
    return segments


def transcribe_gguf(args):
    binary = os.environ.get("ATHANSCRIBE_WHISPER_CLI") or shutil.which("whisper-cli")
    if not binary:
        fail(
            "GGUF backend needs `whisper-cli` from whisper.cpp on PATH "
            "(or set ATHANSCRIBE_WHISPER_CLI to its full path)."
        )
    with tempfile.TemporaryDirectory(prefix="athanscribe-gguf-") as tmp:
        prefix = os.path.join(tmp, "out")
        command = [
            binary,
            "-m",
            args.model,
            "-f",
            args.audio,
            "-l",
            args.language,
            "-oj",
            "-of",
            prefix,
            "-nt",
        ]
        proc = subprocess.run(command, capture_output=True, text=True)  # noqa: S603
        if proc.returncode != 0:
            fail(f"whisper-cli failed ({proc.returncode}): {proc.stderr.strip()}")
        json_path = prefix + ".json"
        if not os.path.exists(json_path):
            fail("whisper-cli produced no JSON output; is `--output-json` supported?")
        with open(json_path, encoding="utf-8") as handle:
            payload = json.load(handle)
    segments = []
    for entry in payload.get("transcription", []):
        offsets = entry.get("offsets") or {}
        start = int(offsets.get("from", 0))
        end = int(offsets.get("to", 0))
        segments.append(
            {
                "start_ms": args.start_ms + start,
                "end_ms": args.start_ms + end if end else args.end_ms,
                "text": (entry.get("text") or "").strip(),
                "speaker": None,
            }
        )
    return segments


def main():
    # Always emit UTF-8 JSON regardless of the platform's default locale
    # (important on Windows consoles and minimal Linux runners).
    if hasattr(sys.stdout, "reconfigure"):
        sys.stdout.reconfigure(encoding="utf-8")
    args = parse_args()
    if not os.path.isfile(args.audio):
        fail(f"Audio chunk not found: {args.audio}")
    if not os.path.exists(args.model):
        fail(f"Model path not found: {args.model}")

    if args.backend == "seamless":
        segments = transcribe_seamless(args)
    elif args.backend == "onnx":
        segments = transcribe_onnx(args)
    elif args.backend == "gguf":
        segments = transcribe_gguf(args)
    else:
        fail(
            "The reference sidecar has no built-in implementation for `--backend "
            "custom_sidecar`. Point ATHANSCRIBE_SIDECAR_SCRIPT at your own script "
            "that implements the AthanScribe JSON protocol."
        )
    emit(segments)


if __name__ == "__main__":
    main()
