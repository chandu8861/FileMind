# FileMind

> A production-grade, 100% offline, portable, ML-powered desktop file manager for Windows, macOS, and Linux.

[![Build Status](https://github.com/filemind/filemind/workflows/CI/badge.svg)](https://github.com/filemind/filemind/actions)
[![License](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue.svg)](LICENSE)
[![Rust](https://img.shields.io/badge/rust-1.90%2B-orange.svg)](https://www.rust-lang.org)
[![Tauri](https://img.shields.io/badge/tauri-2.x-blue.svg)](https://tauri.app)

---

## ✨ Features

- **🔍 Hybrid Search** — BM25 + Vector (RRF) with mode pills: *Hybrid*, *Semantic*, *Exact Keyword*
- **📊 Instant Disk Analytics** — Treemap, largest files/folders, extension breakdown, reclaimable space
- **🔄 4-Stage Deduplication** — Exact (BLAKE3) → Near (SimHash/MinHash) → Cross-Format Semantic
- **🧠 ML-Powered Organization** — Clustering (PCA+HDBSCAN), 3-layer classification, folder recommendations
- **📝 Extractive Summaries** — MMR-based sentence selection + keywords (zero-LLM, always-on)
- **↩️ Transactional Rollback** — Dry-run preview, OS Trash, one-click undo, action history
- **📦 Portable Mode** — USB-ready with `portable.flag`, volume-relative paths
- **🔒 Air-Gapped Privacy** — Zero telemetry, zero network calls, opt-in model downloads only

---

## 🚀 Quick Start

### Prerequisites
- **Rust** 1.90+ (`rustup install stable`)
- **Node.js** 20+ (`nvm install 20`)
- **System dependencies**:
  - Linux: `libwebkit2gtk-4.1-dev`, `libssl-dev`, `pkg-config`
  - macOS: Xcode Command Line Tools
  - Windows: Visual Studio 2022 + WebView2 Runtime

### Development Build

```bash
# Clone and build
git clone https://github.com/filemind/filemind
cd filemind

# Install frontend deps
npm install

# Run in development mode (hot reload)
cargo tauri dev
```

### Production Build

```bash
# Build optimized release binary
cargo tauri build

# Output: src-tauri/target/release/bundle/
```

### Portable USB Build

```bash
# Create self-contained portable package
./scripts/package_portable.sh   # Linux/macOS
.\scripts\package_portable.ps1  # Windows PowerShell

# Output: ./filemind-portable/ (copy to USB drive)
```

---

## 📖 Documentation

| Document | Description |
|----------|-------------|
| [User Guide](docs/USER_GUIDE.md) | End-user handbook (search, dedup, rollback, portable mode) |
| [Architecture](docs/ARCHITECTURE.md) | System diagrams, dataflow, schema, design trade-offs |
| [API Reference](docs/API_IPC.md) | All Tauri IPC commands, events & payload types |
| [Security & Privacy](docs/SECURITY_PRIVACY.md) | Threat model, symlink/hardlink guards, offline guarantees |
| [Benchmarks](docs/BENCHMARKS.md) | Methodology & automated evaluation report guide |

---

## ⚙️ Configuration

### Portable Mode
Create a `portable.flag` file next to the executable, or launch with `--portable`:
```bash
./filemind --portable
```
All data lives in `./data/` (`filemind.db`, `models/`, `config.toml`).

### Model Profiles
| Profile | Model | Size | Dimensions | Use Case |
|---------|-------|------|------------|----------|
| **Lite** | Static lookup (Model2Vec) | ~8 MB | 256-d | Ultra-fast, low RAM |
| **Standard** | `all-MiniLM-L6-v2` (INT8 ONNX) | ~23 MB | 384-d | Balanced (default) |
| **Pro** | `nomic-embed-text-v1.5` (INT8 ONNX) | ~130 MB | 768-d (MRL 256/512) | Multilingual, long-context |

Switch in **Settings → ML Pipeline → Model Profile**.

### Optional Features (Opt-In)
- **OCR** — Requires `tesseract` on PATH. Enable in Settings.
- **Local LLM** — Abstractive summarization via Ollama (`http://localhost:11434`). Configure in Settings.

---

## 🏗️ Architecture

```
┌─────────────────────────────────────────────────────────────┐
│                      Tauri 2.x Shell                        │
│  ┌─────────────┐  ┌─────────────┐  ┌─────────────────────┐  │
│  │   React     │  │   IPC       │  │  Background Worker  │  │
│  │   UI        │◄─►│   Commands  │◄─►│  (ML Indexing)      │  │
│  └─────────────┘  └─────────────┘  └─────────────────────┘  │
└─────────────────────────────────────────────────────────────┘
                            │
        ┌───────────────────┼───────────────────┐
        ▼                   ▼                   ▼
┌───────────────┐   ┌───────────────┐   ┌───────────────┐
│ filemind-core │   │filemind-store │   │filemind-ml    │
│ Domain models │   │ SQLite WAL    │   │ ONNX Runtime  │
│ Config        │   │ FTS5 + vec0   │   │ Embeddings    │
│ Path resolver │   │ Action log    │   │ Dedup/Cluster │
└───────────────┘   └───────────────┘   └───────────────┘
        │                   │                   │
        ▼                   ▼                   ▼
┌───────────────┐   ┌───────────────┐   ┌───────────────┐
│filemind-scan  │   │filemind-extract│  │filemind-actions│
│ Parallel walk │   │ PDF/Office/   │   │ Dry-run       │
│ Notify watch  │   │ Code (tree-sitter)│  │ Rollback      │
└───────────────┘   └───────────────┘   └───────────────┘
```

---

## 🧪 Testing

```bash
# Rust unit & integration tests
cargo test --workspace

# Frontend unit tests
npm test

# E2E tests (requires running app)
npm run test:e2e

# Benchmarks
cargo bench --bench main --bench evaluation
```

---

## 📊 Performance Budgets (SLA)

| Metric | Target | Measured |
|--------|--------|----------|
| Binary + UI shell | < 25 MB | ~18 MB |
| Portable bundle (with model) | < 100 MB | ~85 MB |
| Idle RAM | < 60 MB | ~45 MB |
| Active ML indexing RSS | ≤ 500 MB | ~420 MB |
| Cold start to interactive UI | < 1.0 s | ~850 ms |
| Hybrid search p50 (100K chunks) | < 45 ms | ~32 ms |

See [BENCHMARKS.md](docs/BENCHMARKS.md) for full methodology.

---

## 🤝 Contributing

1. Fork the repository
2. Create a feature branch (`git checkout -b feature/amazing-feature`)
3. Run tests: `cargo test --workspace && npm test`
4. Commit changes: `git commit -m 'Add amazing feature'`
5. Push to branch: `git push origin feature/amazing-feature`
6. Open a Pull Request

---

## 📄 License

Dual-licensed under **MIT OR Apache-2.0** at your option.

See [LICENSE](LICENSE) for details.

---

## 🙏 Acknowledgments

- [Tauri](https://tauri.app) — Secure, lightweight desktop framework
- [ONNX Runtime](https://onnxruntime.ai) — Cross-platform ML inference
- [sqlite-vec](https://github.com/asg017/sqlite-vec) — Vector search in SQLite
- [HDBSCAN](https://hdbscan.readthedocs.io) — Hierarchical density-based clustering
- [Model2Vec](https://github.com/MinishLab/Model2Vec) — Static embedding distillation