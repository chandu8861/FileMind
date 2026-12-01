#!/usr/bin/env bash
# FileMind Portable Package Builder
# Creates a self-contained portable directory for USB distribution
# Usage: ./scripts/package_portable.sh [--release] [--output ./filemind-portable]

set -euo pipefail

BUILD_MODE="${1:-release}"
OUTPUT_DIR="${2:-./filemind-portable}"
PROJECT_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"

# Colors
RED='\033[0;31m'
GREEN='\033[0;32m'
YELLOW='\033[1;33m'
NC='\033[0m'

log_info() { echo -e "${GREEN}[INFO]${NC} $*"; }
log_warn() { echo -e "${YELLOW}[WARN]${NC} $*"; }
log_error() { echo -e "${RED}[ERROR]${NC} $*"; }

main() {
    echo "=========================================="
    echo "  FileMind Portable Package Builder"
    echo "  Mode: ${BUILD_MODE}"
    echo "  Output: ${OUTPUT_DIR}"
    echo "=========================================="

    cd "${PROJECT_ROOT}"

    # Build release binary
    log_info "Building release binary..."
    if [[ "${BUILD_MODE}" == "release" ]]; then
        cargo build --release -p filemind
    else
        cargo build -p filemind
    fi

    # Determine binary name and path
    local binary_name="filemind"
    if [[ "$OSTYPE" == "msys" || "$OSTYPE" == "cygwin" || "$OSTYPE" == "win32" ]]; then
        binary_name="filemind.exe"
    fi

    local binary_path
    if [[ "${BUILD_MODE}" == "release" ]]; then
        binary_path="target/release/${binary_name}"
    else
        binary_path="target/debug/${binary_name}"
    fi

    if [[ ! -f "${binary_path}" ]]; then
        log_error "Binary not found at ${binary_path}"
        exit 1
    fi

    # Clean and create output directory
    rm -rf "${OUTPUT_DIR}"
    mkdir -p "${OUTPUT_DIR}"

    # Copy binary
    log_info "Copying binary..."
    cp "${binary_path}" "${OUTPUT_DIR}/"

    # Create portable.flag
    log_info "Creating portable.flag..."
    touch "${OUTPUT_DIR}/portable.flag"

    # Create data directory structure
    log_info "Creating data directory structure..."
    mkdir -p "${OUTPUT_DIR}/data/models"
    mkdir -p "${OUTPUT_DIR}/data/logs"

    # Create default config.toml
    log_info "Creating default config.toml..."
    cat > "${OUTPUT_DIR}/data/config.toml" <<EOF
# FileMind Configuration
# This file is auto-generated. Edit via Settings UI.

[app]
theme = "system"
language = "en"

[ml]
model_profile = "standard"
ocr_enabled = false
local_llm_endpoint = ""

[scanner]
excluded_folders = [
    "node_modules",
    ".git",
    "target",
    "__pycache__",
    ".venv",
    "dist",
    "build",
    "\$RECYCLE.BIN",
    "System Volume Information"
]
parallelism = 0  # 0 = auto (num_cpus)
batch_size = 100

[storage]
wal_mode = true
mmap_size_mb = 256
max_read_connections = 4

[worker]
enabled = true
interval_sec = 300
batch_size = 50
battery_throttle = true
memory_limit_mb = 450
EOF

    # Fetch default model if script exists
    if [[ -f "scripts/fetch_default_model.sh" ]]; then
        log_info "Fetching default model..."
        bash scripts/fetch_default_model.sh --data-dir "${OUTPUT_DIR}/data"
    else
        log_warn "Model fetch script not found. Model will be downloaded on first run."
    fi

    # Copy frontend assets (if needed for Tauri sidecar)
    if [[ -d "src-tauri/target/release/bundle" ]]; then
        log_info "Copying Tauri bundle assets..."
        cp -r src-tauri/target/release/bundle/* "${OUTPUT_DIR}/" 2>/dev/null || true
    fi

    # Create README for portable users
    log_info "Creating portable README..."
    cat > "${OUTPUT_DIR}/README_PORTABLE.txt" <<EOF
FileMind Portable Edition
=========================

This is a self-contained, portable version of FileMind.
All data lives in the ./data/ directory alongside this executable.

QUICK START:
1. Run filemind (or filemind.exe on Windows)
2. Click "Add Folder" to select directories to index
3. Click "Scan" to start indexing

PORTABLE MODE:
- Enabled automatically by portable.flag file
- Database: ./data/filemind.db
- Models: ./data/models/
- Config: ./data/config.toml
- Logs: ./data/logs/

COPY TO USB:
- Copy this entire folder to any USB drive
- Run directly from USB on any compatible OS
- Paths resolve automatically via volume IDs

MODEL PROFILES:
- Lite: Fast, low RAM (~8 MB model)
- Standard: Balanced (~23 MB model, default)
- Pro: Best quality (~130 MB model, requires download)

SETTINGS:
- Access via gear icon or Settings in sidebar
- Change model profile, enable OCR, configure exclusions

TROUBLESHOOTING:
- "ML Not Initialized": Click "Initialize ML" in header
- High memory: Switch to Lite profile in Settings
- Permission errors: Run from writable location (not read-only USB)

LICENSE: MIT OR Apache-2.0
VERSION: $(grep '^version' Cargo.toml | head -1 | cut -d'"' -f2)
BUILD DATE: $(date -u +"%Y-%m-%d")
EOF

    # Calculate bundle size
    local bundle_size
    bundle_size=$(du -sh "${OUTPUT_DIR}" | cut -f1)
    log_info "Bundle size: ${bundle_size}"

    # Verify structure
    log_info "Verifying portable structure..."
    find "${OUTPUT_DIR}" -type f | head -20

    echo ""
    echo "=========================================="
    echo "  ✅ Portable package created!"
    echo "  Location: ${OUTPUT_DIR}"
    echo "  Size: ${bundle_size}"
    echo "=========================================="
    echo ""
    echo "To test: cd ${OUTPUT_DIR} && ./filemind"
    echo "To distribute: zip -r filemind-portable.zip ${OUTPUT_DIR}"
}

main "$@"