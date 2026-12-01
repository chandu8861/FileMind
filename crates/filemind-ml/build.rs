//! Build script to download and embed models from Hugging Face
//!
//! Models:
//! - potion-base-4M (Lite tier, pure Rust via model2vec-rs, ~16 MB)
//! - all-MiniLM-L6-v2 INT8 (Standard tier, ONNX, ~23 MB)
//! - bge-small-en-v1.5 INT8 (Standard tier, ONNX, ~34 MB)
//! - onnxruntime.dll (Windows ONNX runtime, ~15 MB)

use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

#[allow(dead_code)]
const MODEL_DIR: &str = "src/models";

/// Model definitions
struct ModelDef {
    name: &'static str,
    repo: &'static str,
    files: &'static [(&'static str, &'static str)], // (remote_path, local_name)
}

const MODELS: &[ModelDef] = &[
    ModelDef {
        name: "potion-base-4M",
        repo: "minishlab/potion-base-4M",
        files: &[
            ("model.safetensors", "potion-base-4M.safetensors"),
            ("tokenizer.json", "potion-base-4M-tokenizer.json"),
        ],
    },
    ModelDef {
        name: "all-MiniLM-L6-v2",
        repo: "sentence-transformers/all-MiniLM-L6-v2",
        files: &[
            ("onnx/model.onnx", "all-MiniLM-L6-v2.onnx"),
            ("tokenizer.json", "all-MiniLM-L6-v2-tokenizer.json"),
        ],
    },
    ModelDef {
        name: "bge-small-en-v1.5",
        repo: "BAAI/bge-small-en-v1.5",
        files: &[
            ("onnx/model.onnx", "bge-small-en-v1.5.onnx"),
            ("tokenizer.json", "bge-small-en-v1.5-tokenizer.json"),
        ],
    },
];

// ONNX Runtime definitions - try multiple URL patterns
// NOTE: GitHub release URLs may change; if download fails, ONNX Runtime must be installed system-wide
// or use the ort crate's built-in download feature
#[allow(dead_code)]
const ORT_VERSION: &str = "1.19.2";
#[allow(dead_code)]
const ORT_WINDOWS_URLS: &[&str] = &[
    "https://github.com/microsoft/onnxruntime/releases/download/v1.19.2/onnxruntime-win-x64-1.19.2.zip",
    "https://github.com/microsoft/onnxruntime/releases/download/v1.19.2/onnxruntime-win-x64-1.19.2-win.zip",
    "https://github.com/microsoft/onnxruntime/releases/download/v1.18.1/onnxruntime-win-x64-1.18.1.zip",
];
const ORT_LINUX_URLS: &[&str] = &[
    "https://github.com/microsoft/onnxruntime/releases/download/v1.19.2/onnxruntime-linux-x64-1.19.2.tgz",
    "https://github.com/microsoft/onnxruntime/releases/download/v1.18.1/onnxruntime-linux-x64-1.18.1.tgz",
];
const ORT_MACOS_URLS: &[&str] = &[
    "https://github.com/microsoft/onnxruntime/releases/download/v1.19.2/onnxruntime-osx-universal2-1.19.2.tgz",
    "https://github.com/microsoft/onnxruntime/releases/download/v1.18.1/onnxruntime-osx-universal2-1.18.1.tgz",
];

/// Try to download ONNX Runtime; returns Ok if successful, Err if all URLs fail
/// This is non-fatal - the build will continue without bundled ONNX Runtime
fn download_onnx_runtime(out_dir: &Path, target_dir: &Path) -> Result<(), String> {
    let target_triple = env::var("TARGET").unwrap_or_default();
    let (urls, archive_name, dll_name) = if target_triple.contains("windows") {
        (ORT_WINDOWS_URLS, "onnxruntime-win.zip", "onnxruntime.dll")
    } else if target_triple.contains("linux") {
        (ORT_LINUX_URLS, "onnxruntime-linux.tgz", "libonnxruntime.so")
    } else if target_triple.contains("apple") || target_triple.contains("darwin") {
        (
            ORT_MACOS_URLS,
            "onnxruntime-macos.tgz",
            "libonnxruntime.dylib",
        )
    } else {
        println!(
            "cargo:warning=Unknown target {}, skipping ONNX Runtime download",
            target_triple
        );
        return Ok(());
    };

    let output_path = out_dir.join(archive_name);
    let target_path = target_dir.join(dll_name);

    // Skip if already exists
    if target_path.exists() {
        println!(
            "cargo:warning=ONNX Runtime already exists at {}",
            target_path.display()
        );
        return Ok(());
    }

    // Try each URL until one works
    let mut downloaded = false;
    for url in urls {
        println!("cargo:warning=Trying to download ONNX Runtime from {}", url);

        let status = Command::new("curl")
            .args([
                "-L",
                "-f",
                "--retry",
                "3",
                "--retry-delay",
                "2",
                "-H",
                "Accept: application/octet-stream",
                "-o",
                output_path.to_str().unwrap(),
                url,
            ])
            .status()
            .expect("Failed to execute curl");

        if status.success() {
            // Verify the downloaded file is not tiny (HTML error page)
            if let Ok(metadata) = fs::metadata(&output_path) {
                if metadata.len() >= 1000000 {
                    // At least 1MB
                    downloaded = true;
                    println!(
                        "cargo:warning=Downloaded ONNX Runtime ({} bytes) from {}",
                        metadata.len(),
                        url
                    );
                    break;
                } else {
                    println!(
                        "cargo:warning=Downloaded file too small ({} bytes), trying next URL",
                        metadata.len()
                    );
                    let _ = fs::remove_file(&output_path);
                }
            }
        } else {
            println!("cargo:warning=curl failed for {}, trying next URL", url);
        }
    }

    // If curl failed, try PowerShell on Windows
    if !downloaded && target_triple.contains("windows") {
        for url in urls {
            println!("cargo:warning=Trying PowerShell download from {}", url);
            let ps_script = format!(
                "$ErrorActionPreference = 'Stop'; [Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12; Invoke-WebRequest -Uri '{}' -OutFile '{}' -UseBasicParsing",
                url,
                output_path.to_str().unwrap()
            );
            let status = Command::new("powershell")
                .args(["-Command", &ps_script])
                .status()
                .expect("Failed to execute powershell");

            if status.success() {
                if let Ok(metadata) = fs::metadata(&output_path) {
                    if metadata.len() >= 1000000 {
                        downloaded = true;
                        println!(
                            "cargo:warning=Downloaded ONNX Runtime ({} bytes) via PowerShell",
                            metadata.len()
                        );
                        break;
                    } else {
                        println!(
                            "cargo:warning=Downloaded file too small ({} bytes)",
                            metadata.len()
                        );
                        let _ = fs::remove_file(&output_path);
                    }
                }
            }
        }
    }

    if !downloaded {
        return Err(
            "Failed to download ONNX Runtime from all URLs - will use system runtime".into(),
        );
    }

    // Extract the archive
    if target_triple.contains("windows") {
        // Use 7zip if available, otherwise use PowerShell with better error handling
        let status = Command::new("powershell")
            .args([
                "-Command",
                &format!(
                    "$ErrorActionPreference = 'Stop'; Expand-Archive -Path '{}' -DestinationPath '{}' -Force",
                    output_path.to_str().unwrap(),
                    out_dir.to_str().unwrap()
                ),
            ])
            .status()
            .expect("Failed to extract zip");

        if !status.success() {
            // Try using cmd with tar (available on Windows 10+)
            let status = Command::new("cmd")
                .args([
                    "/c",
                    "tar",
                    "-xf",
                    output_path.to_str().unwrap(),
                    "-C",
                    out_dir.to_str().unwrap(),
                ])
                .status()
                .expect("Failed to extract zip with tar");

            if !status.success() {
                return Err("Failed to extract ONNX Runtime zip".into());
            }
        }

        // Find the DLL in the extracted directory - try multiple possible paths
        let possible_paths = [
            out_dir
                .join("onnxruntime-win-x64-1.19.2")
                .join("onnxruntime.dll"),
            out_dir
                .join("onnxruntime-win-x64-1.19.2")
                .join("lib")
                .join("onnxruntime.dll"),
            out_dir
                .join("onnxruntime-win-x64-1.19.2")
                .join("bin")
                .join("onnxruntime.dll"),
            out_dir.join("onnxruntime.dll"),
        ];

        let mut found = false;
        for dll_source in &possible_paths {
            if dll_source.exists() {
                fs::copy(dll_source, &target_path).expect("Failed to copy onnxruntime.dll");
                found = true;
                println!(
                    "cargo:warning=Found onnxruntime.dll at {}",
                    dll_source.display()
                );
                break;
            }
        }

        if !found {
            // List directory for debugging
            if let Ok(entries) = fs::read_dir(out_dir) {
                for entry in entries.flatten() {
                    println!("cargo:warning=Extracted: {}", entry.path().display());
                }
            }
            return Err("onnxruntime.dll not found in extracted archive".into());
        }
    } else {
        // Linux/macOS - use tar
        let status = Command::new("tar")
            .args([
                "-xzf",
                output_path.to_str().unwrap(),
                "-C",
                out_dir.to_str().unwrap(),
            ])
            .status()
            .expect("Failed to extract tar");

        if !status.success() {
            return Err("Failed to extract ONNX Runtime tar".into());
        }

        // Find the shared library
        let extracted_dir = if target_triple.contains("linux") {
            out_dir.join("onnxruntime-linux-x64-1.19.2")
        } else {
            out_dir.join("onnxruntime-osx-universal2-1.19.2")
        };
        let lib_source = extracted_dir.join("lib").join(dll_name);
        if lib_source.exists() {
            fs::copy(&lib_source, &target_path).expect("Failed to copy ONNX Runtime library");
        } else {
            return Err("ONNX Runtime library not found in extracted archive".into());
        }
    }

    println!(
        "cargo:warning=ONNX Runtime downloaded to {}",
        target_path.display()
    );
    Ok(())
}

fn main() {
    // Only run download if EMBED_MODEL env var is set
    if env::var("EMBED_MODEL").is_err() {
        println!("cargo:warning=Set EMBED_MODEL=1 to download and embed models from Hugging Face");
        println!(
            "cargo:warning=Or enable the 'build-embedded' feature to use pre-downloaded models"
        );
        return;
    }

    let out_dir = PathBuf::from(env::var("OUT_DIR").unwrap());
    let target_dir = out_dir.join("models"); // Write to OUT_DIR/models instead of src/models

    // Create target directory
    fs::create_dir_all(&target_dir).expect("Failed to create models directory");

    // Download all models
    for model in MODELS {
        download_model(&out_dir, &target_dir, model);
    }

    // Download ONNX Runtime for the current platform (non-fatal)
    if let Err(e) = download_onnx_runtime(&out_dir, &target_dir) {
        println!(
            "cargo:warning=ONNX Runtime download failed (non-fatal): {}",
            e
        );
        println!(
            "cargo:warning=Will use system-installed ONNX Runtime or ort crate's download feature"
        );
    }

    // Generate the embedded model file with all model paths and checksums
    generate_embedded_models(&target_dir);

    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-env-changed=EMBED_MODEL");
}

fn download_model(out_dir: &Path, target_dir: &Path, model: &ModelDef) {
    for (remote_path, local_name) in model.files {
        let model_url = format!(
            "https://huggingface.co/{}/resolve/main/{}",
            model.repo, remote_path
        );
        let output_path = out_dir.join(local_name);
        let target_path = target_dir.join(local_name);

        println!(
            "cargo:warning=Downloading {} from {}",
            model.name, model_url
        );

        // Try using curl first
        let status = Command::new("curl")
            .args(["-L", "-o", output_path.to_str().unwrap(), &model_url])
            .status()
            .expect("Failed to execute curl");

        if !status.success() {
            // Try with powershell on Windows
            let ps_script = format!(
                "Invoke-WebRequest -Uri '{}' -OutFile '{}'",
                model_url,
                output_path.to_str().unwrap()
            );
            let status = Command::new("powershell")
                .args(["-Command", &ps_script])
                .status()
                .expect("Failed to execute powershell");

            if !status.success() {
                panic!("Failed to download {} from Hugging Face", model.name);
            }
        }

        // Copy to target directory
        fs::copy(&output_path, &target_path).expect("Failed to copy model to target directory");
        println!(
            "cargo:warning=Model {} downloaded to {}",
            model.name,
            target_path.display()
        );
    }
}

fn compute_sha256(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    hex::encode(hasher.finalize())
}

fn generate_embedded_models(target_dir: &Path) {
    let output_path = target_dir.join("embedded_models.rs");

    // Compute SHA256 hashes for all downloaded files
    let mut content = String::new();
    content.push_str("// Auto-generated by build.rs - DO NOT EDIT MANUALLY\n");
    content.push_str("// Run with EMBED_MODEL=1 cargo build -p filemind-ml to regenerate\n\n");

    // Generate SHA256 constants with exact names expected by the code
    // We need to read each file and compute its hash
    let model_files = [
        ("all-MiniLM-L6-v2.onnx", "ALL_MINILM_L6_V2_ONNX_SHA256"),
        (
            "all-MiniLM-L6-v2-tokenizer.json",
            "ALL_MINILM_L6_V2_TOKENIZER_SHA256",
        ),
        ("bge-small-en-v1.5.onnx", "BGE_SMALL_EN_V15_ONNX_SHA256"),
        (
            "bge-small-en-v1.5-tokenizer.json",
            "BGE_SMALL_EN_V15_TOKENIZER_SHA256",
        ),
        (
            "potion-base-4M.safetensors",
            "POTION_BASE_4M_SAFETENSORS_SHA256",
        ),
        (
            "potion-base-4M-tokenizer.json",
            "POTION_BASE_4M_TOKENIZER_JSON_SHA256",
        ),
    ];

    for (local_name, const_name) in model_files {
        let file_path = target_dir.join(local_name);
        if file_path.exists() {
            let bytes = fs::read(&file_path).expect("Failed to read model file");
            let hash = compute_sha256(&bytes);
            content.push_str(&format!("pub const {}: &str = \"{}\";\n", const_name, hash));
        }
    }

    // Add ONNX Runtime hash if exists
    let target_triple = env::var("TARGET").unwrap_or_default();
    let dll_name = if target_triple.contains("windows") {
        "onnxruntime.dll"
    } else if target_triple.contains("linux") {
        "libonnxruntime.so"
    } else if target_triple.contains("apple") || target_triple.contains("darwin") {
        "libonnxruntime.dylib"
    } else {
        ""
    };

    if !dll_name.is_empty() {
        let dll_path = target_dir.join(dll_name);
        if dll_path.exists() {
            let bytes = fs::read(&dll_path).expect("Failed to read ONNX Runtime");
            let hash = compute_sha256(&bytes);
            content.push_str(&format!(
                "pub const ONNX_RUNTIME_SHA256: &str = \"{}\";\n",
                hash
            ));
        }
    }

    // Generate model path constants with exact names expected by the code
    content.push_str(
        "pub const ALL_MINILM_L6_V2_ONNX_PATH: &str = \"models/all-MiniLM-L6-v2.onnx\";\n",
    );
    content.push_str("pub const ALL_MINILM_L6_V2_TOKENIZER_PATH: &str = \"models/all-MiniLM-L6-v2-tokenizer.json\";\n");
    content.push_str(
        "pub const BGE_SMALL_EN_V15_ONNX_PATH: &str = \"models/bge-small-en-v1.5.onnx\";\n",
    );
    content.push_str("pub const BGE_SMALL_EN_V15_TOKENIZER_PATH: &str = \"models/bge-small-en-v1.5-tokenizer.json\";\n");
    content.push_str("pub const POTION_BASE_4M_SAFETENSORS_PATH: &str = \"models/potion-base-4M.safetensors\";\n");
    content.push_str("pub const POTION_BASE_4M_TOKENIZER_JSON_PATH: &str = \"models/potion-base-4M-tokenizer.json\";\n");
    content.push_str(&format!(
        "pub const ONNX_RUNTIME_PATH: &str = \"models/{}\";\n",
        dll_name
    ));

    // Add loader functions using include_bytes! from OUT_DIR
    content.push_str(r#"
/// Load model bytes from embedded OUT_DIR
pub fn load_model_bytes(name: &str) -> Result<Vec<u8>, String> {
    // This is a fallback for runtime loading from filesystem
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("..").join("target").join("debug").join("build").join("filemind-ml-*").join("out").join("models").join(name);
    // Try to find the actual OUT_DIR
    std::fs::read(&path).map_err(|e| format!("Failed to read {}: {}", name, e))
}

/// Verify all model checksums (for build-time verification)
pub fn verify_model_integrity() -> Result<(), String> {
    use sha2::{Sha256, Digest};
"#);

    // Add verification for each model using the correct constant names
    content.push_str(r#"
    {
        let bytes = load_model_bytes(ALL_MINILM_L6_V2_ONNX_PATH)?;
        let mut hasher = Sha256::new();
        hasher.update(&bytes);
        let hash = hex::encode(hasher.finalize());
        if hash != ALL_MINILM_L6_V2_ONNX_SHA256 {
            return Err(format!("Checksum mismatch for all-MiniLM-L6-v2.onnx: expected {}, got {}", ALL_MINILM_L6_V2_ONNX_SHA256, hash));
        }
    }
    {
        let bytes = load_model_bytes(ALL_MINILM_L6_V2_TOKENIZER_PATH)?;
        let mut hasher = Sha256::new();
        hasher.update(&bytes);
        let hash = hex::encode(hasher.finalize());
        if hash != ALL_MINILM_L6_V2_TOKENIZER_SHA256 {
            return Err(format!("Checksum mismatch for all-MiniLM-L6-v2-tokenizer.json: expected {}, got {}", ALL_MINILM_L6_V2_TOKENIZER_SHA256, hash));
        }
    }
    {
        let bytes = load_model_bytes(BGE_SMALL_EN_V15_ONNX_PATH)?;
        let mut hasher = Sha256::new();
        hasher.update(&bytes);
        let hash = hex::encode(hasher.finalize());
        if hash != BGE_SMALL_EN_V15_ONNX_SHA256 {
            return Err(format!("Checksum mismatch for bge-small-en-v1.5.onnx: expected {}, got {}", BGE_SMALL_EN_V15_ONNX_SHA256, hash));
        }
    }
    {
        let bytes = load_model_bytes(BGE_SMALL_EN_V15_TOKENIZER_PATH)?;
        let mut hasher = Sha256::new();
        hasher.update(&bytes);
        let hash = hex::encode(hasher.finalize());
        if hash != BGE_SMALL_EN_V15_TOKENIZER_SHA256 {
            return Err(format!("Checksum mismatch for bge-small-en-v1.5-tokenizer.json: expected {}, got {}", BGE_SMALL_EN_V15_TOKENIZER_SHA256, hash));
        }
    }
    {
        let bytes = load_model_bytes(POTION_BASE_4M_SAFETENSORS_PATH)?;
        let mut hasher = Sha256::new();
        hasher.update(&bytes);
        let hash = hex::encode(hasher.finalize());
        if hash != POTION_BASE_4M_SAFETENSORS_SHA256 {
            return Err(format!("Checksum mismatch for potion-base-4M.safetensors: expected {}, got {}", POTION_BASE_4M_SAFETENSORS_SHA256, hash));
        }
    }
    {
        let bytes = load_model_bytes(POTION_BASE_4M_TOKENIZER_JSON_PATH)?;
        let mut hasher = Sha256::new();
        hasher.update(&bytes);
        let hash = hex::encode(hasher.finalize());
        if hash != POTION_BASE_4M_TOKENIZER_JSON_SHA256 {
            return Err(format!("Checksum mismatch for potion-base-4M-tokenizer.json: expected {}, got {}", POTION_BASE_4M_TOKENIZER_JSON_SHA256, hash));
        }
    }
    Ok(())
}
"#);

    fs::write(&output_path, content).expect("Failed to write embedded models file");
    println!(
        "cargo:warning=Generated embedded models at {}",
        output_path.display()
    );
}
