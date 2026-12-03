#!/usr/bin/env bash
# FileMind ONNX Runtime Fetcher
# Downloads the official onnxruntime release matching the repo's ort crate version
# (ort 2.0.0-rc.15 <-> ONNX Runtime 1.31.0), verifies SHA-256, and extracts the
# shared library into ./data/runtime/.
#
# The ort crate uses load-dynamic, so FileMind ships the onnxruntime shared
# library next to the binary and loads it at runtime via ort::init_from().
#
# NOTE: GitHub (github.com/microsoft/onnxruntime) has been returning 404 for
# release assets since late November 2026. PyPI wheels remain available and are
# used instead. Wheel SHA-256 values come from the PyPI JSON API.
#
# Usage: ./scripts/fetch_onnxruntime.sh [--data-dir ./data] [--force]

set -euo pipefail

DATA_DIR="./data"
FORCE=0

while [[ $# -gt 0 ]]; do
    case "$1" in
        --data-dir) DATA_DIR="$2"; shift 2 ;;
        --force) FORCE=1; shift ;;
        -h|--help)
            echo "Usage: $0 [--data-dir ./data] [--force]"
            exit 0 ;;
        *) echo "Unknown argument: $1" >&2; exit 2 ;;
    esac
done

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"

log_info()  { echo -e "\033[0;32m[INFO]\033[0m $*"; }
log_warn()  { echo -e "\033[1;33m[WARN]\033[0m $*"; }
log_error() { echo -e "\033[0;31m[ERROR]\033[0m $*"; exit 1; }
log_pass()  { echo -e "\033[0;36m[PASS]\033[0m $*"; }

check_deps() {
    for cmd in curl sha256sum mkdir python3; do
        command -v "$cmd" >/dev/null 2>&1 || log_error "Required command '$cmd' not found"
    done
}

# ---------------------------------------------------------------------------
# Pinned ONNX Runtime version, matched to the ort crate version in Cargo.toml.
# ort 2.0.0-rc.15 -> ONNX Runtime 1.31.0 (crates.io: "A safe Rust wrapper for
# ONNX Runtime 1.31").
# ---------------------------------------------------------------------------
ORT_CRATE_VERSION="2.0.0-rc.15"
ONNX_RUNTIME_VERSION="1.31.0"

RUNTIME_DIR="$(cd "$DATA_DIR" && pwd)/runtime"
MANIFEST_HASH="${RUNTIME_DIR}/runtime.sha256"

# platform: url wheel_sha256 out_name internal_path
case "$(uname -s)" in
    MINGW*|MSYS*|CYGWIN*|Windows_NT)
        PLATFORM="win"
        WHEEL_URL="https://files.pythonhosted.org/packages/37/de/6cab7e39917cc87728d2f00abe97c81fe86b29f9e1f758627864c28f0c21/onnxruntime-1.31.0-cp311-cp311-win_amd64.whl"
        WHEEL_SHA256="317608967b03807ed4661113b08293fac02a1db6496a6863a07d9f19232936ad"
        LIB_NAME="onnxruntime.dll"
        OUT_NAME="onnxruntime.dll"
        INTERNAL_PATH="onnxruntime/capi/onnxruntime.dll"
        ;;
    Linux)
        PLATFORM="linux"
        WHEEL_URL="https://files.pythonhosted.org/packages/a6/72/6c57163b63b5343853d7f0619c4f424a6e53ee762d7263667ff004bfede1/onnxruntime-1.31.0-cp311-cp311-manylinux_2_28_x86_64.whl"
        WHEEL_SHA256="d4092b78fc5bab77ce6522393098cdb2535423045ecdcff15cc0d022162d6b66"
        LIB_NAME="libonnxruntime.so.1.31.0"
        OUT_NAME="libonnxruntime.so.1"
        INTERNAL_PATH="onnxruntime/capi/libonnxruntime.so.1.31.0"
        ;;
    Darwin)
        PLATFORM="osx"
        WHEEL_URL="https://files.pythonhosted.org/packages/a7/e7/61b2768393646bd12e31eeb71958193f4e02c98c4980cf9289d19bbb4a8f/onnxruntime-1.31.0-cp311-cp311-macosx_14_0_arm64.whl"
        WHEEL_SHA256="cbf1a7f6470ddfe9dbc781966af8ce4a10e1858d75a93f93cc6b9367c9587870"
        LIB_NAME="libonnxruntime.1.31.0.dylib"
        OUT_NAME="libonnxruntime.1.dylib"
        INTERNAL_PATH="onnxruntime/capi/libonnxruntime.1.31.0.dylib"
        ;;
    *)
        log_error "Unsupported platform: $(uname -s)"
        ;;
esac

log_info "=========================================="
log_info "  FileMind ONNX Runtime Fetcher"
log_info "  ort crate version : ${ORT_CRATE_VERSION}"
log_info "  ONNX Runtime      : ${ONNX_RUNTIME_VERSION}"
log_info "  Platform          : ${PLATFORM}"
log_info "  Output dir        : ${RUNTIME_DIR}"
log_info "=========================================="

mkdir -p "${RUNTIME_DIR}"

WHEEL_PATH="${RUNTIME_DIR}/onnxruntime-${ONNX_RUNTIME_VERSION}-${PLATFORM}.whl"
LIB_OUT="${RUNTIME_DIR}/${OUT_NAME}"

# Skip if already present and verified
if [[ ${FORCE} -eq 0 && -f "${LIB_OUT}" && -f "${MANIFEST_HASH}" ]]; then
    recorded="$(cat "${MANIFEST_HASH}" | tr -d '[:space:]')"
    actual="$(sha256sum "${LIB_OUT}" | cut -d' ' -f1)"
    if [[ "${actual^^}" == "${recorded^^}" ]]; then
        log_pass "Runtime library already verified: ${LIB_OUT} (${actual})"
        exit 0
    fi
    log_warn "Recorded runtime hash does not match existing file. Re-downloading."
fi

# Download wheel
log_info "Downloading ONNX Runtime ${ONNX_RUNTIME_VERSION} wheel (${PLATFORM})..."
log_info "  ${WHEEL_URL}"
if ! curl -fL --progress-bar -o "${WHEEL_PATH}.tmp" "${WHEEL_URL}"; then
    rm -f "${WHEEL_PATH}.tmp"
    log_error "Failed to download ONNX Runtime wheel"
fi
mv "${WHEEL_PATH}.tmp" "${WHEEL_PATH}"

# Verify wheel SHA-256
wheel_hash="$(sha256sum "${WHEEL_PATH}" | cut -d' ' -f1)"
if [[ "${wheel_hash^^}" != "${WHEEL_SHA256^^}" ]]; then
    rm -f "${WHEEL_PATH}"
    log_error "ONNX Runtime wheel SHA-256 mismatch!"
    log_error "Expected: ${WHEEL_SHA256}"
    log_error "Actual:   ${wheel_hash}"
fi
log_pass "Wheel SHA-256 verified: ${wheel_hash}"

# Extract the shared library from the wheel (single entry)
python3 - "${WHEEL_PATH}" "${INTERNAL_PATH}" "${LIB_OUT}" <<'PY'
import sys, zipfile
wheel, internal, out = sys.argv[1], sys.argv[2], sys.argv[3]
with zipfile.ZipFile(wheel) as z:
    try:
        data = z.read(internal)
    except KeyError:
        sys.exit(f"[ERROR] {internal} not found in wheel")
with open(out, "wb") as f:
    f.write(data)
PY

if [[ ! -f "${LIB_OUT}" ]]; then
    rm -f "${WHEEL_PATH}"
    log_error "Could not find ${LIB_NAME} inside the ONNX Runtime wheel"
fi

# Record hash of the extracted library
lib_hash="$(sha256sum "${LIB_OUT}" | cut -d' ' -f1)"
printf '%s\n' "${lib_hash}" > "${MANIFEST_HASH}"

# Cleanup wheel archive (we only need the shared library)
rm -f "${WHEEL_PATH}"

log_pass "Extracted ${LIB_NAME} to ${LIB_OUT}"
log_pass "Runtime library SHA-256: ${lib_hash} (recorded in ${MANIFEST_HASH})"

log_info ""
log_info "=========================================="
log_info "  ONNX Runtime ready"
log_info "=========================================="
