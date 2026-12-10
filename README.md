# FileMind

> A 100% offline, portable, ML-powered desktop file manager for Windows, macOS, and Linux.

[![Build Status](https://github.com/filemind/filemind/workflows/CI/badge.svg)](https://github.com/filemind/filemind/actions)
[![License](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue.svg)](LICENSE)
[![Rust](https://img.shields.io/badge/rust-1.90%2B-orange.svg)](https://www.rust-lang.org)
[![Tauri](https://img.shields.io/badge/tauri-2.x-blue.svg)](https://tauri.app)

---

## ✨ Features

- **🔍 Hybrid, Semantic & Whole-PC Search** — FTS5 + Vector similarity (RRF) over indexed Watched Folders, plus bounded live filesystem search (`This PC + Watched` scope) for Keyword and Hybrid modes, and inline filters (`ext:`, `size:`, `folder:`).
- **📂 Watched Folders & Native Picker** — Add folders via the native Windows Folder Picker, visual directory browser, or manual path entry with optional custom labels, path validation, duplicate checks, and live scan progress (`0%–100%`, Pause/Resume/Cancel).
- **🧭 Browse Files** — Navigate any drive or folder on your system with dynamic OS Quick Access, live recursive subfolder search, one-click **Watch & Index**, and rich metadata badges for indexed files.
- **🧠 Hierarchical Smart Folders** — Select an indexed Watched Folder to group its documents into a dedicated Smart Folder container (`<Folder> (Smart Folder)`) with semantic c-TF-IDF child clusters, exact file counts, custom parameters, and single/bulk delete or reset.
- **⚡ Smart File-Type Indexing Tiers** — Automatically indexes applications (`.exe`, `.msi`, etc.), ML models (`.onnx`, `.safetensors`, `.gguf`), archives, and large opaque binaries as `metadata_only` without wasting ONNX embedding cycles.
- **🔄 4-Stage Deduplication** — Exact (BLAKE3) → Near (SimHash/MinHash) → Cross-Format Semantic deduplication with hardlink safety and OS Trash cleanup.
- **↩️ Transactional Rollback & Auto Triage** — Dry-run previews, one-click undo, action history, and messy-folder triage suggestions.
- **🪟 Windows Explorer Integration** — Optional HKCU context-menu verbs (`Search`, `Triage`, `Inspect`), system tray, single-instance deep actions, and global hotkey (`Ctrl+Shift+Space`).
- **🧪 Built-In Sample Playground** — One-click sample corpus generator and 7-point live E2E self-check in **Settings → Diagnostics**.

---

## 🚀 Quick Start

### Prerequisites
- **Rust** 1.90+ (`rustup install stable`)
- **Node.js** 20+ (`nvm install 20`)
- **System dependencies**:
  - Windows: Visual Studio 2022 (C++ build tools) + WebView2 Runtime
  - Linux: `libwebkit2gtk-4.1-dev`, `libssl-dev`, `pkg-config`
  - macOS: Xcode Command Line Tools

### Development Setup

```powershell
# 1. Clone the repository
git clone https://github.com/filemind/filemind
cd filemind

# 2. Install frontend dependencies
npm install

# 3. Download offline embedding models & ONNX Runtime (Windows PowerShell)
.\scripts\fetch_models.ps1
.\scripts\fetch_onnxruntime.ps1
# (On Linux/macOS: ./scripts/fetch_models.sh && ./scripts/fetch_onnxruntime.sh)

# 4. Run in development mode (hot reload)
npx tauri dev
```

### Production & Portable Build

```powershell
# Build optimized release binary
npx tauri build

# Create self-contained portable package (Windows)
.\scripts\package_portable.ps1
.\scripts\verify_portable_build.ps1
```

Launch in portable mode with `--portable` or by placing a `portable.flag` file next to `filemind.exe` so all data (`filemind.db`, `models/`, `config.toml`) stays in `./data/`.

---

## 🧠 Model Profiles

| Profile | Model | Size | Dimensions | Use Case |
|---------|-------|------|------------|----------|
| **Lite** | `potion-base-4M` (Model2Vec) | ~14.4 MB | 256-d | Ultra-fast, low RAM |
| **Standard** | `BAAI/bge-small-en-v1.5` (INT8 ONNX) | ~32.2 MB | 384-d | Balanced semantic accuracy (default) |
| **Pro** | `nomic-embed-text-v1.5` (INT8 ONNX) | ~130 MB | 768-d | Long-context (8192 tokens) |

---

## 🏗️ Project Structure

```text
├── src/                        # React + TypeScript + Zustand frontend
│   ├── components/             # DirectoryBrowserView, DiagnosticsPanel, SmartImportView, etc.
│   ├── hooks/                  # Tauri IPC wrappers (useTauriApi.ts)
│   └── stores/                 # Zustand state stores
├── src-tauri/                  # Tauri 2.x desktop shell, tray, hotkey, IPC commands
│   ├── capabilities/           # Tauri v2 ACL capabilities (default.json)
│   └── src/                    # main.rs, commands.rs, worker.rs, state.rs, explorer_integration.rs
├── crates/
│   ├── filemind-core/          # Domain models, Config, PortablePaths
│   ├── filemind-store/         # SQLite WAL, migrations, FTS5, vector search, repositories
│   ├── filemind-scanner/       # Parallel ignore-walker, Windows cloud-placeholder guards, batch DB persist
│   ├── filemind-extract/       # Text, PDF, Office, and tree-sitter code extractors
│   ├── filemind-ml/            # Dual-engine embeddings (ORT / Lite), dedup, clustering, classification
│   └── filemind-actions/       # Dry-run action plans, OS Trash, transactional rollback
├── integration-tests/          # Rust end-to-end DB, pipeline, and safety tests
├── tests/e2e/                  # Playwright UI tests (mocked Tauri IPC)
├── scripts/                    # Model/runtime fetchers, sample data generator, portable packaging
└── docs/                       # Architecture, IPC API, Security/Privacy, Benchmarks, User Guide
```

---

## 🧪 Testing & Verification

```powershell
# Rust formatting, Clippy, and full workspace + integration tests
cargo fmt --all --check
cargo clippy --workspace --all-targets --features integration-tests -- -D warnings
cargo test --workspace --features integration-tests

# Frontend lint, typecheck, unit tests, and Playwright E2E
npm run lint
npx tsc --noEmit
npx vitest run
npx playwright test --reporter=list

# Standalone sample dataset generator (optional)
python scripts/generate_sample_data.py --output ./sample_data --count 50
```

You can also run the built-in **Sample Playground & Live E2E Self-Check** directly inside the app under **Settings → Diagnostics**.

---

## 📖 Documentation

| Document | Description |
|----------|-------------|
| [User Guide](docs/USER_GUIDE.md) | End-user handbook (search, dedup, rollback, portable mode) |
| [Architecture](docs/ARCHITECTURE.md) | System diagrams, dataflow, schema, design trade-offs |
| [API Reference](docs/API_IPC.md) | Tauri IPC commands, events & payload types |
| [Security & Privacy](docs/SECURITY_PRIVACY.md) | Threat model, symlink/hardlink guards, offline guarantees |
| [Benchmarks](docs/BENCHMARKS.md) | Methodology & evaluation benchmarks |

---

## 📄 License

Dual-licensed under **MIT OR Apache-2.0** at your option. See [LICENSE](LICENSE) for details.
