#!/usr/bin/env bash
# FileMind Portable Build Verification
# Validates that ./dist/FileMind-Portable/ meets the portable build requirements.
#
# Usage: ./scripts/verify_portable_build.sh [--portable-dir ./dist/FileMind-Portable]

set -euo pipefail

PORTABLE_DIR="./dist/FileMind-Portable"

while [[ $# -gt 0 ]]; do
    case "$1" in
        --portable-dir) PORTABLE_DIR="$2"; shift 2 ;;
        -h|--help)
            echo "Usage: $0 [--portable-dir ./dist/FileMind-Portable]"
            exit 0 ;;
        *) echo "Unknown argument: $1" >&2; exit 2 ;;
    esac
done

PORTABLE_DIR="$(cd "${PORTABLE_DIR}" 2>/dev/null && pwd || echo "${PORTABLE_DIR}")"

RED='\033[0;31m'; GREEN='\033[0;32m'; YELLOW='\033[1;33m'; CYAN='\033[0;36m'; NC='\033[0m'
log_info()  { echo -e "${GREEN}[INFO]${NC} $*"; }
log_warn()  { echo -e "${YELLOW}[WARN]${NC} $*"; }
log_error() { echo -e "${RED}[ERROR]${NC} $*"; }
log_pass()  { echo -e "${CYAN}[PASS]${NC} $*"; }
log_fail()  { echo -e "${RED}[FAIL]${NC} $*"; }

ERROR_COUNT=0
WARN_COUNT=0

assert_pass() { log_pass "$1"; }
assert_fail() { log_fail "$1"; ERROR_COUNT=$((ERROR_COUNT + 1)); }
assert_warn() { log_warn "$1"; WARN_COUNT=$((WARN_COUNT + 1)); }

echo "=========================================="
echo "  FileMind Portable Build Verification"
echo "  Target: ${PORTABLE_DIR}"
echo "=========================================="

# Check 1: directory exists
if [[ ! -d "${PORTABLE_DIR}" ]]; then
    assert_fail "Portable directory not found: ${PORTABLE_DIR}"
    exit 1
fi
assert_pass "Portable directory exists: ${PORTABLE_DIR}"

# Check 2: binary exists
case "$(uname -s)" in
    MINGW*|MSYS*|CYGWIN*|Windows_NT) BINARY="filemind.exe" ;;
    *) BINARY="filemind" ;;
esac
BINARY_PATH="${PORTABLE_DIR}/${BINARY}"
if [[ ! -f "${BINARY_PATH}" ]]; then
    assert_fail "Binary not found: ${BINARY_PATH}"
    exit 1
fi
assert_pass "Binary found: ${BINARY}"

# Check 3: onnxruntime shared library present
DLL_PATH="${PORTABLE_DIR}/onnxruntime.dll"
if [[ ! -f "${DLL_PATH}" ]]; then
    assert_fail "onnxruntime.dll not found: ${DLL_PATH}"
else
    DLL_SIZE=$(stat -c%s "${DLL_PATH}")
    assert_pass "onnxruntime.dll present ($((DLL_SIZE / 1000000)).$(( (DLL_SIZE % 1000000) / 100000 )) MB)"
fi

# Check 4: portable.flag present
FLAG_PATH="${PORTABLE_DIR}/portable.flag"
if [[ ! -f "${FLAG_PATH}" ]]; then
    assert_fail "portable.flag not found: ${FLAG_PATH}"
else
    assert_pass "portable.flag present"
fi

# Check 5: ZERO .py files inside the portable bundle
PY_FILES=$(find "${PORTABLE_DIR}" -type f -name '*.py' 2>/dev/null || true)
if [[ -n "${PY_FILES}" ]]; then
    while IFS= read -r f; do
        assert_fail "Dev-only .py file shipped in bundle: ${f}"
    done <<<"${PY_FILES}"
else
    assert_pass "No .py files in portable bundle"
fi

# Check 6: models + manifest, SHA-256 matches manifest.json for every model
MODELS_DIR="${PORTABLE_DIR}/data/models"
MANIFEST="${MODELS_DIR}/manifest.json"
if [[ ! -f "${MANIFEST}" ]]; then
    assert_fail "manifest.json not found: ${MANIFEST}"
else
    assert_pass "manifest.json present"
    if ! python3 - "${MANIFEST}" "${MODELS_DIR}" <<'PY'
import json, sys, hashlib
from pathlib import Path

manifest_path, models_dir = Path(sys.argv[1]), Path(sys.argv[2])
errors = []
with manifest_path.open("r", encoding="utf-8") as f:
    manifest = json.load(f)

profiles = manifest.get("profiles", {})
if not profiles:
    print("[WARN] manifest.json has no profiles", file=sys.stderr)

for name, prof in profiles.items():
    for finfo in prof.get("files", []):
        filename = finfo["filename"]
        expected = finfo.get("sha256", "")
        dest = models_dir / name / filename
        if not dest.is_file():
            print(f"[FAIL] Model file missing: {dest}", file=sys.stderr)
            errors.append(filename)
            continue
        actual = hashlib.sha256(dest.read_bytes()).hexdigest()
        if actual.lower() != expected.lower():
            print(f"[FAIL] SHA-256 mismatch for {filename}!", file=sys.stderr)
            print(f"       Expected: {expected}", file=sys.stderr)
            print(f"       Actual:   {actual}", file=sys.stderr)
            errors.append(filename)
        else:
            mb = round(dest.stat().st_size / 1_000_000, 2)
            print(f"[PASS] Hash OK: {filename} ({mb} MB)")

if errors:
    print(f"[FAIL] {len(errors)} model hash/file issue(s)", file=sys.stderr)
    sys.exit(1)
PY
    then
        ERROR_COUNT=$((ERROR_COUNT + 1))
    fi
    echo "(model hash check completed above)"
fi

# Check 7: bundle size <= 200 MB
BUNDLE_SIZE=$(du -sb "${PORTABLE_DIR}" 2>/dev/null | cut -f1 || find "${PORTABLE_DIR}" -type f -exec stat -c%s {} + | awk '{s+=$1} END{print s}')
if [[ -z "${BUNDLE_SIZE}" || "${BUNDLE_SIZE}" == "0" ]]; then
    BUNDLE_SIZE=$(find "${PORTABLE_DIR}" -type f -exec stat -c%s {} + | awk '{s+=$1} END{print s+0}')
fi
BUNDLE_MB=$(awk -v b="${BUNDLE_SIZE}" 'BEGIN {printf "%.2f", b / 1000000}')
log_info "Bundle size: ${BUNDLE_MB} MB"
OVER_BUDGET=$(awk -v m="${BUNDLE_MB}" 'BEGIN {print (m > 200) ? 1 : 0}')
if [[ "${OVER_BUDGET}" -eq 1 ]]; then
    assert_fail "Bundle size ${BUNDLE_MB} MB exceeds 200 MB budget"
else
    assert_pass "Bundle size ${BUNDLE_MB} MB is within 200 MB budget"
fi

# Check 8: config.toml present
CONFIG_PATH="${PORTABLE_DIR}/data/config.toml"
if [[ ! -f "${CONFIG_PATH}" ]]; then
    assert_warn "config.toml not found (optional)"
else
    assert_pass "config.toml present"
fi

# Check 9: headless smoke test - binary runs --help
log_info "Running headless smoke test (${BINARY} --help)..."
TMP_DIR="$(mktemp -d)"
OUT="${TMP_DIR}/filemind_verify_out.txt"
ERR="${TMP_DIR}/filemind_verify_err.txt"
if (cd "${PORTABLE_DIR}" && ./"${BINARY}" --help >"${OUT}" 2>"${ERR}"); then
    assert_pass "Binary runs headless (--help exit code 0)"
else
    RC=$?
    ERR_TEXT=$(cat "${ERR}" 2>/dev/null || true)
    assert_warn "Binary returned exit code ${RC}: ${ERR_TEXT}"
fi
rm -rf "${TMP_DIR}"

# Summary
echo ""
echo "=========================================="
echo "  Verification Summary"
echo "=========================================="
echo "Errors:   ${ERROR_COUNT}"
echo "Warnings: ${WARN_COUNT}"

if [[ ${ERROR_COUNT} -gt 0 ]]; then
    echo ""
    log_fail "VERIFICATION FAILED: ${ERROR_COUNT} error(s)"
    exit 1
else
    echo ""
    log_pass "VERIFICATION PASSED"
    exit 0
fi
