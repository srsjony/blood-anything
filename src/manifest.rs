//! Project configuration and recording fingerprints.

use std::collections::BTreeMap;
use std::env;
use std::fs::{self, OpenOptions};
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};

use anyhow::{anyhow, bail, ensure, Context, Result};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::cli::{Global, InitArgs, Lang};
use crate::model::{is_identifier, Sig};

/// Project manifest filename.
pub const MANIFEST_FILE: &str = "blood-anything.toml";
/// Recording lock filename. Its contents are JSON.
pub const LOCK_FILE: &str = "blood-anything.lock";
/// Environment variable selecting a worker name or kind.
pub const WORKER_ENV: &str = "BLOOD_ANYTHING_WORKER";

/// How to invoke the original function.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SourceLang {
    /// Run a Python function.
    Python,
    /// Run an executable using the JSONL case protocol.
    Cmd,
}

/// A project manifest loaded from `blood-anything.toml`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Manifest {
    /// The language or protocol used by the original.
    pub lang: SourceLang,
    /// Original source or executable path, relative to the project if needed.
    pub file: PathBuf,
    /// Function name, stored under `fn`.
    #[serde(rename = "fn")]
    pub func: String,
    /// Signature of the original and the port.
    pub sig: Sig,
    /// Optional default worker for this project.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub worker: Option<WorkerConfig>,
    /// Named worker profiles, selected by the CLI or environment.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub workers: BTreeMap<String, WorkerConfig>,
}

impl Manifest {
    /// Loads and validates a project's manifest.
    pub fn load(dir: &Path) -> Result<Self> {
        let path = dir.join(MANIFEST_FILE);
        let text = match fs::read_to_string(&path) {
            Ok(text) => text,
            Err(err) if err.kind() == ErrorKind::NotFound => bail!(
                "no {MANIFEST_FILE} in {}. Run `blood-anything init` or pass -C DIR",
                dir.display()
            ),
            Err(err) => return Err(err).with_context(|| format!("reading {}", path.display())),
        };
        let manifest: Self =
            toml::from_str(&text).with_context(|| format!("parsing {}", path.display()))?;
        manifest
            .validate()
            .with_context(|| format!("validating {}", path.display()))?;
        Ok(manifest)
    }

    /// Creates the project directory and writes a new manifest exclusively.
    pub fn create(&self, dir: &Path) -> Result<PathBuf> {
        self.validate()?;
        let data = toml::to_string_pretty(self)?;
        fs::create_dir_all(dir).with_context(|| format!("creating {}", dir.display()))?;
        let path = dir.join(MANIFEST_FILE);
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
            .with_context(|| format!("creating {} (it must not already exist)", path.display()))?;
        if let Err(error) = file.write_all(data.as_bytes()) {
            drop(file);
            let _ = fs::remove_file(&path);
            return Err(error).with_context(|| format!("writing {}", path.display()));
        }
        Ok(path)
    }

    /// Resolves the source file relative to the project directory.
    pub fn original_path(&self, dir: &Path) -> PathBuf {
        dir.join(&self.file)
    }

    fn validate(&self) -> Result<()> {
        ensure!(is_identifier(&self.func), "invalid function name {:?}", self.func);
        ensure!(!self.file.as_os_str().is_empty(), "original file path is empty");
        Ok(())
    }
}

/// A worker that compiles and runs Blood code.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WorkerConfig {
    /// `local` runs the `blood` compiler on this machine; `fake` only replays with no compiler.
    pub kind: WorkerKind,
    /// Path or name of the Blood executable (default: `blood`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub blood: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum WorkerKind {
    Local,
    Fake,
}

/// A resolved worker: where it came from and how it runs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedWorker {
    pub name: String,
    pub config: WorkerConfig,
    pub source: String,
}

impl ResolvedWorker {
    /// Resolves the worker for a project: CLI flag, environment, manifest default, then `local`.
    pub fn resolve(global: &Global, manifest: &Manifest) -> Result<Self> {
        let requested = global
            .worker
            .clone()
            .or_else(|| env::var(WORKER_ENV).ok().filter(|s| !s.is_empty()));
        if let Some(name) = requested {
            if name == "local" || name == "fake" {
                return Ok(Self {
                    name: name.clone(),
                    config: WorkerConfig {
                        kind: if name == "fake" {
                            WorkerKind::Fake
                        } else {
                            WorkerKind::Local
                        },
                        blood: None,
                    },
                    source: "command line or environment".into(),
                });
            }
            if let Some(config) = manifest.workers.get(&name) {
                return Ok(Self {
                    name,
                    config: config.clone(),
                    source: MANIFEST_FILE.into(),
                });
            }
            bail!("unknown worker {name:?}; expected local, fake, or a name from [workers]");
        }
        if let Some(config) = &manifest.worker {
            return Ok(Self {
                name: "default".into(),
                config: config.clone(),
                source: MANIFEST_FILE.into(),
            });
        }
        Ok(Self {
            name: "local".into(),
            config: WorkerConfig {
                kind: WorkerKind::Local,
                blood: None,
            },
            source: "default".into(),
        })
    }

    /// The Blood executable this worker runs.
    pub fn blood_program(&self) -> String {
        self.config
            .blood
            .clone()
            .or_else(|| env::var("BLOOD").ok().filter(|s| !s.is_empty()))
            .unwrap_or_else(|| "blood".into())
    }
}

/// The recording lock: binds a recording to the original source and signature.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Lock {
    /// SHA-256 of the original source bytes.
    pub original_sha256: String,
    /// SHA-256 of the driver that produced the recording.
    pub driver_sha256: String,
    /// The signature the recording was made against.
    pub sig: Sig,
    /// The seed used for sampling.
    pub seed: u64,
    /// Number of recorded cases.
    pub cases: usize,
    /// SHA-256 of the recording file.
    pub cases_sha256: String,
}

impl Lock {
    /// Builds a lock for a fresh recording.
    pub fn for_cases(
        cases: &[crate::model::Case],
        original_bytes: &[u8],
        sig: &Sig,
        driver: &[u8],
        seed: u64,
    ) -> Result<Self> {
        let mut text = String::new();
        for case in cases {
            text.push_str(&case.to_json_line()?);
            text.push('\n');
        }
        Ok(Self {
            original_sha256: sha256(original_bytes),
            driver_sha256: sha256(driver),
            sig: sig.clone(),
            seed,
            cases: cases.len(),
            cases_sha256: sha256(text.as_bytes()),
        })
    }

    /// Loads a lock file.
    pub fn load(path: &Path) -> Result<Self> {
        let text = fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
        serde_json::from_str(&text).with_context(|| format!("parsing {}", path.display()))
    }

    /// Saves a lock file.
    pub fn save(&self, path: &Path) -> Result<()> {
        let text = serde_json::to_string_pretty(self)?;
        fs::write(path, text).with_context(|| format!("writing {}", path.display()))?;
        Ok(())
    }
}

/// SHA-256 of bytes, as lowercase hex.
pub fn sha256(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    let digest = hasher.finalize();
    let mut out = String::with_capacity(64);
    for byte in digest {
        out.push_str(&format!("{byte:02x}"));
    }
    out
}

/// SHA-256 of every file under `dir`, in sorted path order, skipping `.DS_Store`.
pub fn tree_sha256(dir: &Path) -> Result<String> {
    let mut files = Vec::new();
    collect_files(dir, &mut files)?;
    files.sort();
    let mut hasher = Sha256::new();
    for path in files {
        let rel = path.strip_prefix(dir).unwrap_or(&path);
        hasher.update(rel.to_string_lossy().as_bytes());
        hasher.update([0]);
        let bytes = fs::read(&path).with_context(|| format!("reading {}", path.display()))?;
        hasher.update(&bytes);
        hasher.update([0]);
    }
    let digest = hasher.finalize();
    let mut out = String::with_capacity(64);
    for byte in digest {
        out.push_str(&format!("{byte:02x}"));
    }
    Ok(out)
}

fn collect_files(dir: &Path, out: &mut Vec<PathBuf>) -> Result<()> {
    if !dir.exists() {
        return Ok(());
    }
    for entry in fs::read_dir(dir).with_context(|| format!("listing {}", dir.display()))? {
        let entry = entry?;
        let path = entry.path();
        let name = entry.file_name();
        if name == ".DS_Store" {
            continue;
        }
        let ty = entry.file_type()?;
        if ty.is_dir() {
            collect_files(&path, out)?;
        } else if ty.is_file() {
            out.push(path);
        }
    }
    Ok(())
}

/// Implements `init`.
pub fn init(global: &Global, args: &InitArgs) -> Result<i32> {
    let dir = &args.dir;
    let lang = args.lang.unwrap_or(Lang::Python);
    let file = args
        .file
        .clone()
        .unwrap_or_else(|| match lang {
            Lang::Python => PathBuf::from("original.py"),
            Lang::Cmd => PathBuf::from("original.sh"),
        });
    let func = args
        .func
        .clone()
        .ok_or_else(|| anyhow!("--fn is required: the function to record"))?;
    let sig_text = args
        .sig
        .clone()
        .ok_or_else(|| anyhow!("--sig is required, e.g. \"(x: u64, y: u64) -> u64\""))?;
    let sig: Sig = sig_text.parse().context("invalid --sig")?;
    let manifest = Manifest {
        lang: match lang {
            Lang::Python => SourceLang::Python,
            Lang::Cmd => SourceLang::Cmd,
        },
        file: file.clone(),
        func,
        sig,
        worker: None,
        workers: BTreeMap::new(),
    };
    let path = manifest.create(dir)?;
    if global.json {
        println!(
            "{}",
            serde_json::json!({"ok": true, "manifest": path.display().to_string()})
        );
    } else {
        println!("wrote {}", path.display());
        println!();
        println!("next:");
        println!("  1. put the original function in {}", dir.join(&file).display());
        println!("  2. blood-anything -C {} record", dir.display());
        println!("  3. blood-anything -C {} scaffold", dir.display());
        println!("  4. write the port in {}/blood/src/port.blood", dir.display());
        println!("  5. blood-anything -C {} compare", dir.display());
    }
    Ok(crate::cli::EXIT_PASS)
}
