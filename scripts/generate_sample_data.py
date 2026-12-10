#!/usr/bin/env python3
"""
Generates a sample dataset for FileMind testing and demos.

Creates a realistic directory structure with various file types
that exercises all ML pipeline features: deduplication, clustering,
classification, summarization, and search.
"""

import os
import random
import argparse
import shutil
from pathlib import Path

def get_templates():
    """Return template dictionary for each category."""
    return {
        "code": [
            {"name": "main.rs", "content": 'fn main() { println!("Hello, World!"); let x = 42; println!("Value: {}", x); }'},
            {"name": "utils.py", "content": 'def helper(): return "utility function"\nclass DataProcessor:\n    def process(self, data):\n        return data.upper()'},
            {"name": "component.jsx", "content": 'import React from "react";\nexport default function Button({ children }) {\n    return <button>{children}</button>;\n}'},
            {"name": "service.ts", "content": 'export class ApiService {\n    async fetchData(): Promise<any> {\n        return fetch("/api/data").then(r => r.json());\n    }\n}'},
            {"name": "config.json", "content": '{"api": {"endpoint": "https://api.example.com", "timeout": 5000}, "features": ["auth", "cache"]}'},
            {"name": "database.sql", "content": "CREATE TABLE users (id SERIAL PRIMARY KEY, email VARCHAR(255) UNIQUE NOT NULL, created_at TIMESTAMP DEFAULT NOW());"},
            {"name": "dockerfile", "content": "FROM rust:1.75 AS builder\nWORKDIR /app\nCOPY . .\nRUN cargo build --release\n\nFROM debian:bookworm-slim\nCOPY --from=builder /app/target/release/app /usr/local/bin/app\nCMD [\"app\"]"},
            {"name": "readme.md", "content": "# Project\n\nThis is a sample project for testing FileMind.\n\n## Features\n\n- Fast file indexing\n- Semantic search\n- Duplicate detection"},
        ],
        "documents": [
            {"name": "report_q1.pdf.txt", "content": """Quarterly Report Q1 2024

Executive Summary:
Revenue increased 15% YoY driven by strong enterprise sales. Customer acquisition cost decreased 8%.

Key Metrics:
- Revenue: $2.4M
- New Customers: 142
- Churn Rate: 2.1%
- NPS Score: 67

Detailed Analysis:
The enterprise segment grew 22% while SMB remained flat. Marketing spend efficiency improved significantly."""},
            {"name": "meeting_notes.txt", "content": """Team Meeting - March 15, 2024

Attendees: Alice, Bob, Carol, David

Agenda:
1. Project Alpha status - 80% complete
2. Budget review - Q2 allocation approved
3. Hiring plan - 3 senior engineers needed
4. Technical debt - prioritize refactoring auth module

Action Items:
- Alice: Finalize API docs by Friday
- Bob: Review PR #234
- Carol: Post job listings
- David: Schedule architecture review"""},
            {"name": "specification.md", "content": """# API Specification v2.1

## Authentication
Bearer token required for all endpoints.

## Endpoints

### GET /api/v1/files
List files with pagination and filtering.

Query Parameters:
- page (int): Page number (default: 1)
- limit (int): Items per page (default: 20, max: 100)
- search (string): Full-text search query
- category (string): Filter by category

### POST /api/v1/files
Upload a new file.

Request Body:
- file (binary): File content
- metadata (json): Optional metadata"""},
            {"name": "proposal.docx.txt", "content": """Project Proposal: FileMind Enhancement

Overview:
Enhance FileMind with hierarchical smart folders and improved clustering.

Deliverables:
1. Hierarchical clustering algorithm
2. Virtual folder management UI
3. Sample dataset generator
4. Performance benchmarks

Timeline: 4 weeks
Budget: $15,000
Team: 2 engineers, 1 designer"""},
        ],
        "data": [
            {"name": "users.csv", "content": "id,email,name,department,join_date\n1,alice@company.com,Alice Chen,Engineering,2023-01-15\n2,bob@company.com,Bob Smith,Marketing,2022-11-03\n3,carol@company.com,Carol Davis,Engineering,2024-02-20\n4,david@company.com,David Wilson,Sales,2023-06-10\n5,eve@company.com,Eve Brown,Engineering,2023-09-01"},
            {"name": "transactions.json", "content": '[{"id": 1001, "amount": 299.99, "currency": "USD", "customer": "alice@company.com", "date": "2024-01-15"}, {"id": 1002, "amount": 149.50, "currency": "EUR", "customer": "bob@company.com", "date": "2024-01-16"}, {"id": 1003, "amount": 89.99, "currency": "USD", "customer": "carol@company.com", "date": "2024-01-17"}]'},
            {"name": "config.yaml", "content": """database:
  host: localhost
  port: 5432
  name: filemind
  pool_size: 10

redis:
  host: localhost
  port: 6379
  db: 0

ml:
  model: bge-small-en-v1.5
  batch_size: 32
  device: cpu"""},
        ],
        "images": [
            {"name": "diagram.svg", "content": '<svg width="400" height="300" xmlns="http://www.w3.org/2000/svg"><rect width="400" height="300" fill="#f0f0f0"/><text x="200" y="150" text-anchor="middle" font-family="Arial" font-size="16">Architecture Diagram</text><rect x="50" y="50" width="120" height="80" fill="#4CAF50"/><text x="110" y="100" text-anchor="middle" fill="white">Scanner</text><rect x="230" y="50" width="120" height="80" fill="#2196F3"/><text x="290" y="100" text-anchor="middle" fill="white">Indexer</text><rect x="140" y="180" width="120" height="80" fill="#FF9800"/><text x="200" y="230" text-anchor="middle" fill="white">Search</text></svg>'},
            {"name": "chart.png.txt", "content": "PNG placeholder - Chart showing file type distribution: Code 35%, Documents 25%, Data 20%, Images 10%, Other 10%"},
        ],
        "archives": [
            {"name": "backup_20240115.zip.txt", "content": "ZIP archive containing: project_src/, docs/, tests/, config/ - 45 files, 2.3 MB"},
            {"name": "release_v1.0.tar.gz.txt", "content": "Compressed release artifacts: binaries/, docs/, examples/ - 12 files, 15.7 MB"},
        ],
    }

def main():
    parser = argparse.ArgumentParser(description="Generate FileMind sample dataset")
    parser.add_argument("-o", "--output", default="C:/temp/filemind-sample", help="Output directory")
    parser.add_argument("-n", "--count", type=int, default=500, help="Number of files to generate")
    parser.add_argument("--clean", action="store_true", help="Clean output directory first")
    args = parser.parse_args()

    output_path = Path(args.output)
    file_count = args.count

    # Clean output directory if requested
    if args.clean and output_path.exists():
        shutil.rmtree(output_path)
        print(f"Cleaned {output_path}")

    # Create output directory
    output_path.mkdir(parents=True, exist_ok=True)

    # Create directory structure
    dirs = [
        "Projects/filemind-core",
        "Projects/filemind-ml",
        "Projects/web-app/src",
        "Projects/web-app/public",
        "Documents/Reports",
        "Documents/Proposals",
        "Documents/Meeting Notes",
        "Data/exports",
        "Data/configs",
        "Media/Images/diagrams",
        "Media/Images/screenshots",
        "Archives/backups",
        "Archives/releases",
        "Misc/downloads",
        "Misc/notes",
    ]

    for d in dirs:
        (output_path / d).mkdir(parents=True, exist_ok=True)

    # Category distribution weights
    categories = [
        {"name": "code", "weight": 30, "path": "Projects"},
        {"name": "documents", "weight": 25, "path": "Documents"},
        {"name": "data", "weight": 20, "path": "Data"},
        {"name": "images", "weight": 10, "path": "Media/Images"},
        {"name": "archives", "weight": 5, "path": "Archives"},
        {"name": "other", "weight": 10, "path": "Misc"},
    ]

    templates = get_templates()
    created = 0

    for i in range(file_count):
        # Pick category based on weights
        total_weight = sum(c["weight"] for c in categories)
        pick = random.randint(1, total_weight)
        cum_weight = 0
        selected_category = None

        for cat in categories:
            cum_weight += cat["weight"]
            if pick <= cum_weight:
                selected_category = cat
                break

        if not selected_category:
            continue

        cat_name = selected_category["name"]
        base_path = output_path / selected_category["path"]
        template_list = templates.get(cat_name, templates["code"])
        template = random.choice(template_list)

        # Generate filename with variation
        base_name = template["name"]
        ext = Path(base_name).suffix
        name_no_ext = Path(base_name).stem
        file_name = base_name if i < len(template_list) else f"{name_no_ext}_{i}{ext}"

        # Determine subdirectory
        sub_dirs = [d for d in base_path.iterdir() if d.is_dir()]
        target_dir = random.choice(sub_dirs) if sub_dirs else base_path

        file_path = target_dir / file_name

        # Write file content
        try:
            file_path.write_text(template["content"], encoding="utf-8")
            created += 1

            # Occasionally create duplicates (for deduplication testing)
            if random.random() < 0.05 and i > 10:
                dup_name = f"{name_no_ext}_dup{i}{ext}"
                dup_path = target_dir / dup_name
                dup_path.write_text(template["content"], encoding="utf-8")
                created += 1

            # Occasionally create near-duplicates (for near-dup testing)
            if random.random() < 0.03 and i > 20:
                near_dup_name = f"{name_no_ext}_v2{ext}"
                near_dup_path = target_dir / near_dup_name
                near_dup_content = template["content"] + f"\n\n# Version 2 - Updated on {__import__('datetime').date.today()}"
                near_dup_path.write_text(near_dup_content, encoding="utf-8")
                created += 1
        except Exception as e:
            print(f"Warning: Failed to create {file_path}: {e}")

        # Progress
        if i % 50 == 0:
            print(f"Created {created} files...", end="\r")

    print(f"\nGenerated {created} files in {output_path}")

    # Create a summary file
    summary = f"""FileMind Sample Dataset
Generated: {__import__('datetime').datetime.now().strftime('%Y-%m-%d %H:%M:%S')}
Total Files: {created}
Categories:
{chr(10).join(f'  {c["name"]}: {c["weight"]}%' for c in categories)}
Output Path: {output_path}

This dataset exercises:
- Code files (Rust, Python, JS/TS, SQL, Dockerfile, Markdown)
- Documents (Reports, Meeting notes, Specifications, Proposals)
- Data files (CSV, JSON, YAML configs)
- Images (SVG diagrams, placeholder charts)
- Archives (ZIP, TAR.GZ placeholders)
- Duplicates and near-duplicates for deduplication testing
- Hierarchical directory structure for clustering

To use with FileMind:
1. Add {output_path} as a watched folder
2. Run full scan and indexing
3. Generate Smart Folders to see hierarchical clustering
4. Test search, deduplication, and classification
"""

    (output_path / "_SAMPLE_DATASET_INFO.txt").write_text(summary, encoding="utf-8")
    print(f"Summary written to {output_path / '_SAMPLE_DATASET_INFO.txt'}")

if __name__ == "__main__":
    main()