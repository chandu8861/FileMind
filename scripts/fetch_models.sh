#!/usr/bin/env bash
# FileMind Model Fetcher
# Downloads and verifies the Standard (INT8 ONNX) and Lite (model2vec) embedding models.
#
# Standard (default): Xenova/bge-small-en-v1.5 -> onnx/model_int8.onnx (~34 MB INT8)
# Lite (pure Rust):   minishlab/potion-base-4M -> model.safetensors + tokenizer.json
#
# Usage: ./scripts/fetch_models.sh [--data-dir ./data] [--force]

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
PROJECT_ROOT="$(cd "${SCRIPT_DIR}/.." && pwd)"

log_info()  { echo -e "\033[0;32m[INFO]\033[0m $*"; }
log_warn()  { echo -e "\033[1;33m[WARN]\033[0m $*"; }
log_error() { echo -e "\033[0;31m[ERROR]\033[0m $*"; exit 1; }
log_pass()  { echo -e "\033[0;36m[PASS]\033[0m $*"; }

check_deps() {
    for cmd in curl sha256sum mkdir; do
        command -v "$cmd" >/dev/null 2>&1 || log_error "Required command '$cmd' not found"
    done
}

sha256_of() { sha256sum "$1" | cut -d' ' -f1; }

hash_matches() {
    local file="$1" expected="$2" label="$3"
    [[ -f "$file" ]] || return 1
    local actual
    actual="$(sha256_of "$file")"
    if [[ -n "${expected}" && "${actual^^}" != "${expected^^}" ]]; then
        log_warn "${label} hash mismatch (expected ${expected}, actual ${actual})"
        return 1
    fi
    return 0
}

download_file() {
    local url="$1" output="$2" label="$3"
    log_info "Downloading ${label}..."
    log_info "  ${url}"
    if curl -fL --progress-bar -o "${output}.tmp" "${url}"; then
        mv "${output}.tmp" "${output}"
        log_info "  saved to ${output}"
    else
        rm -f "${output}.tmp"
        log_error "Failed to download ${label} from ${url}"
    fi
}

MODELS_DIR="${DATA_DIR}/models"
MANIFEST="${MODELS_DIR}/manifest.json"

# ---------------------------------------------------------------------------
# Model profiles
#   standard: repo, embedding_dim, supports_mrl, query_prefix, doc_prefix, files
#   lite:     same
#   files:    "remote local label" entries, newline separated
# ---------------------------------------------------------------------------

STANDARD_REPO="Xenova/bge-small-en-v1.5"
STANDARD_DIM=384
STANDARD_MRL=false
STANDARD_QP=""
STANDARD_DP=""
STANDARD_FILES=$'onnx/model_int8.onnx model.onnx Standard INT8 ONNX model\ntokenizer.json tokenizer.json Standard tokenizer'

LITE_REPO="minishlab/potion-base-4M"
LITE_DIM=256
LITE_MRL=false
LITE_QP=""
LITE_DP=""
LITE_FILES=$'model.safetensors model.safetensors Lite model2vec safetensors\ntokenizer.json tokenizer.json Lite tokenizer\nconfig.json config.json Lite model config'

log_info "=========================================="
log_info "  FileMind Model Fetcher"
log_info "  Data dir: ${DATA_DIR}"
log_info "=========================================="

# Start building manifest JSON
{
    printf '{\n'
    printf '  "format_version": 1,\n'
    printf '  "generated_at": "%s",\n' "$(date -u +"%Y-%m-%dT%H:%M:%SZ")"
    printf '  "onnxruntime": { "version": "1.31.0", "note": "Matches ort crate 2.0.0-rc.15 (ONNX Runtime 1.31)" },\n'
    printf '  "profiles": {\n'

    first_profile=1
    total_bytes=0

    process_profile() {
        local name="$1" repo="$2" dim="$3" mrl="$4" qp="$5" dp="$6" files="$7"
        local dir="${MODELS_DIR}/${name}"
        mkdir -p "${dir}"
        echo -e "\033[0;32m[INFO]\033[0m Created/verified directory: ${dir}" >&2

        local base_url="https://huggingface.co/${repo}/resolve/main"

        printf '    "%s": {\n' "$name"
        printf '      "repo": "%s",\n' "$repo"
        printf '      "embedding_dim": %s,\n' "$dim"
        printf '      "supports_mrl": %s,\n' "$mrl"
        printf '      "query_prefix": "%s",\n' "$qp"
        printf '      "doc_prefix": "%s",\n' "$dp"
        printf '      "files": [\n'

        local first_file=1
        while IFS= read -r line; do
            [[ -z "$line" ]] && continue
            read -r remote local label <<<"$line"
            local dest="${dir}/${local}"
            local skip=0
            local actual_hash=""

            if [[ ${FORCE} -eq 0 && -f "${dest}" && -f "${MANIFEST}" ]]; then
                local existing
                existing="$(python3 -c "import json,sys; d=json.load(open(sys.argv[1])); p=d.get('profiles',{}).get(sys.argv[2],{}); f=[x for x in p.get('files',[]) if x.get('filename')==sys.argv[3]]; print(f[0].get('sha256','') if f else '')" "${MANIFEST}" "${name}" "${local}" 2>/dev/null || true)"
                if [[ -n "${existing}" ]]; then
                    if hash_matches "${dest}" "${existing}" "${local}"; then
                        echo -e "\033[0;32m[INFO]\033[0m ${local} already verified. Skipping download." >&2
                        skip=1
                        actual_hash="${existing}"
                    fi
                fi
            fi

            if [[ ${skip} -eq 0 ]]; then
                download_file "${base_url}/${remote}" "${dest}" "${label}"
                actual_hash="$(sha256_of "${dest}")"
                echo -e "\033[0;36m[PASS]\033[0m ${local} SHA-256: ${actual_hash}" >&2
            fi

            local size
            size="$(stat -c%s "${dest}")"
            total_bytes=$((total_bytes + size))

            if [[ ${first_file} -eq 0 ]]; then printf ',\n'; fi
            first_file=0
            printf '        { "filename": "%s", "size_bytes": %s, "sha256": "%s", "source": "%s/%s" }' \
                "${local}" "${size}" "${actual_hash}" "${base_url}" "${remote}"
        done <<<"$files"

        printf '\n      ]\n'
        printf '    }\n'
    }

    if [[ ${first_profile} -eq 0 ]]; then printf ',\n'; fi
    first_profile=0
    process_profile "standard" "${STANDARD_REPO}" "${STANDARD_DIM}" "${STANDARD_MRL}" "${STANDARD_QP}" "${STANDARD_DP}" "${STANDARD_FILES}"

    if [[ ${first_profile} -eq 0 ]]; then printf ',\n'; fi
    first_profile=0
    process_profile "lite" "${LITE_REPO}" "${LITE_DIM}" "${LITE_MRL}" "${LITE_QP}" "${LITE_DP}" "${LITE_FILES}"

    printf '  }\n'
    printf '}\n'
} > "${MANIFEST}.tmp"

mv "${MANIFEST}.tmp" "${MANIFEST}"
log_info "Wrote manifest: ${MANIFEST}"

log_info ""
log_info "=========================================="
log_info "  Models fetched"
log_info "=========================================="
python3 - <<'PY' "$MANIFEST" "$total_bytes"
import json, sys
m = json.load(open(sys.argv[1]))
total = int(sys.argv[2])
for name, p in m["profiles"].items():
    for f in p["files"]:
        mb = round(f["size_bytes"] / 1_000_000, 2)
        print(f"  {name:<10} {f['filename']:<22} {mb:>10} MB  SHA-256 {f['sha256']}")
print(f"  Total model size: {round(total / 1_000_000, 2):>10} MB")
print("  Location:", sys.argv[1].rsplit("/", 1)[0])
print("==========================================")
PY

log_pass "Done."
