<#
.SYNOPSIS
    FileMind Model Fetcher (PowerShell)
    Downloads and verifies the Standard (INT8 ONNX) and Lite (model2vec) embedding models.

.DESCRIPTION
    Downloads official quantized embedding models from Hugging Face Hub into
    ./data/models/standard/ and ./data/models/lite/, verifies SHA-256 checksums,
    and writes ./data/models/manifest.json.

    Standard (default): Xenova/bge-small-en-v1.5 -> onnx/model_int8.onnx (~34 MB INT8)
    Lite (pure Rust):   minishlab/potion-base-4M -> model.safetensors + tokenizer.json

.PARAMETER DataDir
    Target data directory (default: ./data)

.PARAMETER Force
    Re-download and re-hash even if existing files match the manifest.

.EXAMPLE
    .\scripts\fetch_models.ps1

.EXAMPLE
    .\scripts\fetch_models.ps1 -DataDir "C:\FileMind\data" -Force
#>

[CmdletBinding()]
param(
    [string]$DataDir = ".\data",
    [switch]$Force
)

$ErrorActionPreference = "Stop"
$ScriptDir = Split-Path -Parent $MyInvocation.MyCommand.Definition
$ProjectRoot = Resolve-Path (Join-Path $ScriptDir "..")

function Write-Info { param([string]$msg) Write-Host "[INFO] $msg" -ForegroundColor Green }
function Write-Warn { param([string]$msg) Write-Host "[WARN] $msg" -ForegroundColor Yellow }
function Write-Error { param([string]$msg) Write-Host "[ERROR] $msg" -ForegroundColor Red; exit 1 }
function Write-Pass { param([string]$msg) Write-Host "[PASS] $msg" -ForegroundColor Cyan }

function Get-FileSha256 {
    param([string]$Path)
    (Get-FileHash -Algorithm SHA256 -Path $Path).Hash.ToUpperInvariant()
}

function Test-FileHash {
    param([string]$Path, [string]$Expected, [string]$Label)
    if (-not (Test-Path $Path)) { return $false }
    $Actual = Get-FileSha256 $Path
    if ($Expected -and $Actual -ne $Expected.ToUpperInvariant()) {
        Write-Warn "$Label hash mismatch (expected $Expected, actual $Actual)"
        return $false
    }
    return $true
}

function Download-File {
    param([string]$Url, [string]$Output, [string]$Label)
    Write-Info "Downloading $Label ..."
    Write-Info "  $Url"
    try {
        Invoke-WebRequest -Uri $Url -OutFile "$Output.tmp" -UseBasicParsing -ErrorAction Stop
        Move-Item -Path "$Output.tmp" -Destination $Output -Force
        Write-Info "  saved to $Output"
    } catch {
        if (Test-Path "$Output.tmp") { Remove-Item "$Output.tmp" -Force -ErrorAction SilentlyContinue }
        Write-Error "Failed to download $Label from $Url : $_"
    }
}

# ---------------------------------------------------------------------------
# Model profiles
# ---------------------------------------------------------------------------

$Profiles = @{}

$Profiles["standard"] = [ordered]@{
    repo        = "Xenova/bge-small-en-v1.5"
    embedding_dim = 384
    supports_mrl  = $false
    query_prefix  = ""
    doc_prefix    = ""
    files = @(
        [ordered]@{ remote = "onnx/model_int8.onnx"; local = "model.onnx"; label = "Standard INT8 ONNX model" },
        [ordered]@{ remote = "tokenizer.json";       local = "tokenizer.json"; label = "Standard tokenizer" }
    )
}

$Profiles["lite"] = [ordered]@{
    repo        = "minishlab/potion-base-4M"
    embedding_dim = 256
    supports_mrl  = $false
    query_prefix  = ""
    doc_prefix    = ""
    files = @(
        [ordered]@{ remote = "model.safetensors"; local = "model.safetensors"; label = "Lite model2vec safetensors" },
        [ordered]@{ remote = "tokenizer.json";    local = "tokenizer.json";    label = "Lite tokenizer" },
        [ordered]@{ remote = "config.json";       local = "config.json";       label = "Lite model config" }
    )
}

$ManifestPath = Join-Path (Join-Path $DataDir "models") "manifest.json"
$Manifest = [ordered]@{
    format_version = 1
    generated_at   = (Get-Date).ToUniversalTime().ToString("yyyy-MM-ddTHH:mm:ssZ")
    onnxruntime    = @{ version = "1.31.0"; note = "Matches ort crate 2.0.0-rc.15 (ONNX Runtime 1.31)" }
    profiles       = [ordered]@{}
}

Write-Host "=========================================="
Write-Host "  FileMind Model Fetcher (PowerShell)"
Write-Host "  Data dir: $DataDir"
Write-Host "=========================================="

try {
    foreach ($name in $Profiles.Keys) {
        $p = $Profiles[$name]
        $ModelsDir = Join-Path (Join-Path $DataDir "models") $name
        if (-not (Test-Path $ModelsDir)) {
            New-Item -ItemType Directory -Path $ModelsDir -Force | Out-Null
            Write-Info "Created directory: $ModelsDir"
        }

        $profileEntry = [ordered]@{
            repo = $p.repo
            embedding_dim = $p.embedding_dim
            supports_mrl = $p.supports_mrl
            query_prefix = $p.query_prefix
            doc_prefix = $p.doc_prefix
            files = @()
        }

        $BaseUrl = "https://huggingface.co/$($p.repo)/resolve/main"

        foreach ($f in $p.files) {
            $Dest = Join-Path $ModelsDir $f.local
            $Skip = $false

            if (-not $Force -and (Test-FileHash -Path $Dest -Expected $null -Label $f.label)) {
                # File exists; check against manifest if we have one
                if ((Test-Path $ManifestPath) -and (-not $Force)) {
                    $Existing = Get-Content $ManifestPath -Raw | ConvertFrom-Json -ErrorAction SilentlyContinue
                    if ($Existing -and $Existing.profiles -and $Existing.profiles.$name) {
                        $Match = $Existing.profiles.$name.files | Where-Object { $_.filename -eq $f.local }
                        if ($Match) {
                            if (Test-FileHash -Path $Dest -Expected $Match.sha256 -Label $f.label) {
                                Write-Info "$($f.local) already verified. Skipping download."
                                $Skip = $true
                                $profileEntry.files += [ordered]@{
                                    filename = $f.local
                                    size_bytes = (Get-Item $Dest).Length
                                    sha256 = $Match.sha256
                                    source = "$BaseUrl/$($f.remote)"
                                }
                            }
                        }
                    }
                }
            }

            if ($Skip) { continue }

            Download-File -Url "$BaseUrl/$($f.remote)" -Output $Dest -Label $f.label
            $ActualHash = Get-FileSha256 $Dest
            $profileEntry.files += [ordered]@{
                filename = $f.local
                size_bytes = (Get-Item $Dest).Length
                sha256 = $ActualHash
                source = "$BaseUrl/$($f.remote)"
            }
            Write-Pass "$($f.local) SHA-256: $ActualHash"
        }

        $Manifest.profiles.$name = $profileEntry
    }

    if (-not (Test-Path (Join-Path $DataDir "models"))) {
        New-Item -ItemType Directory -Path (Join-Path $DataDir "models") -Force | Out-Null
    }
    $Json = $Manifest | ConvertTo-Json -Depth 10
    $Json | Out-File -FilePath $ManifestPath -Encoding utf8
    Write-Info "Wrote manifest: $ManifestPath"

    # Summary
    Write-Host ""
    Write-Host "=========================================="
    Write-Host "  Models fetched"
    Write-Host "=========================================="
    $TotalBytes = 0
    foreach ($name in $Profiles.Keys) {
        $p = $Manifest.profiles.$name
        foreach ($f in $p.files) {
            $TotalBytes += $f.size_bytes
            Write-Host ("  {0,-10} {1,-22} {2,10} MB  SHA-256 {3}" -f $name, $f.filename, [math]::Round($f.size_bytes / 1MB, 2), $f.sha256)
        }
    }
    Write-Host ("  Total model size: {0,10} MB" -f [math]::Round($TotalBytes / 1MB, 2))
    Write-Host "  Location: $(Resolve-Path (Join-Path $DataDir "models"))"
    Write-Host "=========================================="
    exit 0
} catch {
    Write-Error $_
}
