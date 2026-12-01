#!/usr/bin/env pwsh
<#
.SYNOPSIS
Run FileMind with CDP (Chrome DevTools Protocol) enabled for Playwright E2E testing on Windows.

.DESCRIPTION
This script launches the Tauri app with WebView2 remote debugging enabled on port 9222,
then runs Playwright tests in CDP mode connecting to that port.

.PREREQUISITES
- Node.js with @tauri-apps/cli and @playwright/test installed
- Rust toolchain with tauri-driver (optional, for WebDriver mode)
- Playwright Chromium installed: `npx playwright install chromium`

.USAGE
  ./scripts/run-e2e-cdp.ps1
  # Or with environment variables:
  TAURI_CDP=true npx playwright test --project=tauri-cdp
#>

param(
    [switch]$Headless = $false,
    [string]$Project = 'tauri-cdp'
)

# Enable CDP remote debugging for WebView2
$env:WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS = "--remote-debugging-port=9222"
$env:TAURI_CDP = "true"

Write-Host "Starting FileMind with CDP debugging on port 9222..." -ForegroundColor Cyan

# Build the app first (release mode for faster startup)
Write-Host "Building release binary..." -ForegroundColor Yellow
cargo build --release --manifest-path ./src-tauri/Cargo.toml
if ($LASTEXITCODE -ne 0) {
    Write-Error "Build failed!"
    exit $LASTEXITCODE
}

# Start the Tauri app with CDP enabled
Write-Host "Starting Tauri app..." -ForegroundColor Yellow
$tauriProcess = Start-Process -FilePath "./src-tauri/target/release/filemind.exe" -PassThru -WindowStyle Hidden

# Wait for the app to start and CDP port to be available
Write-Host "Waiting for CDP port 9222..." -ForegroundColor Yellow
$maxWait = 30
$waited = 0
while ($waited -lt $maxWait) {
    try {
        $response = Invoke-RestMethod -Uri "http://localhost:9222/json/version" -ErrorAction Stop
        Write-Host "CDP endpoint ready: $($response.webSocketDebuggerUrl)" -ForegroundColor Green
        break
    } catch {
        Start-Sleep -Seconds 1
        $waited++
    }
}

if ($waited -ge $maxWait) {
    Write-Error "CDP port 9222 not available after $maxWait seconds"
    Stop-Process -Id $tauriProcess.Id -Force
    exit 1
}

# Run Playwright tests
Write-Host "Running Playwright tests (project: $Project)..." -ForegroundColor Cyan
$testResult = & npx playwright test --project=$Project
$testExitCode = $LASTEXITCODE

# Clean up
Write-Host "Stopping Tauri app..." -ForegroundColor Yellow
Stop-Process -Id $tauriProcess.Id -Force

exit $testExitCode