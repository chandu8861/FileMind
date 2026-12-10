# FileMind User Guide

> Complete end-user & developer handbook: installation, filesystem integration, search, smart folders, deduplication, rollback, testing, and portable mode.

---

## 1. Installation & Setup

### Option A: Run from Source (Windows / macOS / Linux)
1. **Install Prerequisites**:
   - **Rust** 1.90+ (`rustup install stable`)
   - **Node.js** 20+
   - **Windows**: Visual Studio 2022 (C++ Desktop workload) + WebView2 Runtime (pre-installed on Windows 10/11)
   - **Linux**: `libwebkit2gtk-4.1-dev`, `libssl-dev`, `pkg-config`
2. **Clone & Install Dependencies**:
   ```powershell
   git clone https://github.com/filemind/filemind
   cd filemind
   npm install
   ```
3. **Download Offline ML Models & ONNX Runtime**:
   ```powershell
   # Windows PowerShell
   .\scripts\fetch_models.ps1
   .\scripts\fetch_onnxruntime.ps1
   ```
   *(On Linux/macOS, run `./scripts/fetch_models.sh` and `./scripts/fetch_onnxruntime.sh`.)*
4. **Launch FileMind**:
   ```powershell
   npx tauri dev       # Development mode (hot reload)
   npx tauri build     # Release installer / executable
   ```

### Option B: Portable Mode (USB Drive)
1. Build or copy the portable bundle (`.\scripts\package_portable.ps1`).
2. Place an empty file named `portable.flag` next to `filemind.exe`, or launch with `--portable`.
3. All data (`filemind.db`, `models/`, `config.toml`) stays inside `./data/` next to the executable.

---

## 2. Managing Watched Folders & Scanning

Open **Watched Folders** (the default home screen):

### Adding Folders (3 Ways)
1. **Native Windows Folder Picker**: Under **Add Folder**, click **Browse Folder** to open the standard Windows folder selection dialog (navigate `C:`, `D:`, expand folders, select a directory), add an optional custom **Label** (e.g. `AI Research`), and click **Add Folder**.
2. **Manual Path Entry**: Type or paste any directory path into **Folder Path**, optionally set a **Label** (defaults to the folder name if left blank), and click **Add Folder**.
3. **Quick Access / Drives**: Expand **Quick Access** or **Drives** and click **Watch & Index** on any OS user folder or drive.

- **Validation**: FileMind verifies that the path exists, is a directory, and is not already watched.
- **Edit**: Click the **Pencil** icon on any watched folder row to edit its path or custom label at any time.
- **Remove**: Click the **Trash** icon to remove a watched folder; FileMind cancels any active scan for it, cleans up its DB entries, and automatically refreshes Search, Storage, Duplicates, Smart Folders, and Auto Triage.

### Scan Controls (`0%–100%`)
- **Scan All**: Starts parallel scanning across enabled watched folders with a live progress bar (`discovering` → `processing` → `saving` → `0%–100%`).
- **Pause / Resume**: Pauses active scanning cleanly and resumes from where it paused.
- **Smart File-Type Filtering**: Executables/installers (`.exe`, `.msi`, etc.), ML weights (`.onnx`, `.safetensors`, `.gguf`), archives, and large opaque binaries (>25 MB) are indexed as `metadata_only` so search and storage analytics see them without wasting ONNX embedding time.

---

## 3. Search & Browse Files (Entire File System)

### Global Search (`Ctrl + K`)
| Mode | What It Searches | Best For |
|------|------------------|----------|
| **Hybrid** (default) | Semantic + FTS5 on Watched Folders + live PC filename search | General search & best relevance |
| **Semantic** | 384-d vector similarity on indexed Watched Folders | Conceptual queries (e.g. `"machine learning research"`) |
| **Keyword** | Exact FTS5 term matching + live PC filename search | Exact filenames, extensions, IDs |

- **Scope Toggle**:
  - **This PC + Watched** (default): Merges indexed Watched Folder results with a bounded live walk across your user filesystem (skipping OS/dev noise like `Windows`, `node_modules`, `.git`, `target`).
  - **Watched Only**: Searches only your indexed Watched Folders.
- **Inline Filters**: Combine queries with `ext:pdf`, `ext:rs`, `size:>1MB`, `folder:Documents`, etc.

### Browse Files
- Navigate any drive (`C:\`, `D:\`) or dynamic OS Quick Access folder (`Desktop`, `Documents`, `Downloads`, etc.).
- Toggle **Subfolders** next to the filter box to search recursively inside the currently open directory even if it is not a Watched Folder.
- Click **Watch & Index** in the toolbar to add and scan the current folder in one click.
- Click any file to inspect metadata, **Open** it in Windows, or **Reveal in Explorer**.

---

## 4. Windows Explorer Integration

Enable **Windows Explorer Integration** in **Settings**:
- Adds **FileMind** context-menu actions (`Search with FileMind`, `Triage with FileMind`, `Inspect in FileMind`) under `HKCU` (no admin rights required).
- **Global Hotkey**: Press `Ctrl + Shift + Space` anywhere in Windows to open FileMind Quick Search.
- **System Tray**: Minimize/Show/Quick Search/Quit from the Windows system tray icon.

---

## 5. Smart Folders (Hierarchical Clustering)

1. Ensure at least one Watched Folder is scanned (`file_count > 0`) and ML is initialized (auto-initializes on startup; status shown as `ML Ready` in the header).
2. Open **Smart Folders** and click **Generate Smart Folders**.
3. Select the indexed Watched Folder you want to organize (e.g. `Documents`).
4. FileMind embeds documents (if not already embedded) and creates a hierarchical tree:
   ```text
   Documents (Smart Folder)
    ├── Research & Machine Learning
    ├── Invoices & Statements
    └── Project Reports
   ```
5. Click **Explore** on any parent or child Smart Folder to open the **Cluster Contents** panel showing the exact assigned files (`files.length === file_count`), with one-click **Open** and **Reveal in Explorer**.
6. Use **Custom Params** to filter by specific watched folders or adjust `Min Cluster Size` / `Max Clusters`, **Delete** individual or selected clusters, or **Reset Smart Folders** to clear all clusters.

---

## 6. Storage Analyzer, Duplicate Center, Auto Triage & Smart Import

- **Storage Analyzer**: Interactive treemap, largest files/folders, extension breakdown, and reclaimable space.
- **Duplicate Center**: 4-stage deduplication (**Exact BLAKE3**, **Near SimHash/MinHash**, **Cross-Format Semantic**, **All**). Hardlinks are never flagged. **Remove** moves selected non-keepers safely to OS Trash.
- **Auto Triage**: Detects messy folders (e.g. `Downloads`), suggests grouping/archiving actions, and executes via dry-run plans recorded in **Action History** with one-click **Rollback**.
- **Smart Import**: Drag & drop files to check for duplicates, get folder recommendations, preview dry-run changes, and either create shortcuts or move files with full rollback.

---

## 7. Built-In Sample Playground & Running Tests

### In-App Sample Playground (No Setup Needed)
Open **Settings → Diagnostics → Sample Playground & Live E2E Check**:
1. Click **1. Create & Index Sample Playground** — generates a multi-topic sample folder (ML research papers, invoices, exact duplicate, meeting notes, and a `.exe` binary), adds it as a Watched Folder, scans it, generates ML embeddings, and creates Smart Folders.
2. Click **2. Run Live E2E Self-Check** — runs live assertions across Scan, ML Embeddings, Keyword Search, Semantic Search, Hybrid Search, Duplicate Detection, and Smart Folders, showing ✅/❌ status and timings.
3. Click **Clean Up Sample** when finished.

### Standalone Sample Dataset Script
```powershell
python scripts\generate_sample_data.py --output .\sample_data --count 50
```

### Automated Test Suites
```powershell
# Rust formatting, Clippy, and all workspace + integration tests
cargo fmt --all --check
cargo clippy --workspace --all-targets --features integration-tests -- -D warnings
cargo test --workspace --features integration-tests

# Frontend lint, typecheck, unit tests, and Playwright E2E
npm run lint
npx tsc --noEmit
npx vitest run
npx playwright test --reporter=list
```
