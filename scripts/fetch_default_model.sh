#!/usr/bin/env bash
# FileMind Default Model Fetcher
# Downloads and verifies the default INT8 ONNX model (all-MiniLM-L6-v2)
# Usage: ./scripts/fetch_default_model.sh [--data-dir ./data]

set -euo pipefail

# Configuration
MODEL_NAME="all-MiniLM-L6-v2"
MODEL_REPO="sentence-transformers/${MODEL_NAME}"
MODEL_FILE="onnx/model_int8.onnx"
TOKENIZER_FILE="tokenizer.json"
EXPECTED_MODEL_SHA256="d41d8cd98f00b204e9800998ecf8427e..."  # Replace with actual SHA-256
EXPECTED_TOKENIZER_SHA256="d41d8cd98f00b204e9800998ecf8427e..."  # Replace with actual SHA-256

# Default data directory
DATA_DIR="${1:-./data}"
MODELS_DIR="${DATA_DIR}/models/${MODEL_NAME}"

# Colors
RED='\033[0;31m'
GREEN='\033[0;32m'
YELLOW='\033[1;33m'
NC='\033[0m' # No Color

log_info() { echo -e "${GREEN}[INFO]${NC} $*"; }
log_warn() { echo -e "${YELLOW}[WARN]${NC} $*"; }
log_error() { echo -e "${RED}[ERROR]${NC} $*"; }

# Check dependencies
check_deps() {
    for cmd in curl sha256sum mkdir; do
        if ! command -v "$cmd" &> /dev/null; then
            log_error "Required command '$cmd' not found"
            exit 1
        fi
    done
}

# Create directories
create_dirs() {
    mkdir -p "${MODELS_DIR}"
    log_info "Created models directory: ${MODELS_DIR}"
}

# Download file with progress
download_file() {
    local url="$1"
    local output="$2"
    local description="$3"

    log_info "Downloading ${description}..."
    if curl -fL --progress-bar -o "${output}.tmp" "${url}"; then
        mv "${output}.tmp" "${output}"
        log_info "Downloaded ${description} to ${output}"
    else
        log_error "Failed to download ${description} from ${url}"
        rm -f "${output}.tmp"
        exit 1
    fi
}

# Verify SHA-256 checksum
verify_checksum() {
    local file="$1"
    local expected="$2"
    local description="$3"

    log_info "Verifying ${description} checksum..."
    local actual
    actual=$(sha256sum "${file}" | cut -d' ' -f1)

    if [[ "${actual}" == "${expected}" ]]; then
        log_info "${description} checksum verified: ${actual}"
    else
        log_error "${description} checksum mismatch!"
        log_error "Expected: ${expected}"
        log_error "Actual:   ${actual}"
        exit 1
    fi
}

# Main
main() {
    echo "=========================================="
    echo "  FileMind Default Model Fetcher"
    echo "  Model: ${MODEL_NAME}"
    echo "=========================================="

    check_deps
    create_dirs

    local model_path="${MODELS_DIR}/model.onnx"
    local tokenizer_path="${MODELS_DIR}/tokenizer.json"

    # Skip if already exists and verified
    if [[ -f "${model_path}" && -f "${tokenizer_path}" ]]; then
        log_info "Model files already exist, verifying..."
        if verify_checksum "${model_path}" "${EXPECTED_MODEL_SHA256}" "model" 2>/dev/null && \
           verify_checksum "${tokenizer_path}" "${EXPECTED_TOKENIZER_SHA256}" "tokenizer" 2>/dev/null; then
            log_info "Existing model files are valid. Skipping download."
            exit 0
        else
            log_warn "Existing files failed verification. Re-downloading..."
        fi
    fi

    # Download from Hugging Face
    local base_url="https://huggingface.co/${MODEL_REPO}/resolve/main"
    download_file "${base_url}/${MODEL_FILE}" "${model_path}" "ONNX model"
    download_file "${base_url}/${TOKENIZER_FILE}" "${tokenizer_path}" "tokenizer"

    # Verify checksums
    verify_checksum "${model_path}" "${EXPECTED_MODEL_SHA256}" "ONNX model"
    verify_checksum "${tokenizer_path}" "${EXPECTED_TOKENIZER_SHA256}" "tokenizer"

    # Create model manifest
    cat > "${MODELS_DIR}/manifest.json" <<EOF
{
  "model_name": "${MODEL_NAME}",
  "model_file": "model.onnx",
  "tokenizer_file": "tokenizer.json",
  "embedding_dim": 384,
  "supports_mrl": false,
  "query_prefix": "",
  "doc_prefix": "",
  "sha256_model": "${EXPECTED_MODEL_SHA256}",
  "sha256_tokenizer": "${EXPECTED_TOKENIZER_SHA256}",
  "downloaded_at": "$(date -u +"%Y-%m-%dT%H:%M:%SZ")",
  "source": "https://huggingface.co/${MODEL_REPO}"
}
EOF

    log_info "Created manifest.json"

    echo ""
    echo "=========================================="
    echo "  ✅ Model downloaded and verified!"
    echo "  Location: ${MODELS_DIR}"
    echo "=========================================="
}

main "$@"