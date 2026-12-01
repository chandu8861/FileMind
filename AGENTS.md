# FileMind — Global Kilo Code Agent Guardrails

All agents working in this repository MUST obey these rules without exception:

1. **Zero Mocked ML in Production or Benchmarks:** Never run deterministic hash/PRNG embeddings outside `#[cfg(test)]`. Benchmarks and runtime code MUST execute real `model2vec-rs` (Lite) or real `ort` ONNX (Standard) inference.
2. **Zero Silent Downgrades:** Never swap HDBSCAN for k-means, never replace 3-layer classification with extension-only rules, never call `sqlite-vec` "HNSW", and never add `#[allow(dead_code)]` to silence Clippy warnings.
3. **Offline Privacy & Safety:**
   - Always enforce `ORT_DISABLE_TELEMETRY=1` and `with_telemetry(false)`.
   - Never use `cmd /c`, `sh -c`, or shell interpolation for OS actions; use shell-free APIs (`opener`).
   - Portable mode activates ONLY when `portable.flag` already exists (`is_file()`) OR `--portable` is passed—NEVER auto-create `portable.flag` at runtime.
4. **Budget:** Final portable bundle (binary + `onnxruntime.dll` + Lite model + ONE Standard INT8 model) MUST be **<= 200 MB** (target ~85–115 MB). Zero Python runtime in the shipped portable package.
5. **Respect File Ownership:** Only edit files inside the explicit scope assigned to your worktree task. Do not modify files owned by other parallel worktrees.
6. **Evidence-Only Completion:** Before finishing your task, run every verification command in your prompt and include raw terminal output (zero hand-waving, zero assumed passes).