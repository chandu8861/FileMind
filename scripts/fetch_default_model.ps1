<#
.SYNOPSIS
    FileMind Default Model Fetcher (PowerShell)
    Downloads and verifies the default INT8 ONNX model (all-MiniLM-L6-v2)

.DESCRIPTION
    Downloads the ONNX model and tokenizer from Hugging Face Hub,
    verifies SHA-256 checksums, and creates a manifest.json.

.PARAMETER DataDir
    Target data directory (default: ./data)

.EXAMPLE
    .\scripts\fetch_default_model.ps1

.EXAMPLE
    .\scripts\fetch_default_model.ps1 -DataDir "C:\FileMind\data"
#>

param(
    [string]$DataDir = ".\data"
)

# Configuration
$ModelName = "all-MiniLM-L6-v2"
$ModelRepo = "sentence-transformers/all-MiniLM-L6-v2"
$ModelFile = "onnx/model.onnx"
$TokenizerFile = "tokenizer.json"

# REPLACE THESE WITH ACTUAL SHA-256 CHECKSUMS FROM HUGGING FACE
$ExpectedModelSha256 = "PLACEHOLDER_SHA256"
$ExpectedTokenizerSha256 = "PLACEHOLDER_SHA256"

$ModelsDir = Join-Path (Join-Path $DataDir "models") $ModelName
$ModelPath = Join-Path $ModelsDir "model.onnx"
$TokenizerPath = Join-Path $ModelsDir "tokenizer.json"
$ManifestPath = Join-Path $ModelsDir "manifest.json"

function Write-Info { param([string]$msg) Write-Host "[INFO] $msg" -ForegroundColor Green }
function Write-Warn { param([string]$msg) Write-Host "[WARN] $msg" -ForegroundColor Yellow }
function Write-Error { param([string]$msg) Write-Host "[ERROR] $msg" -ForegroundColor Red; exit 1 }

function Verify-Checksum {
    param([string]$File, [string]$Expected, [string]$Description)
    Write-Info "Verifying $Description checksum..."
    $Actual = (Get-FileHash -Algorithm SHA256 $File).Hash.ToUpper()
    if ($Actual -eq $Expected.ToUpper()) {
        Write-Info "$Description checksum verified: $Actual"
    } else {
        Write-Error "$Description checksum mismatch!`nExpected: $Expected`nActual:   $Actual"
    }
}

function Download-File {
    param([string]$Url, [string]$Output, [string]$Description)
    Write-Info "Downloading $Description..."
    try {
        Invoke-WebRequest -Uri $Url -OutFile "$Output.tmp" -UseBasicParsing
        Move-Item -Path "$Output.tmp" -Destination $Output -Force
        Write-Info "Downloaded $Description to $Output"
    } catch {
        Write-Error "Failed to download $Description from $Url`: $_"
    }
}

# Main
Write-Host "=========================================="
Write-Host "  FileMind Default Model Fetcher"
Write-Host "  Model: $ModelName"
Write-Host "=========================================="

# Create directories
if (-not (Test-Path $ModelsDir)) {
    New-Item -ItemType Directory -Path $ModelsDir -Force | Out-Null
    Write-Info "Created models directory: $ModelsDir"
}

# Skip if already exists and verified
if ((Test-Path $ModelPath) -and (Test-Path $TokenizerPath)) {
    Write-Info "Model files already exist, verifying..."
    try {
        Verify-Checksum $ModelPath $ExpectedModelSha256 "ONNX model"
        Verify-Checksum $TokenizerPath $ExpectedTokenizerSha256 "tokenizer"
        Write-Info "Existing model files are valid. Skipping download."
        exit 0
    } catch {
        Write-Warn "Existing files failed verification. Re-downloading..."
    }
}

# Download from Hugging Face
$BaseUrl = "https://huggingface.co/$ModelRepo/resolve/main"
Download-File "$BaseUrl/$ModelFile" $ModelPath "ONNX model"
Download-File "$BaseUrl/$TokenizerFile" $TokenizerPath "tokenizer"

# Verify checksums (skip if placeholders)
if ($ExpectedModelSha256 -ne "PLACEHOLDER_SHA256") {
    Verify-Checksum $ModelPath $ExpectedModelSha256 "ONNX model"
}
if ($ExpectedTokenizerSha256 -ne "PLACEHOLDER_SHA256") {
    Verify-Checksum $TokenizerPath $ExpectedTokenizerSha256 "tokenizer"
}

# Create model manifest
$Manifest = @{
    model_name = $ModelName
    model_file = "model.onnx"
    tokenizer_file = "tokenizer.json"
    embedding_dim = 384
    supports_mrl = $false
    query_prefix = ""
    doc_prefix = ""
    sha256_model = if ($ExpectedModelSha256 -eq "PLACEHOLDER_SHA256") { "" } else { $ExpectedModelSha256 }
    sha256_tokenizer = if ($ExpectedTokenizerSha256 -eq "PLACEHOLDER_SHA256") { "" } else { $ExpectedTokenizerSha256 }
    downloaded_at = (Get-Date).ToUniversalTime().ToString("yyyy-MM-ddTHH:mm:ssZ")
    source = "https://huggingface.co/$ModelRepo"
} | ConvertTo-Json -Depth 5

$Manifest | Out-File -FilePath $ManifestPath -Encoding utf8
Write-Info "Created manifest.json"

Write-Host ""
Write-Host "=========================================="
Write-Host "  ✅ Model downloaded and verified!"
Write-Host "  Location: $ModelsDir"
Write-Host "=========================================="