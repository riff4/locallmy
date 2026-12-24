//! Local storage management for downloaded models, partial transfers, and the `llama.cpp` runtime.

use std::env;
use std::fs;
use std::path::{Path, PathBuf};

use directories::ProjectDirs;
use serde::{Deserialize, Serialize};

use crate::error::{LocallmyError, Result};
use crate::hardware::ComputeBackend;

const MODELS_DIR_NAME: &str = "models";
const RUNTIME_DIR_NAME: &str = "runtime";
const TMP_DIR_NAME: &str = "tmp";
const DOCUMENTS_DIR_NAME: &str = "documents";
const RUNTIME_METADATA_FILE: &str = "metadata.json";
const CATALOG_CACHE_FILE: &str = "catalog_cache.json";
const BENCHMARKS_FILE: &str = "benchmarks.json";

/// Metadata for a GGUF model file stored locally.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct InstalledModel {
    pub id: String,
    pub filename: String,
    pub path: PathBuf,
    pub size_bytes: u64,
    pub is_partial: bool,
}

/// Metadata recorded after installing a `llama.cpp` runtime release.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct InstalledRuntime {
    pub tag: String,
    pub backend: ComputeBackend,
    pub asset_name: String,
    pub sha256: Option<String>,
    pub binary_rel_path: String,
    pub size_bytes: u64,
}

/// Complete disk usage report for the `locallmy` data directory.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StorageSummary {
    pub data_dir: String,
    pub models_bytes: u64,
    pub partial_bytes: u64,
    pub runtime_bytes: u64,
    pub tmp_bytes: u64,
    pub documents_bytes: u64,
    pub total_bytes: u64,
    pub free_disk_gib: f64,
    pub installed_models: Vec<InstalledModel>,
    pub runtime: Option<InstalledRuntime>,
}

/// Manages files inside the `locallmy` local data directory.
#[derive(Debug, Clone)]
pub struct StorageManager {
    root: PathBuf,
}

impl StorageManager {
    /// Resolves the default user-scoped data directory (honors `LOCALLMY_DATA_DIR`).
    pub fn default_data_dir() -> PathBuf {
        if let Ok(custom) = env::var("LOCALLMY_DATA_DIR") {
            let trimmed = custom.trim();
            if !trimmed.is_empty() {
                return PathBuf::from(trimmed);
            }
        }

        if let Some(proj_dirs) = ProjectDirs::from("io", "riff4", "locallmy") {
            return proj_dirs.data_local_dir().to_path_buf();
        }

        PathBuf::from(".locallmy")
    }

    /// Initializes the storage manager and ensures core subdirectories exist.
    pub fn new(root: PathBuf) -> Result<Self> {
        let manager = Self { root };
        manager.ensure_dirs()?;
        Ok(manager)
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn models_dir(&self) -> PathBuf {
        self.root.join(MODELS_DIR_NAME)
    }

    pub fn runtime_dir(&self) -> PathBuf {
        self.root.join(RUNTIME_DIR_NAME)
    }

    pub fn tmp_dir(&self) -> PathBuf {
        self.root.join(TMP_DIR_NAME)
    }

    pub fn documents_dir(&self) -> PathBuf {
        self.root.join(DOCUMENTS_DIR_NAME)
    }

    pub fn catalog_cache_path(&self) -> PathBuf {
        self.root.join(CATALOG_CACHE_FILE)
    }

    pub fn benchmarks_path(&self) -> PathBuf {
        self.root.join(BENCHMARKS_FILE)
    }

    fn runtime_metadata_path(&self) -> PathBuf {
        self.runtime_dir().join(RUNTIME_METADATA_FILE)
    }

    pub fn ensure_dirs(&self) -> Result<()> {
        fs::create_dir_all(self.models_dir())?;
        fs::create_dir_all(self.runtime_dir())?;
        fs::create_dir_all(self.tmp_dir())?;
        fs::create_dir_all(self.documents_dir())?;
        Ok(())
    }

    /// Validates that an identifier is safe for use as a single filename stem (no path traversal).
    pub fn validate_safe_id(id: &str) -> Result<()> {
        if id.is_empty()
            || id.contains("..")
            || !id
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
        {
            return Err(LocallmyError::InvalidModelId(id.to_string()));
        }
        Ok(())
    }

    /// Returns the destination path for a completed model file.
    pub fn model_path(&self, model_id: &str) -> Result<PathBuf> {
        Self::validate_safe_id(model_id)?;
        Ok(self.models_dir().join(format!("{model_id}.gguf")))
    }

    /// Returns the temporary `.part` path used for resumable model downloads.
    pub fn model_part_path(&self, model_id: &str) -> Result<PathBuf> {
        Self::validate_safe_id(model_id)?;
        Ok(self.models_dir().join(format!("{model_id}.gguf.part")))
    }

    /// Returns true if a complete `.gguf` file exists for `model_id`.
    pub fn is_model_installed(&self, model_id: &str) -> bool {
        self.model_path(model_id)
            .ok()
            .and_then(|p| fs::metadata(p).ok())
            .is_some_and(|m| m.is_file() && m.len() > 0)
    }

    /// Lists all complete and partial model files present in `models/`.
    pub fn list_installed_models(&self) -> Result<Vec<InstalledModel>> {
        self.ensure_dirs()?;
        let mut items = Vec::new();
        for entry in fs::read_dir(self.models_dir())? {
            let entry = entry?;
            let path = entry.path();
            let Ok(meta) = entry.metadata() else {
                continue;
            };
            if !meta.is_file() {
                continue;
            }
            let filename = entry.file_name().to_string_lossy().into_owned();
            if let Some(id) = filename.strip_suffix(".gguf") {
                items.push(InstalledModel {
                    id: id.to_string(),
                    filename,
                    path,
                    size_bytes: meta.len(),
                    is_partial: false,
                });
            } else if let Some(id) = filename.strip_suffix(".gguf.part") {
                items.push(InstalledModel {
                    id: id.to_string(),
                    filename,
                    path,
                    size_bytes: meta.len(),
                    is_partial: true,
                });
            }
        }
        items.sort_by(|a, b| {
            a.id.cmp(&b.id)
                .then_with(|| a.is_partial.cmp(&b.is_partial))
        });
        Ok(items)
    }

    /// Reads runtime metadata if installed and verifies that the binary still exists on disk.
    pub fn installed_runtime(&self) -> Result<Option<InstalledRuntime>> {
        let meta_path = self.runtime_metadata_path();
        if !meta_path.is_file() {
            return Ok(None);
        }
        let content = fs::read_to_string(&meta_path)?;
        let meta: InstalledRuntime = match serde_json::from_str(&content) {
            Ok(m) => m,
            Err(_) => return Ok(None),
        };
        let bin_path = self.runtime_dir().join(&meta.binary_rel_path);
        if bin_path.is_file() {
            Ok(Some(meta))
        } else {
            Ok(None)
        }
    }

    /// Persists installed runtime metadata to `runtime/metadata.json`.
    pub fn save_runtime_metadata(&self, meta: &InstalledRuntime) -> Result<()> {
        self.ensure_dirs()?;
        let json = serde_json::to_string_pretty(meta)?;
        fs::write(self.runtime_metadata_path(), json)?;
        Ok(())
    }

    /// Returns the absolute path to the installed `llama-server` binary if present.
    pub fn runtime_binary_path(&self) -> Result<Option<PathBuf>> {
        Ok(self
            .installed_runtime()?
            .map(|meta| self.runtime_dir().join(meta.binary_rel_path)))
    }

    /// Deletes a model's `.gguf` and `.gguf.part` files and returns bytes freed.
    pub fn delete_model(&self, model_id: &str) -> Result<u64> {
        let full = self.model_path(model_id)?;
        let part = self.model_part_path(model_id)?;
        let mut freed = 0u64;

        for path in [full, part] {
            if path.is_file() {
                freed += fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
                fs::remove_file(&path)?;
            }
        }
        Ok(freed)
    }

    /// Removes the installed runtime directory and recreates it empty; returns bytes freed.
    pub fn delete_runtime(&self) -> Result<u64> {
        let dir = self.runtime_dir();
        let freed = dir_size_bytes(&dir);
        if dir.exists() {
            fs::remove_dir_all(&dir)?;
        }
        fs::create_dir_all(&dir)?;
        Ok(freed)
    }

    /// Removes all models, partial downloads, temporary files, and optionally the runtime.
    pub fn cleanup_all(&self, include_runtime: bool) -> Result<u64> {
        let mut freed = 0u64;

        let models_dir = self.models_dir();
        if models_dir.exists() {
            freed += dir_size_bytes(&models_dir);
            fs::remove_dir_all(&models_dir)?;
        }

        let tmp_dir = self.tmp_dir();
        if tmp_dir.exists() {
            freed += dir_size_bytes(&tmp_dir);
            fs::remove_dir_all(&tmp_dir)?;
        }

        let documents_dir = self.documents_dir();
        if documents_dir.exists() {
            freed += dir_size_bytes(&documents_dir);
            fs::remove_dir_all(&documents_dir)?;
        }

        if include_runtime {
            freed += self.delete_runtime()?;
        }

        self.ensure_dirs()?;
        Ok(freed)
    }

    /// Computes a full disk usage summary for the data directory.
    pub fn summary(&self, free_disk_gib: f64) -> Result<StorageSummary> {
        let installed_models = self.list_installed_models()?;
        let models_bytes: u64 = installed_models
            .iter()
            .filter(|m| !m.is_partial)
            .map(|m| m.size_bytes)
            .sum();
        let partial_bytes: u64 = installed_models
            .iter()
            .filter(|m| m.is_partial)
            .map(|m| m.size_bytes)
            .sum();
        let runtime_bytes = dir_size_bytes(&self.runtime_dir());
        let tmp_bytes = dir_size_bytes(&self.tmp_dir());
        let documents_bytes = dir_size_bytes(&self.documents_dir());
        let total_bytes =
            models_bytes + partial_bytes + runtime_bytes + tmp_bytes + documents_bytes;
        let runtime = self.installed_runtime()?;

        Ok(StorageSummary {
            data_dir: self.root.display().to_string(),
            models_bytes,
            partial_bytes,
            runtime_bytes,
            tmp_bytes,
            documents_bytes,
            total_bytes,
            free_disk_gib,
            installed_models,
            runtime,
        })
    }
}

/// Recursively calculates the total size in bytes of files inside `path`.
pub fn dir_size_bytes(path: &Path) -> u64 {
    let Ok(meta) = fs::symlink_metadata(path) else {
        return 0;
    };
    if meta.file_type().is_symlink() {
        return 0;
    }
    if meta.is_file() {
        return meta.len();
    }
    if !meta.is_dir() {
        return 0;
    }
    let Ok(entries) = fs::read_dir(path) else {
        return 0;
    };
    entries
        .flatten()
        .map(|entry| dir_size_bytes(&entry.path()))
        .sum()
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn rejects_path_traversal_ids() {
        let tmp = TempDir::new().unwrap();
        let storage = StorageManager::new(tmp.path().to_path_buf()).unwrap();
        assert!(storage.model_path("../secret").is_err());
        assert!(storage.model_path("foo/bar").is_err());
        assert!(storage.model_path("").is_err());
        assert!(storage.model_path("qwen3-8b").is_ok());
        assert!(storage.model_path("qwen2.5-coder-7b").is_ok());
    }

    #[test]
    fn tracks_deletes_and_cleans_models_and_runtime() {
        let tmp = TempDir::new().unwrap();
        let storage = StorageManager::new(tmp.path().to_path_buf()).unwrap();

        let model_path = storage.model_path("qwen3-0.6b").unwrap();
        let part_path = storage.model_part_path("qwen3-4b").unwrap();
        fs::write(&model_path, vec![1u8; 1024]).unwrap();
        fs::write(&part_path, vec![2u8; 512]).unwrap();

        let bin = storage.runtime_dir().join("llama-server");
        fs::write(&bin, vec![3u8; 2048]).unwrap();
        storage
            .save_runtime_metadata(&InstalledRuntime {
                tag: "b13638".into(),
                backend: ComputeBackend::Cpu,
                asset_name: "llama.tar.gz".into(),
                sha256: None,
                binary_rel_path: "llama-server".into(),
                size_bytes: 2048,
            })
            .unwrap();

        assert!(storage.is_model_installed("qwen3-0.6b"));
        assert!(!storage.is_model_installed("qwen3-4b"));
        let summary = storage.summary(50.0).unwrap();
        assert_eq!(summary.models_bytes, 1024);
        assert_eq!(summary.partial_bytes, 512);
        assert!(summary.runtime.is_some());

        let freed = storage.delete_model("qwen3-0.6b").unwrap();
        assert_eq!(freed, 1024);
        assert!(!storage.is_model_installed("qwen3-0.6b"));

        let cleaned = storage.cleanup_all(false).unwrap();
        assert_eq!(cleaned, 512);
        assert!(storage.runtime_binary_path().unwrap().is_some());

        let cleaned_rt = storage.delete_runtime().unwrap();
        assert!(cleaned_rt >= 2048);
        assert!(storage.runtime_binary_path().unwrap().is_none());
    }
}
