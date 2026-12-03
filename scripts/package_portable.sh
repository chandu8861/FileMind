#!/usr/bin/env bash
# FileMind Portable Package Builder
# Assembles ./dist/FileMind-Portable/ for USB distribution.
#
# Usage: ./scripts/package_portable.sh [--release] [--output ./dist/FileMind-Portable]

set -euo pipefail

BUILD_MODE="release"
OUTPUT_DIR="./dist/FileMind-Portable"

while [[ $# -gt 0 ]]; do
    case "$1" in
        --release) BUILD_MODE="release"; shift ;;
        --debug)   BUILD_MODE="debug"; shift ;;
        --output)  OUTPUT_DIR="$2"; shift 2 ;;
        *) echo "Unknown argument: $1" >&2; exit 2 ;;
    esac
done

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
PROJECT_ROOT="$(cd "${SCRIPT_DIR}/.." && pwd)"
DATA_DIR="${OUTPUT_DIR}/data"

RED='\033[0;31m'; GREEN='\033[0;32m'; YELLOW='\033[1;33m'; NC='\033[0m'
log_info()  { echo -e "${GREEN}[INFO]${NC} $*"; }
log_warn()  { echo -e "${YELLOW}[WARN]${NC} $*"; }
log_error() { echo -e "${RED}[ERROR]${NC} $*"; exit 1; }
log_pass()  { echo -e "\033[0;36m[PASS]\033[0m $*"; }

echo "=========================================="
echo "  FileMind Portable Package Builder"
echo "  Mode:       ${BUILD_MODE}"
echo "  Output:     ${OUTPUT_DIR}"
echo "  Project:    ${PROJECT_ROOT}"
echo "=========================================="

cd "${PROJECT_ROOT}"

# ---------------------------------------------------------------------------
# 1. Build the binary
# ---------------------------------------------------------------------------
log_info "Building ${BUILD_MODE} binary (cargo -p filemind)..."
if [[ "${BUILD_MODE}" == "release" ]]; then
    cargo build --release -p filemind
else
    cargo build -p filemind
fi

BINARY_NAME="filemind"
[[ "$OSTYPE" == msys* || "$OSTYPE" == cygwin* || "$OSTYPE" == win32 || "$(uname -s)" == "Windows_NT" ]] && BINARY_NAME="filemind.exe"
BINARY_PATH="target/${BUILD_MODE}/${BINARY_NAME}"
[[ ! -f "${BINARY_PATH}" ]] && log_error "Binary not found at ${BINARY_PATH}"

# ---------------------------------------------------------------------------
# 2. Fetch models + ONNX Runtime
# ---------------------------------------------------------------------------
# Models go directly into the output data dir (canonical single-copy layout).
if [[ -f "scripts/fetch_models.sh" ]]; then
    log_info "Fetching embedding models into ${DATA_DIR}..."
    bash scripts/fetch_models.sh --data-dir "${DATA_DIR}"
else
    log_error "fetch_models.sh not found"
fi

# Runtime library is fetched into the project cache (NOT the output data dir) so
# the portable bundle ships exactly one copy, alongside the binary.
RUNTIME_CACHE="${PROJECT_ROOT}/data/runtime"
if [[ -f "scripts/fetch_onnxruntime.sh" ]]; then
    log_info "Fetching ONNX Runtime shared library into cache (${RUNTIME_CACHE})..."
    bash scripts/fetch_onnxruntime.sh --data-dir "${PROJECT_ROOT}/data"
else
    log_warn "fetch_onnxruntime.sh not found. onnxruntime shared library will be missing."
fi

# ---------------------------------------------------------------------------
# 3. Assemble output directory
# ---------------------------------------------------------------------------
rm -rf "${OUTPUT_DIR}"
mkdir -p "${OUTPUT_DIR}"

log_info "Copying binary..."
cp "${BINARY_PATH}" "${OUTPUT_DIR}/${BINARY_NAME}"

if [[ "${PLATFORM_LIB:-}" == "" ]]; then
    case "$(uname -s)" in
        MINGW*|MSYS*|CYGWIN*|Windows_NT) RUNTIME_DLL="${RUNTIME_CACHE}/onnxruntime.dll" ;;
        *)                               RUNTIME_DLL="${RUNTIME_CACHE}/libonnxruntime.so.1" ;;
    esac
else
    RUNTIME_DLL="${PLATFORM_LIB}"
fi

if [[ -f "${RUNTIME_DLL}" ]]; then
    log_info "Copying onnxruntime shared library (single copy, alongside binary)..."
    cp "${RUNTIME_DLL}" "${OUTPUT_DIR}/onnxruntime.dll"
else
    log_error "onnxruntime shared library not found at ${RUNTIME_DLL}"
fi

log_info "Creating portable.flag..."
touch "${OUTPUT_DIR}/portable.flag"

log_info "Verifying models and manifest (fetched into ${DATA_DIR}/models)..."
[[ -f "${DATA_DIR}/models/manifest.json" ]] || log_error "manifest.json not found in ${DATA_DIR}/models"
for profile in standard lite; do
    [[ -d "${DATA_DIR}/models/${profile}" ]] || log_error "Model profile directory missing: ${DATA_DIR}/models/${profile}"
done

mkdir -p "${DATA_DIR}/logs"

# ---------------------------------------------------------------------------
# 4. Default config.toml
# ---------------------------------------------------------------------------
log_info "Creating default config.toml..."
cat > "${DATA_DIR}/config.toml" <<EOF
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

# ---------------------------------------------------------------------------
# 5. Portable README
# ---------------------------------------------------------------------------
log_info "Creating portable README..."
VERSION="$(grep '^version' Cargo.toml | head -1 | cut -d'"' -f2)"
BUILD_DATE="$(date -u +"%Y-%m-%d")"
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
- Models: ./data/models/  (Standard + Lite, see manifest.json)
- Config: ./data/config.toml
- Logs: ./data/logs/
- Runtime: onnxruntime.dll (shipped alongside filemind.exe)

COPY TO USB:
- Copy this entire folder to any USB drive
- Run directly from USB on any compatible OS
- Paths resolve automatically via volume IDs

MODEL PROFILES:
- Lite:    Fast, low RAM (minishlab/potion-base-4M model2vec)
- Standard: Balanced (Xenova/bge-small-en-v1.5 INT8 ONNX, default)

SETTINGS:
- Access via gear icon or Settings in sidebar
- Change model profile, enable OCR, configure exclusions

TROUBLESHOOTING:
- "ML Not Initialized": Click "Initialize ML" in header
- High memory: Switch to Lite profile in Settings
- Permission errors: Run from a writable location (not read-only USB)

LICENSE: MIT OR Apache-2.0
VERSION: ${VERSION}
BUILD DATE: ${BUILD_DATE}
EOF

# ---------------------------------------------------------------------------
# 6. Bundle size report
# ---------------------------------------------------------------------------
BUNDLE_SIZE="$(du -sh "${OUTPUT_DIR}" | cut -f1)"
BUNDLE_BYTES="$(find "${OUTPUT_DIR}" -type f -printf '%s\n' 2>/dev/null | awk '{s+=$1} END {print s+0}' || echo 0)"
BUNDLE_MB="$(awk -v b="${BUNDLE_BYTES}" 'BEGIN {printf "%.1f", b / 1000000}')"

echo ""
echo "=========================================="
echo "  Portable package created"
echo "  Location: ${OUTPUT_DIR}"
echo "  Size: ${BUNDLE_MB} MB (budget <= 200 MB)"
echo "=========================================="
find "${OUTPUT_DIR}" -type f | head -30

if [[ "${BUNDLE_MB}" =~ ^[0-9.]+$ ]] && awk -v m="${BUNDLE_MB}" 'BEGIN {exit !(m > 200)}'; then
    log_warn "Bundle size ${BUNDLE_MB} MB exceeds the 200 MB portable budget"
fi

echo ""
echo "Next: ./scripts/verify_portable_build.sh -portable-dir ${OUTPUT_DIR}"
echo "To test: cd ${OUTPUT_DIR} && ./filemind"
