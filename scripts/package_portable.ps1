<#
.SYNOPSIS
    FileMind Portable Package Builder (PowerShell)
    Assembles ./dist/FileMind-Portable/ for USB distribution.

.DESCRIPTION
    Builds the release binary, fetches the ONNX Runtime shared library and the
    Standard + Lite embedding models, and assembles:

        ./dist/FileMind-Portable/
            filemind.exe
            onnxruntime.dll
            portable.flag
            data/
                config.toml
                models/
                    manifest.json
                    standard/
                        model.onnx
                        tokenizer.json
                    lite/
                        model.safetensors
                        tokenizer.json
                logs/
                (db created at runtime)

    Requires: scripts/fetch_models.ps1 and scripts/fetch_onnxruntime.ps1.

.PARAMETER BuildMode
    Build mode: "release" or "debug" (default: "release")

.PARAMETER OutputDir
    Output directory (default: .\dist\FileMind-Portable)

.EXAMPLE
    .\scripts\package_portable.ps1

.EXAMPLE
    .\scripts\package_portable.ps1 -BuildMode debug -OutputDir "C:\Dist\FileMind-Portable"
#>

[CmdletBinding()]
param(
    [ValidateSet("release", "debug")]
    [string]$BuildMode = "release",

    [string]$OutputDir = ".\dist\FileMind-Portable"
)

$ErrorActionPreference = "Stop"
$ScriptDir = Split-Path -Parent $MyInvocation.MyCommand.Definition
$ProjectRoot = Resolve-Path (Join-Path $ScriptDir "..")
$DataDir = Join-Path $OutputDir "data"

$BinaryName = "filemind.exe"
$BinaryPath = if ($BuildMode -eq "release") {
    "target\release\$BinaryName"
} else {
    "target\debug\$BinaryName"
}

function Write-Info { param([string]$msg) Write-Host "[INFO] $msg" -ForegroundColor Green }
function Write-Warn { param([string]$msg) Write-Host "[WARN] $msg" -ForegroundColor Yellow }
function Write-Error { param([string]$msg) Write-Host "[ERROR] $msg" -ForegroundColor Red; exit 1 }
function Write-Pass { param([string]$msg) Write-Host "[PASS] $msg" -ForegroundColor Cyan }

$IsWindows = $env:OS -eq "Windows_NT"

function Copy-Directory {
    param([string]$Source, [string]$Destination)
    if (-not (Test-Path $Source)) { return }
    if (-not (Test-Path $Destination)) { [System.IO.Directory]::CreateDirectory($Destination) | Out-Null }
    $files = [System.IO.Directory]::GetFiles($Source, "*", [System.IO.SearchOption]::AllDirectories)
    foreach ($f in $files) {
        $rel = $f.Substring($Source.Length).TrimStart('\','/')
        $dest = Join-Path $Destination $rel
        $destDir = Split-Path $dest -Parent
        if (-not (Test-Path $destDir)) { [System.IO.Directory]::CreateDirectory($destDir) | Out-Null }
        [System.IO.File]::Copy($f, $dest, $true)
    }
}

Write-Host "=========================================="
Write-Host "  FileMind Portable Package Builder"
Write-Host "  Mode:       $BuildMode"
Write-Host "  Output:     $OutputDir"
Write-Host "  Project:    $ProjectRoot"
Write-Host "=========================================="

Set-Location $ProjectRoot

try {
    # ---------------------------------------------------------------------------
    # 1. Build the binary (only if not already built)
    # ---------------------------------------------------------------------------
    if (-not (Test-Path $BinaryPath)) {
        Write-Info "Building $BuildMode binary (cargo -p filemind)..."
        if ($BuildMode -eq "release") {
            cargo build --release -p filemind
        } else {
            cargo build -p filemind
        }
    } else {
        Write-Info "Binary already exists at $BinaryPath, skipping cargo build"
    }

    if (-not (Test-Path $BinaryPath)) {
        Write-Error "Binary not found at $BinaryPath"
    }

# ---------------------------------------------------------------------------
# 3. Assemble output directory
# ---------------------------------------------------------------------------
if (Test-Path $OutputDir) {
    Remove-Item -Recurse -Force $OutputDir
}
New-Item -ItemType Directory -Path $OutputDir | Out-Null

# ---------------------------------------------------------------------------
# 2. Copy models + ONNX Runtime from local cache (./data/) into the output data dir
# ---------------------------------------------------------------------------
$CacheDataDir = Join-Path $ProjectRoot "data"
Write-Info "Copying embedding models from cache ($CacheDataDir) to output ($DataDir)..."
if (Test-Path (Join-Path $CacheDataDir "models")) {
    Copy-Directory (Join-Path $CacheDataDir "models") (Join-Path $DataDir "models")
} else {
    Write-Error "Model cache not found at $CacheDataDir\models"
}

Write-Info "Copying ONNX Runtime from cache..."
if (Test-Path (Join-Path $CacheDataDir "runtime")) {
    Copy-Directory (Join-Path $CacheDataDir "runtime") (Join-Path $DataDir "runtime")
} else {
    Write-Error "ONNX Runtime cache not found at $CacheDataDir\runtime"
}

Write-Info "Copying binary..."
[System.IO.File]::Copy($BinaryPath, (Join-Path $OutputDir $BinaryName), $true)

if ($IsWindows) {
    $RuntimeDllName = "onnxruntime.dll"
} else {
    $RuntimeDllName = "libonnxruntime.so.1"
}
$RuntimeDll = Join-Path (Join-Path $DataDir "runtime") $RuntimeDllName
if (Test-Path $RuntimeDll) {
    Write-Info "Copying onnxruntime shared library..."
    $DestDll = Join-Path $OutputDir "onnxruntime.dll"
    Write-Info "  Source: $RuntimeDll"
    Write-Info "  Dest:   $DestDll"
    try {
        [System.IO.File]::Copy($RuntimeDll, $DestDll, $true)
    } catch {
        Write-Error "Copy failed: $($_.Exception.Message)"
    }
} else {
    Write-Error "onnxruntime shared library not found at $RuntimeDll"
}

Write-Info "Creating portable.flag..."
New-Item -ItemType File -Path (Join-Path $OutputDir "portable.flag") | Out-Null

Write-Info "Verifying models and manifest (fetched into $DataDir/models)..."
$ModelsSrc = Join-Path $DataDir "models"
if (-not (Test-Path (Join-Path $ModelsSrc "manifest.json"))) {
    Write-Error "manifest.json not found in $ModelsSrc"
}
foreach ($profile in "standard", "lite") {
    $ProfDir = Join-Path $ModelsSrc $profile
    if (-not (Test-Path $ProfDir)) {
        Write-Error "Model profile directory missing: $ProfDir"
    }
}

# data/logs (created empty; DB at runtime)
New-Item -ItemType Directory -Path (Join-Path $DataDir "logs") | Out-Null

# ---------------------------------------------------------------------------
# 4. Default config.toml
# ---------------------------------------------------------------------------
Write-Info "Creating default config.toml..."
$ConfigPath = Join-Path $DataDir "config.toml"
$ConfigContent = @"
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
    "`$RECYCLE.BIN",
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
"@
$ConfigContent | Out-File -FilePath $ConfigPath -Encoding utf8

# ---------------------------------------------------------------------------
# 5. Portable README
# ---------------------------------------------------------------------------
Write-Info "Creating portable README..."
$ReadmePath = Join-Path $OutputDir "README_PORTABLE.txt"
$Version = (Select-String -Pattern '^version' Cargo.toml).Line.Split('"')[1]
$BuildDate = (Get-Date).ToUniversalTime().ToString("yyyy-MM-dd")
$ReadmeContent = @"
FileMind Portable Edition
=========================

This is a self-contained, portable version of FileMind.
All data lives in the ./data/ directory alongside this executable.

QUICK START:
1. Run filemind.exe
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
- Lite:    Fast, low RAM (minishlab/potion-base-4M model2vec, ~29 MB)
- Standard: Balanced (Xenova/bge-small-en-v1.5 INT8 ONNX, ~34 MB, default)

SETTINGS:
- Access via gear icon or Settings in sidebar
- Change model profile, enable OCR, configure exclusions

TROUBLESHOOTING:
- "ML Not Initialized": Click "Initialize ML" in header
- High memory: Switch to Lite profile in Settings
- Permission errors: Run from a writable location (not read-only USB)

LICENSE: MIT OR Apache-2.0
VERSION: $Version
BUILD DATE: $BuildDate
"@
$ReadmeContent | Out-File -FilePath $ReadmePath -Encoding utf8

# ---------------------------------------------------------------------------
# 6. Bundle size report
# ---------------------------------------------------------------------------
$BundleSize = (Get-ChildItem -Recurse $OutputDir -File | Measure-Object -Property Length -Sum).Sum
$BundleSizeMB = [math]::Round($BundleSize / 1MB, 1)

Write-Host ""
Write-Host "=========================================="
Write-Host "  Portable package created"
Write-Host "  Location: $OutputDir"
Write-Host "  Size: ${BundleSizeMB} MB (budget <= 200 MB)"
Write-Host "=========================================="
Get-ChildItem -Recurse $OutputDir | Select-Object -First 30 FullName

if ($BundleSizeMB -gt 200) {
    Write-Warn "Bundle size ${BundleSizeMB} MB exceeds the 200 MB portable budget"
}

Write-Host ""
Write-Host "Next: .\scripts\verify_portable_build.ps1 -PortableDir $OutputDir"
Write-Host "To test: cd $OutputDir ; .\filemind.exe"
} catch {
    Write-Error "Script failed at line $($_.InvocationInfo.ScriptLineNumber): $($_.Exception.Message)"
    Write-Error "Stack: $($_.ScriptStackTrace)"
    exit 1
}
