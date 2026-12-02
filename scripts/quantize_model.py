#!/usr/bin/env python3
"""Dev-only helper: locally quantize an FP32 ONNX embedding model to INT8.

This script is NOT shipped in the portable bundle. It is a development fallback
used only when an official INT8 ONNX model is unavailable for a Standard model.

Usage:
    python scripts/quantize_model.py \
        --model model.onnx \
        --output model_int8.onnx \
        --tokenizer tokenizer.json \
        [--sentences sentences.txt] [--threshold 0.985]

Quantizes weights with onnxruntime.quantization.quantize_dynamic(
    ..., weight_type=QuantType.QInt8) and asserts FP32-vs-INT8 cosine
    similarity >= threshold across 20 test sentences.
"""

import argparse
import json
import sys
from pathlib import Path

import numpy as np

try:
    from tokenizers import Tokenizer
except Exception:  # pragma: no cover - dev helper, fallback tokenizer
    Tokenizer = None

try:
    import onnxruntime as ort
    from onnxruntime.quantization import quantize_dynamic, QuantType
except Exception as exc:  # pragma: no cover - dev helper
    sys.exit(f"[ERROR] onnxruntime is required for quantize_model.py: {exc}")

DEFAULT_SENTENCES = [
    "The quick brown fox jumps over the lazy dog.",
    "FileMind indexes your local documents for semantic search.",
    "Machine learning models run entirely on-device in FileMind.",
    "Embedding similarity compares the meaning of two sentences.",
    "A portable USB build keeps all data on the drive.",
    "The weather today is surprisingly pleasant for November.",
    "I enjoy reading science fiction novels on rainy weekends.",
    "Quantization reduces model size with minimal accuracy loss.",
    "ONNX Runtime accelerates inference on CPU and GPU.",
    "Local-first software respects user privacy and offline use.",
    "The capital of France is Paris, a city known for art.",
    "Coffee helps me focus during early morning work sessions.",
    "Semantic search finds results by meaning, not keywords.",
    "Rust provides memory safety without a garbage collector.",
    "Hugging Face Hub hosts thousands of open models.",
    "The library was quiet except for turning pages.",
    "Embeddings are vectors that represent text meaning.",
    "Backups protect important files from accidental loss.",
    "Walking in the park clears my mind after work.",
    "Artificial intelligence assists with daily tasks.",
]

SENTENCE_SEP = "\n"


def load_sentences(path, count=20):
    if path:
        lines = [l.strip() for l in Path(path).read_text(encoding="utf-8").splitlines()
                 if l.strip()]
        if len(lines) < count:
            sys.exit(f"[ERROR] sentences file has {len(lines)} lines, need {count}")
        return lines[:count]
    return list(DEFAULT_SENTENCES[:count])


def load_tokenizer(tokenizer_path):
    p = Path(tokenizer_path)
    if Tokenizer is not None and p.is_file() and p.suffix == ".json":
        try:
            return Tokenizer.from_file(str(p))
        except Exception:
            pass
    if Tokenizer is not None and p.is_dir():
        try:
            return Tokenizer.from_file(str(p / "tokenizer.json"))
        except Exception:
            pass

    class SimpleTokenizer:
        def __init__(self, vocab_path):
            self.vocab = {"[PAD]": 0, "[UNK]": 1, "[CLS]": 2, "[SEP]": 3}
            if vocab_path.is_file():
                for i, line in enumerate(vocab_path.read_text(encoding="utf-8").splitlines()):
                    token = line.strip().split()[0] if line.strip() else ""
                    if token and token not in self.vocab:
                        self.vocab[token] = len(self.vocab)
        def encode(self, text):
            ids = [self.vocab.get("[CLS]", 2)]
            for tok in str(text).lower().split():
                ids.append(self.vocab.get(tok, self.vocab["[UNK]"]))
            ids.append(self.vocab.get("[SEP]", 3))
            return ids

    return SimpleTokenizer(p if p.is_file() else (p / "vocab.txt"))


def encode_batch(tokenizer, texts, max_length=256):
    all_ids = []
    all_mask = []
    for text in texts:
        ids = tokenizer.encode(text) if hasattr(tokenizer, "encode") else tokenizer.encode(text)
        if hasattr(tokenizer, "encode") and not isinstance(ids, list):
            ids = ids.ids
        ids = ids[: max_length - 2]
        ids = [2] + ids + [3] if ids[0] != 2 else ids
        if ids[-1] != 3:
            ids = ids[:-1] + [3]
        mask = [1] * len(ids)
        pad = max_length - len(ids)
        ids += [0] * pad
        mask += [0] * pad
        all_ids.append(ids)
        all_mask.append(mask)
    return np.array(all_ids, dtype=np.int64), np.array(all_mask, dtype=np.int64)


def mean_pool(last_hidden, attention_mask):
    mask = attention_mask[..., None].astype(np.float32)
    summed = (last_hidden * mask).sum(axis=1)
    count = mask.sum(axis=1)
    return summed / np.maximum(count, 1e-12)


def run_embeddings(session, input_ids, attention_mask):
    input_names = {i.name for i in session.get_inputs()}
    feeds = {}
    if "input_ids" in input_names:
        feeds["input_ids"] = input_ids
    if "attention_mask" in input_names:
        feeds["attention_mask"] = attention_mask
    if "token_type_ids" in input_names:
        feeds["token_type_ids"] = np.zeros_like(input_ids)
    outputs = session.run(None, feeds)
    hidden = outputs[0]
    if hidden.ndim == 3:
        return mean_pool(hidden, attention_mask)
    return hidden


def cosine_similarity(a, b):
    a = a.astype(np.float64)
    b = b.astype(np.float64)
    denom = np.linalg.norm(a, axis=1) * np.linalg.norm(b, axis=1)
    denom = np.maximum(denom, 1e-12)
    return (a * b).sum(axis=1) / denom


def main() -> int:
    parser = argparse.ArgumentParser(description="Dev-only FP32 -> INT8 ONNX quantization check")
    parser.add_argument("--model", required=True, help="FP32 ONNX model path")
    parser.add_argument("--output", required=True, help="INT8 ONNX output path")
    parser.add_argument("--tokenizer", required=True, help="tokenizer.json or vocab.txt path/dir")
    parser.add_argument("--sentences", help="file with test sentences (one per line)")
    parser.add_argument("--count", type=int, default=20, help="number of sentences (default: 20)")
    parser.add_argument("--threshold", type=float, default=0.985,
                        help="minimum FP32-vs-INT8 cosine similarity (default: 0.985)")
    args = parser.parse_args()

    model_path = Path(args.model)
    if not model_path.is_file():
        sys.exit(f"[ERROR] model not found: {model_path}")

    tokenizer_path = Path(args.tokenizer)
    if not tokenizer_path.exists():
        sys.exit(f"[ERROR] tokenizer not found: {tokenizer_path}")

    sentences = load_sentences(args.sentences, args.count)
    tokenizer = load_tokenizer(tokenizer_path)
    input_ids, attention_mask = encode_batch(tokenizer, sentences)

    so = ort.SessionOptions()
    so.log_severity_level = 3
    fp32_session = ort.InferenceSession(str(model_path), sess_options=so, providers=["CPUExecutionProvider"])

    print(f"[INFO] Running FP32 inference on {len(sentences)} sentences ...")
    fp32_emb = run_embeddings(fp32_session, input_ids, attention_mask)

    print(f"[INFO] Quantizing {model_path} -> {args.output} (weight_type=QInt8) ...")
    quantize_dynamic(
        model_input=str(model_path),
        model_output=args.output,
        weight_type=QuantType.QInt8,
        per_channel=True,
    )

    int8_session = ort.InferenceSession(args.output, sess_options=so, providers=["CPUExecutionProvider"])
    print(f"[INFO] Running INT8 inference on {len(sentences)} sentences ...")
    int8_emb = run_embeddings(int8_session, input_ids, attention_mask)

    sims = cosine_similarity(fp32_emb, int8_emb)
    min_sim = float(sims.min())
    mean_sim = float(sims.mean())

    print(f"[INFO] Cosine similarities (FP32 vs INT8): min={min_sim:.6f} mean={mean_sim:.6f}")
    for i, (s, sim) in enumerate(zip(sentences, sims)):
        print(f"  [{i:02d}] {sim:.6f}  {s[:80]}")

    if min_sim < args.threshold:
        print(f"[FAIL] Minimum cosine similarity {min_sim:.6f} < threshold {args.threshold}")
        return 1

    print(f"[PASS] Quantization verified: min cosine similarity {min_sim:.6f} >= {args.threshold}")
    print(f"[INFO] INT8 model written to {args.output}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
