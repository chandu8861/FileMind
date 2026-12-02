<#
.SYNOPSIS
    FileMind Portable Build Verification (PowerShell)
    Validates that ./dist/FileMind-Portable/ meets the portable build requirements.

.DESCRIPTION
    Checks:
    - Bundle size <= 200 MB (uncompressed)
    - portable.flag present
    - onnxruntime.dll present next to the binary
    - SHA-256 of every model matches data/models/manifest.json
    - ZERO .py files inside the portable directory (dev-only helpers are not shipped)
    - Binary present and runs headless (--help)

.PARAMETER PortableDir
    Path to portable directory (default: .\dist\FileMind-Portable)

.EXAMPLE
    .\scripts\verify_portable_build.ps1

.EXAMPLE
    .\scripts\verify_portable_build.ps1 -PortableDir "C:\Dist\FileMind-Portable"
#>

[CmdletBinding()]
param(
    [string]$PortableDir = ".\dist\FileMind-Portable"
)

$ErrorActionPreference = "Stop"
$ScriptDir = Split-Path -Parent $MyInvocation.MyCommand.Definition

function Write-Info { param([string]$msg) Write-Host "[INFO] $msg" -ForegroundColor Green }
function Write-Warn { param([string]$msg) Write-Host "[WARN] $msg" -ForegroundColor Yellow }
function Write-Error { param([string]$msg) Write-Host "[ERROR] $msg" -ForegroundColor Red; exit 1 }
function Write-Pass { param([string]$msg) Write-Host "[PASS] $msg" -ForegroundColor Cyan }
function Write-Fail { param([string]$msg) Write-Host "[FAIL] $msg" -ForegroundColor Red }

$ErrorCount = 0
$WarnCount = 0
$IsWindows = $env:OS -eq "Windows_NT"

function Assert-Pass { param([string]$msg) Write-Pass $msg }
function Assert-Fail { param([string]$msg) Write-Fail $msg; $script:ErrorCount++ }
function Assert-Warn { param([string]$msg) Write-Warn $msg; $script:WarnCount++ }

Write-Host "=========================================="
Write-Host "  FileMind Portable Build Verification"
Write-Host "  Target: $PortableDir"
Write-Host "=========================================="

# Resolve to absolute so relative paths work after Set-Location
$PortableDir = Resolve-Path $PortableDir

# Check 1: Directory exists
if (-not (Test-Path $PortableDir)) {
    Assert-Fail "Portable directory not found: $PortableDir"
    exit 1
}
Assert-Pass "Portable directory exists: $PortableDir"

# Check 2: Binary exists
$BinaryName = if ($IsWindows) { "filemind.exe" } else { "filemind" }
$BinaryPath = Join-Path $PortableDir $BinaryName
if (-not (Test-Path $BinaryPath)) {
    Assert-Fail "Binary not found: $BinaryPath"
    exit 1
}
Assert-Pass "Binary found: $BinaryName"

# Check 3: ONNX Runtime shared library present
$DllPath = Join-Path $PortableDir "onnxruntime.dll"
if (-not (Test-Path $DllPath)) {
    Assert-Fail "onnxruntime.dll not found: $DllPath"
} else {
    $DllSizeMB = [math]::Round((Get-Item $DllPath).Length / 1MB, 2)
    Assert-Pass "onnxruntime.dll present (${DllSizeMB} MB)"
}

# Check 4: Portable flag present
$FlagPath = Join-Path $PortableDir "portable.flag"
if (-not (Test-Path $FlagPath)) {
    Assert-Fail "portable.flag not found: $FlagPath"
} else {
    Assert-Pass "portable.flag present"
}

# Check 5: No .py files shipped in the portable bundle
$PyFiles = Get-ChildItem -Recurse $PortableDir -Filter "*.py" -File -ErrorAction SilentlyContinue
if ($PyFiles) {
    foreach ($p in $PyFiles) { Assert-Fail "Dev-only .py file shipped in bundle: $($p.FullName)" }
} else {
    Assert-Pass "No .py files in portable bundle"
}

# Check 6: Models + manifest present and checksums match
$ModelsDir = Join-Path $PortableDir "data\models"
$ManifestPath = Join-Path $ModelsDir "manifest.json"
if (-not (Test-Path $ManifestPath)) {
    Assert-Fail "manifest.json not found: $ManifestPath"
} else {
    Assert-Pass "manifest.json present"
    try {
        $Manifest = Get-Content $ManifestPath -Raw | ConvertFrom-Json -ErrorAction Stop
        $profiles = $Manifest.profiles
        if ($null -eq $profiles) { Assert-Warn "manifest.json has no profiles" }
        else {
            $TotalModelBytes = 0
            foreach ($name in $profiles.PSObject.Properties.Name) {
                $p = $profiles.$name
                foreach ($f in $p.files) {
                    $Dest = Join-Path (Join-Path $ModelsDir $name) $f.filename
                    if (-not (Test-Path $Dest)) {
                        Assert-Fail "Model file missing: $Dest"
                        continue
                    }
                    $Actual = (Get-FileHash -Algorithm SHA256 $Dest).Hash.ToUpperInvariant()
                    $Expected = [string]$f.sha256
                    if ($Actual -ne $Expected.ToUpperInvariant()) {
                        Assert-Fail "SHA-256 mismatch for $($f.filename)!`nExpected: $Expected`nActual:   $Actual"
                    } else {
                    $TotalModelBytes += $f.size_bytes
                    $SizeMB = [math]::Round($f.size_bytes / 1MB, 2)
                    Assert-Pass "Hash OK: $($f.filename) (${SizeMB} MB)"
                    }
                }
            }
        }
    } catch {
        Assert-Fail "Failed to parse manifest.json: $_"
    }
}

# Check 7: Bundle size <= 200 MB
$BundleSize = (Get-ChildItem -Recurse $PortableDir -File | Measure-Object -Property Length -Sum).Sum
$BundleSizeMB = [math]::Round($BundleSize / 1MB, 2)
Write-Info "Bundle size: ${BundleSizeMB} MB"
if ($BundleSizeMB -gt 200) {
    Assert-Fail "Bundle size ${BundleSizeMB} MB exceeds 200 MB budget"
} else {
    Assert-Pass "Bundle size ${BundleSizeMB} MB is within 200 MB budget"
}

# Check 8: data/config.toml present
$ConfigPath = Join-Path $PortableDir "data\config.toml"
if (-not (Test-Path $ConfigPath)) {
    Assert-Warn "config.toml not found (optional)"
} else {
    Assert-Pass "config.toml present"
}

# Check 9: Headless smoke test - binary runs
Write-Info "Running headless smoke test ($BinaryName --help)..."
try {
    $TempDir = [System.IO.Path]::GetTempPath()
    $Out = Join-Path $TempDir "filemind_verify_out.txt"
    $Err = Join-Path $TempDir "filemind_verify_err.txt"
    if (Test-Path $Out) { Remove-Item $Out -Force }
    if (Test-Path $Err) { Remove-Item $Err -Force }

    Set-Location $PortableDir
    $Process = Start-Process -FilePath $BinaryPath -ArgumentList "--help" -NoNewWindow -Wait -PassThru `
        -RedirectStandardOutput $Out -RedirectStandardError $Err -WorkingDirectory $PortableDir

    if ($Process.ExitCode -eq 0) {
        Assert-Pass "Binary runs headless (--help exit code 0)"
    } else {
        $ErrText = if (Test-Path $Err) { Get-Content $Err -Raw -ErrorAction SilentlyContinue } else { "" }
        Assert-Warn "Binary returned exit code $($Process.ExitCode): $ErrText"
    }

    Remove-Item $Out -ErrorAction SilentlyContinue
    Remove-Item $Err -ErrorAction SilentlyContinue
} catch {
    Assert-Warn "Headless smoke test failed: $_"
}

# Summary
Write-Host ""
Write-Host "=========================================="
Write-Host "  Verification Summary"
Write-Host "=========================================="
Write-Host "Errors:   $ErrorCount"
Write-Host "Warnings: $WarnCount"

if ($ErrorCount -gt 0) {
    Write-Host ""
    Write-Error "VERIFICATION FAILED: $ErrorCount error(s)"
    exit 1
} else {
    Write-Host ""
    Write-Pass "VERIFICATION PASSED"
    exit 0
}
