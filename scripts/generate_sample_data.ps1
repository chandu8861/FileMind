#!/usr/bin/env powershell
<#
.SYNOPSIS
    Generates a sample dataset for FileMind testing and demos.

.DESCRIPTION
    Creates a realistic directory structure with various file types
    that exercises all ML pipeline features: deduplication, clustering,
    classification, summarization, and search.

.EXAMPLE
    .\scripts\generate_sample_data.ps1 -OutputPath "C:\temp\filemind-sample" -FileCount 500
#>

param(
    [Parameter(Mandatory=$false)]
    [string]$OutputPath = "C:\temp\filemind-sample",
    
    [Parameter(Mandatory=$false)]
    [int]$FileCount = 500,
    
    [Parameter(Mandatory=$false)]
    [switch]$Clean
)

# Clean output directory if requested
if ($Clean -and (Test-Path $OutputPath)) {
    Remove-Item $OutputPath -Recurse -Force
    Write-Host "Cleaned $OutputPath" -ForegroundColor Yellow
}

# Create output directory
New-Item -ItemType Directory -Force -Path $OutputPath | Out-Null

# Create directory structure
$dirs = @(
    "$OutputPath\Projects\filemind-core",
    "$OutputPath\Projects\filemind-ml",
    "$OutputPath\Projects\web-app\src",
    "$OutputPath\Projects\web-app\public",
    "$OutputPath\Documents\Reports",
    "$OutputPath\Documents\Proposals",
    "$OutputPath\Documents\Meeting Notes",
    "$OutputPath\Data\exports",
    "$OutputPath\Data\configs",
    "$OutputPath\Media\Images\diagrams",
    "$OutputPath\Media\Images\screenshots",
    "$OutputPath\Archives\backups",
    "$OutputPath\Archives\releases",
    "$OutputPath\Misc\downloads",
    "$OutputPath\Misc\notes"
)

foreach ($dir in $dirs) {
    New-Item -ItemType Directory -Force -Path $dir | Out-Null
}

# Template functions - using functions to avoid escaping issues
function Get-Templates {
    param([string]$Category)
    
    switch ($Category) {
        "code" {
            return @(
                (New-Object PSObject -Property @{ Name="main.rs"; Content="fn main() { println!(\"Hello, World!\"); let x = 42; println!(\"Value: {}\", x); }" }),
                (New-Object PSObject -Property @{ Name="utils.py"; Content='def helper(): return "utility function"; class DataProcessor: def process(self, data): return data.upper()' }),
                (New-Object PSObject -Property @{ Name="component.jsx"; Content='import React from "react"; export default function Button({ children }) { return <button>{children}</button>; }' }),
                (New-Object PSObject -Property @{ Name="service.ts"; Content='export class ApiService { async fetchData(): Promise<any> { return fetch("/api/data").then(r => r.json()); } }' }),
                (New-Object PSObject -Property @{ Name="config.json"; Content='{"api": {"endpoint": "https://api.example.com", "timeout": 5000}, "features": ["auth", "cache"]}' }),
                (New-Object PSObject -Property @{ Name="database.sql"; Content="CREATE TABLE users (id SERIAL PRIMARY KEY, email VARCHAR(255) UNIQUE NOT NULL, created_at TIMESTAMP DEFAULT NOW());" }),
                (New-Object PSObject -Property @{ Name="dockerfile"; Content="FROM rust:1.75 AS builder`nWORKDIR /app`nCOPY . .`nRUN cargo build --release`n`nFROM debian:bookworm-slim`nCOPY --from=builder /app/target/release/app /usr/local/bin/app`nCMD [\"app\"]" }),
                (New-Object PSObject -Property @{ Name="readme.md"; Content="# Project`n`nThis is a sample project for testing FileMind.`n`n## Features`n`n- Fast file indexing`n- Semantic search`n- Duplicate detection" })
            )
        }
        "documents" {
            return @(
                (New-Object PSObject -Property @{ Name="report_q1.pdf.txt"; Content="Quarterly Report Q1 2024`n`nExecutive Summary:`nRevenue increased 15% YoY driven by strong enterprise sales. Customer acquisition cost decreased 8%.`n`nKey Metrics:`n- Revenue: $2.4M`n- New Customers: 142`n- Churn Rate: 2.1%`n- NPS Score: 67`n`nDetailed Analysis:`nThe enterprise segment grew 22% while SMB remained flat. Marketing spend efficiency improved significantly." }),
                (New-Object PSObject -Property @{ Name="meeting_notes.txt"; Content="Team Meeting - March 15, 2024`n`nAttendees: Alice, Bob, Carol, David`n`nAgenda:`n1. Project Alpha status - 80% complete`n2. Budget review - Q2 allocation approved`n3. Hiring plan - 3 senior engineers needed`n4. Technical debt - prioritize refactoring auth module`n`nAction Items:`n- Alice: Finalize API docs by Friday`n- Bob: Review PR #234`n- Carol: Post job listings`n- David: Schedule architecture review" }),
                (New-Object PSObject -Property @{ Name="specification.md"; Content="# API Specification v2.1`n`n## Authentication`nBearer token required for all endpoints.`n`n## Endpoints`n`n### GET /api/v1/files`nList files with pagination and filtering.`n`nQuery Parameters:`n- page (int): Page number (default: 1)`n- limit (int): Items per page (default: 20, max: 100)`n- search (string): Full-text search query`n- category (string): Filter by category`n`n### POST /api/v1/files`nUpload a new file.`n`nRequest Body:`n- file (binary): File content`n- metadata (json): Optional metadata" }),
                (New-Object PSObject -Property @{ Name="proposal.docx.txt"; Content="Project Proposal: FileMind Enhancement`n`nOverview:`nEnhance FileMind with hierarchical smart folders and improved clustering.`n`nDeliverables:`n1. Hierarchical clustering algorithm`n2. Virtual folder management UI`n3. Sample dataset generator`n4. Performance benchmarks`n`nTimeline: 4 weeks`nBudget: $15,000`nTeam: 2 engineers, 1 designer" })
            )
        }
        "data" {
            return @(
                (New-Object PSObject -Property @{ Name="users.csv"; Content="id,email,name,department,join_date`n1,alice@company.com,Alice Chen,Engineering,2023-01-15`n2,bob@company.com,Bob Smith,Marketing,2022-11-03`n3,carol@company.com,Carol Davis,Engineering,2024-02-20`n4,david@company.com,David Wilson,Sales,2023-06-10`n5,eve@company.com,Eve Brown,Engineering,2023-09-01" }),
                (New-Object PSObject -Property @{ Name="transactions.json"; Content='[{"id": 1001, "amount": 299.99, "currency": "USD", "customer": "alice@company.com", "date": "2024-01-15"}, {"id": 1002, "amount": 149.50, "currency": "EUR", "customer": "bob@company.com", "date": "2024-01-16"}, {"id": 1003, "amount": 89.99, "currency": "USD", "customer": "carol@company.com", "date": "2024-01-17"}]' }),
                (New-Object PSObject -Property @{ Name="config.yaml"; Content="database:`n  host: localhost`n  port: 5432`n  name: filemind`n  pool_size: 10`n`nredis:`n  host: localhost`n  port: 6379`n  db: 0`n`nml:`n  model: bge-small-en-v1.5`n  batch_size: 32`n  device: cpu" })
            )
        }
        "images" {
            return @(
                (New-Object PSObject -Property @{ Name="diagram.svg"; Content='<svg width="400" height="300" xmlns="http://www.w3.org/2000/svg"><rect width="400" height="300" fill="#f0f0f0"/><text x="200" y="150" text-anchor="middle" font-family="Arial" font-size="16">Architecture Diagram</text><rect x="50" y="50" width="120" height="80" fill="#4CAF50"/><text x="110" y="100" text-anchor="middle" fill="white">Scanner</text><rect x="230" y="50" width="120" height="80" fill="#2196F3"/><text x="290" y="100" text-anchor="middle" fill="white">Indexer</text><rect x="140" y="180" width="120" height="80" fill="#FF9800"/><text x="200" y="230" text-anchor="middle" fill="white">Search</text></svg>' }),
                (New-Object PSObject -Property @{ Name="chart.png.txt"; Content="PNG placeholder - Chart showing file type distribution: Code 35%, Documents 25%, Data 20%, Images 10%, Other 10%" })
            )
        }
        "archives" {
            return @(
                (New-Object PSObject -Property @{ Name="backup_20240115.zip.txt"; Content="ZIP archive containing: project_src/, docs/, tests/, config/ - 45 files, 2.3 MB" }),
                (New-Object PSObject -Property @{ Name="release_v1.0.tar.gz.txt"; Content="Compressed release artifacts: binaries/, docs/, examples/ - 12 files, 15.7 MB" })
            )
        }
    }
}

# Category distribution weights
$categories = @(
    (New-Object PSObject -Property @{ Name="code"; Weight=30; Path="Projects"; Category="code" }),
    (New-Object PSObject -Property @{ Name="documents"; Weight=25; Path="Documents"; Category="documents" }),
    (New-Object PSObject -Property @{ Name="data"; Weight=20; Path="Data"; Category="data" }),
    (New-Object PSObject -Property @{ Name="images"; Weight=10; Path="Media/Images"; Category="images" }),
    (New-Object PSObject -Property @{ Name="archives"; Weight=5; Path="Archives"; Category="archives" }),
    (New-Object PSObject -Property @{ Name="other"; Weight=10; Path="Misc"; Category="code" })
)

# Generate files
$created = 0
$rng = New-Object System.Random

for ($i = 0; $i -lt $FileCount; $i++) {
    # Pick category based on weights
    $totalWeight = ($categories | Measure-Object -Property Weight -Sum).Sum
    $pick = $rng.Next(1, $totalWeight + 1)
    $cumWeight = 0
    $selectedCategory = $null
    
    foreach ($cat in $categories) {
        $cumWeight += $cat.Weight
        if ($pick -le $cumWeight) {
            $selectedCategory = $cat
            break
        }
    }
    
    if (-not $selectedCategory) { continue }
    
    $catName = $selectedCategory.Name
    $basePath = "$OutputPath\$($selectedCategory.Path)"
    $templateList = Get-Templates -Category $selectedCategory.Category
    $template = $templateList[$rng.Next($templateList.Count)]
    
    # Generate filename with variation
    $baseName = $template.Name
    $ext = [System.IO.Path]::GetExtension($baseName)
    $nameNoExt = [System.IO.Path]::GetFileNameWithoutExtension($baseName)
    $fileName = if ($i -lt $templateList.Count) { $baseName } else { "${nameNoExt}_$i$ext" }
    
    # Determine subdirectory
    $subDirs = Get-ChildItem -Directory -Path $basePath -ErrorAction SilentlyContinue
    $targetDir = if ($subDirs.Count -gt 0) { $subDirs[$rng.Next($subDirs.Count)].FullName } else { $basePath }
    
    $filePath = Join-Path $targetDir $fileName
    
    # Write file content
    try {
        Set-Content -Path $filePath -Value $template.Content -Encoding UTF8
        $created++
        
        # Occasionally create duplicates (for deduplication testing)
        if ($rng.NextDouble() -lt 0.05 -and $i -gt 10) {
            $dupName = "${nameNoExt}_dup$i$ext"
            $dupPath = Join-Path $targetDir $dupName
            Set-Content -Path $dupPath -Value $template.Content -Encoding UTF8
            $created++
        }
        
        # Occasionally create near-duplicates (for near-dup testing)
        if ($rng.NextDouble() -lt 0.03 -and $i -gt 20) {
            $nearDupName = "${nameNoExt}_v2$ext"
            $nearDupPath = Join-Path $targetDir $nearDupName
            $nearDupContent = $template.Content + "`n`n# Version 2 - Updated on $(Get-Date -Format 'yyyy-MM-dd')"
            Set-Content -Path $nearDupPath -Value $nearDupContent -Encoding UTF8
            $created++
        }
    }
    catch {
        Write-Warning "Failed to create $filePath: $($_.Exception.Message)"
    }
    
    # Progress
    if ($i % 50 -eq 0) {
        Write-Host "Created $created files..." -NoNewline
        Write-Host "`r" -NoNewline
    }
}

Write-Host "`nGenerated $created files in $OutputPath" -ForegroundColor Green

# Create a summary file
$summary = @"
FileMind Sample Dataset
Generated: $(Get-Date -Format 'yyyy-MM-dd HH:mm:ss')
Total Files: $created
Categories:
$(foreach ($cat in $categories) { "  $($cat.Name): $($cat.Weight)%" })
Output Path: $OutputPath

This dataset exercises:
- Code files (Rust, Python, JS/TS, SQL, Dockerfile, Markdown)
- Documents (Reports, Meeting notes, Specifications, Proposals)
- Data files (CSV, JSON, YAML configs)
- Images (SVG diagrams, placeholder charts)
- Archives (ZIP, TAR.GZ placeholders)
- Duplicates and near-duplicates for deduplication testing
- Hierarchical directory structure for clustering

To use with FileMind:
1. Add $OutputPath as a watched folder
2. Run full scan and indexing
3. Generate Smart Folders to see hierarchical clustering
4. Test search, deduplication, and classification
"@

Set-Content -Path "$OutputPath\_SAMPLE_DATASET_INFO.txt" -Value $summary -Encoding UTF8
Write-Host "Summary written to $OutputPath\_SAMPLE_DATASET_INFO.txt" -ForegroundColor Cyan