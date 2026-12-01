<#
.SYNOPSIS
    FileMind Portable Package Builder (PowerShell)
    Creates a self-contained portable directory for USB distribution

.DESCRIPTION
    Builds the release binary, creates portable.flag, data directory structure,
    default config.toml, fetches default model, and packages everything.

.PARAMETER BuildMode
    Build mode: "release" or "debug" (default: "release")

.PARAMETER OutputDir
    Output directory (default: .\filemind-portable)

.EXAMPLE
    .\scripts\package_portable.ps1

.EXAMPLE
    .\scripts\package_portable.ps1 -BuildMode debug -OutputDir "C:\Dist\filemind-portable"
#>

param(
    [ValidateSet("release", "debug")]
    [string]$BuildMode = "release",

    [string]$OutputDir = ".\filemind-portable"
)

$ProjectRoot = Split-Path -Parent (Split-Path -Parent $MyInvocation.MyCommand.Definition)

function Write-Info { param([string]$msg) Write-Host "[INFO] $msg" -ForegroundColor Green }
function Write-Warn { param([string]$msg) Write-Host "[WARN] $msg" -ForegroundColor Yellow }
function Write-Error { param([string]$msg) Write-Host "[ERROR] $msg" -ForegroundColor Red; exit 1 }

Write-Host "=========================================="
Write-Host "  FileMind Portable Package Builder"
Write-Host "  Mode: $BuildMode"
Write-Host "  Output: $OutputDir"
Write-Host "=========================================="

Set-Location $ProjectRoot

# Build release binary
Write-Info "Building $BuildMode binary..."
if ($BuildMode -eq "release") {
    cargo build --release -p filemind
} else {
    cargo build -p filemind
}

# Determine binary name and path
$BinaryName = "filemind.exe"
if ($BuildMode -eq "release") {
    $BinaryPath = "target\release\$BinaryName"
} else {
    $BinaryPath = "target\debug\$BinaryName"
}

if (-not (Test-Path $BinaryPath)) {
    Write-Error "Binary not found at $BinaryPath"
}

# Clean and create output directory
if (Test-Path $OutputDir) {
    Remove-Item -Recurse -Force $OutputDir
}
New-Item -ItemType Directory -Path $OutputDir | Out-Null

# Copy binary
Write-Info "Copying binary..."
Copy-Item $BinaryPath -Destination $OutputDir

# Create portable.flag
Write-Info "Creating portable.flag..."
New-Item -ItemType File -Path (Join-Path $OutputDir "portable.flag") | Out-Null

# Create data directory structure
Write-Info "Creating data directory structure..."
New-Item -ItemType Directory -Path (Join-Path $OutputDir "data\models") | Out-Null
New-Item -ItemType Directory -Path (Join-Path $OutputDir "data\logs") | Out-Null

# Create default config.toml
Write-Info "Creating default config.toml..."
$ConfigPath = Join-Path $OutputDir "data\config.toml"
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

# Fetch default model if script exists
$FetchScript = "scripts\fetch_default_model.ps1"
if (Test-Path $FetchScript) {
    Write-Info "Fetching default model..."
    & $FetchScript -DataDir (Join-Path $OutputDir "data")
} else {
    Write-Warn "Model fetch script not found. Model will be downloaded on first run."
}

# Copy Tauri bundle assets if available
$BundleDir = "src-tauri\target\release\bundle"
if (Test-Path $BundleDir) {
    Write-Info "Copying Tauri bundle assets..."
    Copy-Item -Recurse $BundleDir\* -Destination $OutputDir -Force -ErrorAction SilentlyContinue
}

# Create README for portable users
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
VERSION: $Version
BUILD DATE: $BuildDate
"@
$ReadmeContent | Out-File -FilePath $ReadmePath -Encoding utf8

# Calculate bundle size
$BundleSize = (Get-ChildItem -Recurse $OutputDir | Measure-Object -Property Length -Sum).Sum
$BundleSizeMB = [math]::Round($BundleSize / 1MB, 1)
Write-Info "Bundle size: ${BundleSizeMB} MB"

# Verify structure
Write-Info "Verifying portable structure..."
Get-ChildItem -Recurse $OutputDir | Select-Object -First 20 FullName

Write-Host ""
Write-Host "=========================================="
Write-Host "  ✅ Portable package created!"
Write-Host "  Location: $OutputDir"
Write-Host "  Size: ${BundleSizeMB} MB"
Write-Host "=========================================="
Write-Host ""
Write-Host "To test: cd $OutputDir ; .\filemind.exe"
Write-Host "To distribute: Compress-Archive -Path $OutputDir -DestinationPath filemind-portable.zip"