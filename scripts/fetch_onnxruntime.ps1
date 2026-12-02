<#
.SYNOPSIS
    FileMind ONNX Runtime Fetcher (PowerShell)
    Downloads the official onnxruntime release matching the repo's ort crate version
    (ort 2.0.0-rc.15 <-> ONNX Runtime 1.31.0), verifies SHA-256, and extracts the
    shared library into ./data/runtime/.

.DESCRIPTION
    The ort crate uses load-dynamic, so FileMind ships the onnxruntime shared
    library next to the binary and loads it at runtime via ort::init_from().
    This script downloads the pinned ONNX Runtime 1.31.0 wheel from PyPI
    (GitHub releases are not a reliable source), verifies its SHA-256 against
    the PyPI metadata, extracts onnxruntime.dll (or .so/.dylib), and records
    the pinned hash in ./data/runtime/runtime.sha256.

    NOTE: GitHub (github.com/microsoft/onnxruntime) has been returning 404 for
    release assets since late November 2026. PyPI wheels remain available and
    are used instead. The wheel SHA-256 values below come from the PyPI JSON API.

.PARAMETER DataDir
    Target data directory (default: ./data)

.PARAMETER Force
    Re-download even if ./data/runtime/ already contains a verified library.

.EXAMPLE
    .\scripts\fetch_onnxruntime.ps1

.EXAMPLE
    .\scripts\fetch_onnxruntime.ps1 -Force
#>

[CmdletBinding()]
param(
    [string]$DataDir = ".\data",
    [switch]$Force
)

$ErrorActionPreference = "Stop"
Add-Type -AssemblyName System.IO.Compression.FileSystem
$ScriptDir = Split-Path -Parent $MyInvocation.MyCommand.Definition

function Write-Info { param([string]$msg) Write-Host "[INFO] $msg" -ForegroundColor Green }
function Write-Warn { param([string]$msg) Write-Host "[WARN] $msg" -ForegroundColor Yellow }
function Write-Error { param([string]$msg) Write-Host "[ERROR] $msg" -ForegroundColor Red; exit 1 }
function Write-Pass { param([string]$msg) Write-Host "[PASS] $msg" -ForegroundColor Cyan }

# ---------------------------------------------------------------------------
# Pinned ONNX Runtime version, matched to the ort crate version in Cargo.toml.
# ort 2.0.0-rc.15 -> ONNX Runtime 1.31.0 (crates.io: "A safe Rust wrapper for
# ONNX Runtime 1.31").
# ---------------------------------------------------------------------------
$OrtCrateVersion = "2.0.0-rc.15"
$OnnxRuntimeVersion = "1.31.0"

$RuntimeDir = Join-Path (Resolve-Path $DataDir) "runtime"
$ManifestHashFile = Join-Path $RuntimeDir "runtime.sha256"

# Platform -> wheel file, PyPI sha256 of the wheel, internal library path(s)
$WheelInfo = @{
    win = @{
        url      = "https://files.pythonhosted.org/packages/37/de/6cab7e39917cc87728d2f00abe97c81fe86b29f9e1f758627864c28f0c21/onnxruntime-1.31.0-cp311-cp311-win_amd64.whl"
        sha256   = "317608967b03807ed4661113b08293fac02a1db6496a6863a07d9f19232936ad"
        libName  = "onnxruntime.dll"
        outName  = "onnxruntime.dll"
        internal = @("onnxruntime/capi/onnxruntime.dll")
    }
    linux = @{
        url      = "https://files.pythonhosted.org/packages/a6/72/6c57163b63b5343853d7f0619c4f424a6e53ee762d7263667ff004bfede1/onnxruntime-1.31.0-cp311-cp311-manylinux_2_28_x86_64.whl"
        sha256   = "d4092b78fc5bab77ce6522393098cdb2535423045ecdcff15cc0d022162d6b66"
        libName  = "libonnxruntime.so.1.31.0"
        outName  = "libonnxruntime.so.1"
        internal = @("onnxruntime/capi/libonnxruntime.so.1.31.0",
                     "onnxruntime/capi/libonnxruntime.so.1",
                     "onnxruntime/runtime/libonnxruntime.so.1.31.0")
    }
    osx = @{
        url      = "https://files.pythonhosted.org/packages/a7/e7/61b2768393646bd12e31eeb71958193f4e02c98c4980cf9289d19bbb4a8f/onnxruntime-1.31.0-cp311-cp311-macosx_14_0_arm64.whl"
        sha256   = "cbf1a7f6470ddfe9dbc781966af8ce4a10e1858d75a93f93cc6b9367c9587870"
        libName  = "libonnxruntime.1.31.0.dylib"
        outName  = "libonnxruntime.1.dylib"
        internal = @("onnxruntime/capi/libonnxruntime.1.31.0.dylib",
                     "onnxruntime/capi/libonnxruntime.1.dylib")
    }
}

$IsWindows = $env:OS -eq "Windows_NT"
$IsLinux = (-not $IsWindows) -and (Test-Path "/proc/version")
$IsMacOS = (-not $IsWindows) -and (-not $IsLinux)

if ($IsWindows) { $Platform = "win" }
elseif ($IsLinux) { $Platform = "linux" }
elseif ($IsMacOS) { $Platform = "osx" }
else { Write-Error "Unsupported platform" }

$wheel = $WheelInfo[$Platform]
Write-Host "=========================================="
Write-Host "  FileMind ONNX Runtime Fetcher (PowerShell)"
Write-Host "  ort crate version : $OrtCrateVersion"
Write-Host "  ONNX Runtime      : $OnnxRuntimeVersion"
Write-Host "  Platform          : $Platform"
Write-Host "  Output dir        : $RuntimeDir"
Write-Host "=========================================="

if (-not (Test-Path $RuntimeDir)) {
    New-Item -ItemType Directory -Path $RuntimeDir -Force | Out-Null
}

$WheelPath = Join-Path $RuntimeDir "onnxruntime-$OnnxRuntimeVersion-$Platform.zip"
$LibOut = Join-Path $RuntimeDir $wheel.outName

# Skip if already present and verified
if (-not $Force -and (Test-Path $LibOut)) {
    if (Test-Path $ManifestHashFile) {
        $Recorded = (Get-Content $ManifestHashFile -Raw).Trim()
        $Actual = (Get-FileHash -Algorithm SHA256 $LibOut).Hash.ToUpperInvariant()
        if ($Recorded -eq $Actual) {
            Write-Pass "Runtime library already verified: $LibOut ($Actual)"
            exit 0
        }
        Write-Warn "Recorded runtime hash does not match existing file. Re-downloading."
    }
}

# Download wheel
Write-Info "Downloading ONNX Runtime $OnnxRuntimeVersion wheel ($Platform)..."
Write-Info "  $($wheel.url)"
try {
    Invoke-WebRequest -Uri $wheel.url -OutFile "$WheelPath.tmp" -UseBasicParsing -ErrorAction Stop
    Move-Item -Path "$WheelPath.tmp" -Destination $WheelPath -Force
} catch {
    if (Test-Path "$WheelPath.tmp") { Remove-Item "$WheelPath.tmp" -Force -ErrorAction SilentlyContinue }
    Write-Error "Failed to download ONNX Runtime wheel: $_"
}

# Verify wheel SHA-256
$WheelHash = (Get-FileHash -Algorithm SHA256 $WheelPath).Hash.ToUpperInvariant()
if ($WheelHash -ne $wheel.sha256.ToUpperInvariant()) {
    Remove-Item $WheelPath -Force -ErrorAction SilentlyContinue
    Write-Error "ONNX Runtime wheel SHA-256 mismatch!`nExpected: $($wheel.sha256)`nActual:   $WheelHash"
}
Write-Pass "Wheel SHA-256 verified: $WheelHash"

# Extract the shared library from the wheel (zip archive) - single entry only
$Found = $false
$zip = [System.IO.Compression.ZipFile]::OpenRead($WheelPath)
try {
    foreach ($internal in $wheel.internal) {
        $entry = $zip.Entries | Where-Object { $_.FullName -eq $internal }
        if ($entry) {
            $source = $entry.Open()
            try {
                $dest = [System.IO.File]::Create($LibOut)
                try { $source.CopyTo($dest) } finally { $dest.Dispose() }
            } finally { $source.Dispose() }
            $Found = $true
            Write-Info "Extracted $internal from wheel"
            break
        }
    }
} finally {
    $zip.Dispose()
}

if (-not $Found) {
    Remove-Item $WheelPath -Force -ErrorAction SilentlyContinue
    Write-Error "Could not find $($wheel.libName) inside the ONNX Runtime wheel"
}

# Record hash of the extracted library
$LibHash = (Get-FileHash -Algorithm SHA256 $LibOut).Hash.ToUpperInvariant()
$LibHash | Out-File -FilePath $ManifestHashFile -Encoding utf8

# Cleanup wheel archive (we only need the shared library)
Remove-Item $WheelPath -Force -ErrorAction SilentlyContinue

Write-Pass "Extracted $($wheel.libName) to $LibOut"
Write-Pass "Runtime library SHA-256: $LibHash (recorded in $ManifestHashFile)"

Write-Host ""
Write-Host "=========================================="
Write-Host "  ONNX Runtime ready"
Write-Host "=========================================="
exit 0
