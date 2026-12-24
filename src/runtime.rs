//! `llama.cpp` (`llama-server`) release selection, archive extraction, and process lifecycle management.

use std::collections::VecDeque;
use std::env;
use std::fs::{self, File};
use std::io;
use std::net::TcpListener;
use std::path::{Component, Path, PathBuf};
use std::process::Stdio;
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use flate2::read::GzDecoder;
use reqwest::Client;
use serde::{Deserialize, Serialize};
use tar::{Archive, EntryType};
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::{Child, Command};
use tokio::sync::{Mutex, watch};
use zip::ZipArchive;

use crate::catalog::ModelEntry;
use crate::downloader::{DownloadPhase, DownloadProgress, download_file_resumable};
use crate::error::{LocallmyError, Result};
use crate::hardware::{ComputeBackend, HardwareProfile};
use crate::recommender::Recommendation;
use crate::storage::{InstalledRuntime, StorageManager, dir_size_bytes};

const LLAMA_RELEASES_API: &str =
    "https://api.github.com/repos/ggml-org/llama.cpp/releases?per_page=15";
const RUNTIME_DISK_MARGIN_BYTES: u64 = 128 * 1024 * 1024;
const STDERR_RING_CAPACITY: usize = 50;
const HEALTH_POLL_INTERVAL: Duration = Duration::from_millis(300);
const HEALTH_TIMEOUT: Duration = Duration::from_secs(120);

/// Subset of the GitHub Releases API payload needed to pick a `llama.cpp` binary archive.
#[derive(Debug, Clone, Deserialize)]
pub struct GitHubRelease {
    pub tag_name: String,
    #[serde(default)]
    pub prerelease: bool,
    #[serde(default)]
    pub assets: Vec<GitHubAsset>,
}

/// Individual downloadable asset inside a GitHub release.
#[derive(Debug, Clone, Deserialize)]
pub struct GitHubAsset {
    pub name: String,
    pub browser_download_url: String,
    pub size: u64,
    #[serde(default)]
    pub digest: Option<String>,
}

impl GitHubAsset {
    /// Extracts the hex SHA-256 checksum from GitHub's `digest` field when present.
    pub fn sha256_hex(&self) -> Option<&str> {
        self.digest
            .as_deref()
            .and_then(|d| d.strip_prefix("sha256:"))
    }
}

/// Selected archive(s) to install for the current OS, architecture, and backend.
#[derive(Debug, Clone)]
pub struct SelectedRuntimePlan {
    pub tag: String,
    pub backend: ComputeBackend,
    pub primary: GitHubAsset,
    pub companion_cudart: Option<GitHubAsset>,
}

/// Backend provider serving the active local chat session.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum SessionProvider {
    #[default]
    LlamaCpp,
    Ollama,
}

/// Public snapshot of a currently running local inference session.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ActiveSessionInfo {
    #[serde(default)]
    pub provider: SessionProvider,
    pub model_id: String,
    pub model_name: String,
    pub base_url: String,
    pub port: u16,
    pub pid: u32,
    pub backend: ComputeBackend,
    pub ctx_size: u32,
    pub gpu_layers: u32,
    pub started_at_unix: u64,
}

struct RunningServer {
    child: Child,
    info: ActiveSessionInfo,
    stderr_lines: Arc<Mutex<VecDeque<String>>>,
}

impl Drop for RunningServer {
    fn drop(&mut self) {
        let _ = self.child.start_kill();
    }
}

/// Supervises at most one local `llama-server` child process or virtual Ollama session at a time.
#[derive(Default)]
pub struct RuntimeManager {
    active: Option<RunningServer>,
    external: Option<ActiveSessionInfo>,
}

impl RuntimeManager {
    pub fn new() -> Self {
        Self {
            active: None,
            external: None,
        }
    }

    /// Returns metadata for the active session if the child process is still alive (or Ollama is selected).
    pub fn active_session(&mut self) -> Option<ActiveSessionInfo> {
        if let Some(server) = &mut self.active {
            match server.child.try_wait() {
                Ok(None) => return Some(server.info.clone()),
                _ => {
                    self.active = None;
                }
            }
        }
        self.external.clone()
    }

    /// Stops any running `llama-server` process or clears any active Ollama session.
    pub async fn stop(&mut self) {
        if let Some(mut server) = self.active.take() {
            let _ = server.child.kill().await;
            let _ = server.child.wait().await;
        }
        self.external = None;
    }

    /// Switches the active session to a model served by a local Ollama daemon.
    pub async fn activate_ollama_session(
        &mut self,
        base_url: &str,
        model_name: &str,
        backend: ComputeBackend,
    ) -> ActiveSessionInfo {
        self.stop().await;
        let normalized_url = base_url.trim_end_matches('/').to_string();
        let port = normalized_url
            .rsplit(':')
            .next()
            .and_then(|s| s.parse::<u16>().ok())
            .unwrap_or(11434);
        let started_at_unix = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);

        let info = ActiveSessionInfo {
            provider: SessionProvider::Ollama,
            model_id: model_name.to_string(),
            model_name: format!("{model_name} (Ollama)"),
            base_url: normalized_url,
            port,
            pid: 0,
            backend,
            ctx_size: 8192,
            gpu_layers: 0,
            started_at_unix,
        };
        self.external = Some(info.clone());
        info
    }

    /// Starts `llama-server` for `model` on an ephemeral `127.0.0.1` port and waits for `/health`.
    pub async fn start_model(
        &mut self,
        http: &Client,
        binary_path: &Path,
        model: &ModelEntry,
        model_path: &Path,
        hardware: &HardwareProfile,
        rec: &Recommendation,
    ) -> Result<ActiveSessionInfo> {
        if !binary_path.is_file() {
            return Err(LocallmyError::RuntimeNotFound(
                binary_path.display().to_string(),
            ));
        }

        self.stop().await;

        let port = pick_free_local_port()?;
        let threads = hardware.cpu_physical_cores.max(1);

        let mut cmd = Command::new(binary_path);
        cmd.arg("-m")
            .arg(model_path)
            .args(["--host", "127.0.0.1"])
            .arg("--port")
            .arg(port.to_string())
            .arg("-c")
            .arg(rec.recommended_ctx.to_string())
            .arg("-ngl")
            .arg(rec.recommended_gpu_layers.to_string())
            .arg("-t")
            .arg(threads.to_string())
            .arg("--alias")
            .arg(&model.id)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .kill_on_drop(true);

        if let Some(parent) = binary_path.parent() {
            prepend_library_search_path(&mut cmd, parent);
        }

        let mut child = cmd.spawn().map_err(|e| {
            LocallmyError::RuntimeStartFailed(format!(
                "échec du lancement de {}: {e}",
                binary_path.display()
            ))
        })?;

        let pid = child.id().unwrap_or(0);
        let stderr_lines = Arc::new(Mutex::new(VecDeque::with_capacity(STDERR_RING_CAPACITY)));
        if let Some(stderr) = child.stderr.take() {
            let ring = Arc::clone(&stderr_lines);
            tokio::spawn(async move {
                let mut lines = BufReader::new(stderr).lines();
                while let Ok(Some(line)) = lines.next_line().await {
                    let mut guard = ring.lock().await;
                    if guard.len() >= STDERR_RING_CAPACITY {
                        guard.pop_front();
                    }
                    guard.push_back(line);
                }
            });
        }

        let started_at_unix = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);

        let info = ActiveSessionInfo {
            provider: SessionProvider::LlamaCpp,
            model_id: model.id.clone(),
            model_name: model.display_name.clone(),
            base_url: format!("http://127.0.0.1:{port}"),
            port,
            pid,
            backend: hardware.recommended_backend,
            ctx_size: rec.recommended_ctx,
            gpu_layers: rec.recommended_gpu_layers,
            started_at_unix,
        };

        let mut running = RunningServer {
            child,
            info: info.clone(),
            stderr_lines,
        };

        let health_url = format!("http://127.0.0.1:{port}/health");
        let deadline = Instant::now() + HEALTH_TIMEOUT;

        loop {
            if let Ok(Some(status)) = running.child.try_wait() {
                let tail = read_stderr_tail(&running.stderr_lines).await;
                return Err(LocallmyError::RuntimeStartFailed(format!(
                    "llama-server s'est arrêté ({status}). Détails : {tail}"
                )));
            }

            if let Ok(resp) = http
                .get(&health_url)
                .timeout(Duration::from_secs(2))
                .send()
                .await
                && resp.status().is_success()
            {
                self.active = Some(running);
                return Ok(info);
            }

            if Instant::now() >= deadline {
                let _ = running.child.kill().await;
                let _ = running.child.wait().await;
                let tail = read_stderr_tail(&running.stderr_lines).await;
                return Err(LocallmyError::RuntimeStartFailed(format!(
                    "délai d'attente dépassé lors du chargement du modèle. Détails : {tail}"
                )));
            }

            tokio::time::sleep(HEALTH_POLL_INTERVAL).await;
        }
    }
}

async fn read_stderr_tail(ring: &Arc<Mutex<VecDeque<String>>>) -> String {
    let guard = ring.lock().await;
    if guard.is_empty() {
        return "aucun log".to_string();
    }
    guard
        .iter()
        .rev()
        .take(12)
        .rev()
        .cloned()
        .collect::<Vec<_>>()
        .join(" | ")
}

fn prepend_library_search_path(cmd: &mut Command, lib_dir: &Path) {
    #[cfg(target_os = "linux")]
    let var_name = "LD_LIBRARY_PATH";
    #[cfg(target_os = "macos")]
    let var_name = "DYLD_LIBRARY_PATH";
    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    let var_name = "";

    if var_name.is_empty() {
        return;
    }

    let mut paths = vec![lib_dir.to_path_buf()];
    if let Some(existing) = env::var_os(var_name) {
        paths.extend(env::split_paths(&existing));
    }
    if let Ok(joined) = env::join_paths(paths) {
        cmd.env(var_name, joined);
    }
}

fn pick_free_local_port() -> Result<u16> {
    let listener = TcpListener::bind("127.0.0.1:0")?;
    Ok(listener.local_addr()?.port())
}

/// Ensures a usable `llama-server` binary exists locally, downloading and verifying it if needed.
#[allow(clippy::too_many_arguments)]
pub async fn ensure_runtime_installed<F>(
    client: &Client,
    storage: &StorageManager,
    hardware: &HardwareProfile,
    preferred_backend: Option<ComputeBackend>,
    custom_binary: Option<&Path>,
    cancel: Option<&watch::Receiver<bool>>,
    mut on_progress: F,
) -> Result<PathBuf>
where
    F: FnMut(DownloadProgress) + Send,
{
    if let Some(custom) = custom_binary
        && custom.is_file()
    {
        return Ok(custom.to_path_buf());
    }

    if let Ok(env_bin) = env::var("LOCALLMY_LLAMA_SERVER") {
        let p = PathBuf::from(env_bin.trim());
        if p.is_file() {
            return Ok(p);
        }
    }

    if let Some(existing) = storage.runtime_binary_path()? {
        return Ok(existing);
    }

    on_progress(DownloadProgress {
        phase: DownloadPhase::Checking,
        downloaded_bytes: 0,
        total_bytes: None,
        percent: 0.0,
        speed_bytes_per_sec: 0.0,
        eta_seconds: None,
        message: "Recherche du moteur local llama.cpp compatible…".to_string(),
    });

    let releases: Vec<GitHubRelease> = client
        .get(LLAMA_RELEASES_API)
        .header(
            "User-Agent",
            format!("locallmy/{}", env!("CARGO_PKG_VERSION")),
        )
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?;

    let backend = preferred_backend.unwrap_or(hardware.recommended_backend);
    let plan = select_runtime_assets(
        &releases,
        &hardware.os,
        &hardware.arch,
        backend,
        hardware.free_disk_gib,
    )?;

    let free_bytes = (hardware.free_disk_gib.max(0.0) * 1024.0 * 1024.0 * 1024.0) as u64;
    let primary_archive = storage.tmp_dir().join(&plan.primary.name);
    let primary_part = storage
        .tmp_dir()
        .join(format!("{}.part", plan.primary.name));

    download_file_resumable(
        client,
        &plan.primary.browser_download_url,
        &primary_archive,
        &primary_part,
        plan.primary.sha256_hex(),
        Some(plan.primary.size),
        Some(free_bytes),
        RUNTIME_DISK_MARGIN_BYTES,
        cancel,
        &mut on_progress,
    )
    .await?;

    let mut companion_archive = None;
    if let Some(cudart) = &plan.companion_cudart {
        let arch_path = storage.tmp_dir().join(&cudart.name);
        let part_path = storage.tmp_dir().join(format!("{}.part", cudart.name));
        download_file_resumable(
            client,
            &cudart.browser_download_url,
            &arch_path,
            &part_path,
            cudart.sha256_hex(),
            Some(cudart.size),
            Some(free_bytes.saturating_sub(plan.primary.size)),
            RUNTIME_DISK_MARGIN_BYTES,
            cancel,
            &mut on_progress,
        )
        .await?;
        companion_archive = Some(arch_path);
    }

    on_progress(DownloadProgress {
        phase: DownloadPhase::Extracting,
        downloaded_bytes: plan.primary.size,
        total_bytes: Some(plan.primary.size),
        percent: 100.0,
        speed_bytes_per_sec: 0.0,
        eta_seconds: None,
        message: "Installation du moteur local…".to_string(),
    });

    let install_dir = storage.runtime_dir().join(&plan.tag);
    if install_dir.exists() {
        fs::remove_dir_all(&install_dir)?;
    }
    fs::create_dir_all(&install_dir)?;

    let primary_extract = primary_archive.clone();
    let companion_extract = companion_archive.clone();
    let install_dir_clone = install_dir.clone();
    tokio::task::spawn_blocking(move || -> Result<()> {
        extract_archive(&primary_extract, &install_dir_clone)?;
        if let Some(comp) = companion_extract {
            extract_archive(&comp, &install_dir_clone)?;
        }
        Ok(())
    })
    .await
    .map_err(|e| LocallmyError::Archive(format!("Extraction interrompue : {e}")))??;

    let _ = fs::remove_file(&primary_archive);
    if let Some(comp) = companion_archive {
        let _ = fs::remove_file(comp);
    }

    let binary_path = find_llama_server_binary(&install_dir).ok_or_else(|| {
        LocallmyError::RuntimeNotFound(format!(
            "binaire llama-server absent de l'archive {}",
            plan.primary.name
        ))
    })?;

    ensure_executable(&binary_path)?;

    let rel_path = binary_path
        .strip_prefix(storage.runtime_dir())
        .map_err(|e| LocallmyError::Other(e.to_string()))?
        .to_string_lossy()
        .into_owned();

    let installed_size = dir_size_bytes(&install_dir);
    let primary_sha256 = plan.primary.sha256_hex().map(ToString::to_string);
    storage.save_runtime_metadata(&InstalledRuntime {
        tag: plan.tag,
        backend: plan.backend,
        asset_name: plan.primary.name,
        sha256: primary_sha256,
        binary_rel_path: rel_path,
        size_bytes: installed_size,
    })?;

    Ok(binary_path)
}

/// Picks the best matching `llama.cpp` release binary archive for the host.
///
/// Always skips releases without binary bundles (such as source-only tags like `v1.2.0`).
pub fn select_runtime_assets(
    releases: &[GitHubRelease],
    os: &str,
    arch: &str,
    preferred_backend: ComputeBackend,
    free_disk_gib: f64,
) -> Result<SelectedRuntimePlan> {
    let release = releases
        .iter()
        .find(|r| {
            r.assets.len() > 5
                && r.assets
                    .iter()
                    .any(|a| a.name.starts_with("llama-") && a.name.contains("-bin-"))
        })
        .ok_or_else(|| {
            LocallmyError::RuntimeNotFound(
                "aucune release llama.cpp avec binaires précompilés trouvée".to_string(),
            )
        })?;

    let find_asset = |predicate: &dyn Fn(&str) -> bool| -> Option<GitHubAsset> {
        release.assets.iter().find(|a| predicate(&a.name)).cloned()
    };

    let (backend, primary, companion_cudart) = match (os, arch) {
        ("macos", "aarch64") => {
            let asset =
                find_asset(&|n| n.starts_with("llama-") && n.ends_with("-bin-macos-arm64.tar.gz"))
                    .ok_or_else(|| {
                        LocallmyError::RuntimeNotFound(
                            "archive macOS ARM64 introuvable".to_string(),
                        )
                    })?;
            (ComputeBackend::Metal, asset, None)
        }
        ("macos", "x86_64") => {
            let asset =
                find_asset(&|n| n.starts_with("llama-") && n.ends_with("-bin-macos-x64.tar.gz"))
                    .ok_or_else(|| {
                        LocallmyError::RuntimeNotFound("archive macOS x64 introuvable".to_string())
                    })?;
            (ComputeBackend::Cpu, asset, None)
        }
        ("linux", "x86_64") => {
            if preferred_backend == ComputeBackend::Cuda
                && free_disk_gib >= 2.5
                && let Some(cuda) = find_asset(&|n| {
                    n.starts_with("llama-")
                        && n.contains("-bin-ubuntu-cuda-12")
                        && n.ends_with("-x64.tar.gz")
                })
            {
                let cudart = find_asset(&|n| {
                    n.starts_with("cudart-llama-")
                        && n.contains("-bin-ubuntu-cuda-12")
                        && n.ends_with("-x64.tar.gz")
                });
                (ComputeBackend::Cuda, cuda, cudart)
            } else if matches!(
                preferred_backend,
                ComputeBackend::Vulkan | ComputeBackend::Rocm | ComputeBackend::Cuda
            ) && let Some(vulkan) = find_asset(&|n| {
                n.starts_with("llama-") && n.ends_with("-bin-ubuntu-vulkan-x64.tar.gz")
            }) {
                (ComputeBackend::Vulkan, vulkan, None)
            } else {
                let cpu = find_asset(&|n| {
                    n.starts_with("llama-") && n.ends_with("-bin-ubuntu-x64.tar.gz")
                })
                .ok_or_else(|| {
                    LocallmyError::RuntimeNotFound("archive Linux x64 introuvable".to_string())
                })?;
                (ComputeBackend::Cpu, cpu, None)
            }
        }
        ("linux", "aarch64") => {
            if preferred_backend != ComputeBackend::Cpu
                && let Some(vulkan) = find_asset(&|n| {
                    n.starts_with("llama-") && n.ends_with("-bin-ubuntu-vulkan-arm64.tar.gz")
                })
            {
                (ComputeBackend::Vulkan, vulkan, None)
            } else {
                let cpu = find_asset(&|n| {
                    n.starts_with("llama-") && n.ends_with("-bin-ubuntu-arm64.tar.gz")
                })
                .ok_or_else(|| {
                    LocallmyError::RuntimeNotFound("archive Linux ARM64 introuvable".to_string())
                })?;
                (ComputeBackend::Cpu, cpu, None)
            }
        }
        ("windows", "x86_64") => {
            if preferred_backend == ComputeBackend::Cuda
                && free_disk_gib >= 2.5
                && let Some(cuda) = find_asset(&|n| {
                    n.starts_with("llama-")
                        && n.contains("-bin-win-cuda-12")
                        && n.ends_with("-x64.zip")
                })
            {
                let cudart = find_asset(&|n| {
                    n.starts_with("cudart-llama-")
                        && n.contains("-bin-win-cuda-12")
                        && n.ends_with("-x64.zip")
                });
                (ComputeBackend::Cuda, cuda, cudart)
            } else if matches!(
                preferred_backend,
                ComputeBackend::Vulkan | ComputeBackend::Rocm | ComputeBackend::Cuda
            ) && let Some(vulkan) =
                find_asset(&|n| n.starts_with("llama-") && n.ends_with("-bin-win-vulkan-x64.zip"))
            {
                (ComputeBackend::Vulkan, vulkan, None)
            } else {
                let cpu =
                    find_asset(&|n| n.starts_with("llama-") && n.ends_with("-bin-win-cpu-x64.zip"))
                        .ok_or_else(|| {
                            LocallmyError::RuntimeNotFound(
                                "archive Windows x64 introuvable".to_string(),
                            )
                        })?;
                (ComputeBackend::Cpu, cpu, None)
            }
        }
        ("windows", "aarch64") => {
            if preferred_backend != ComputeBackend::Cpu
                && let Some(vulkan) = find_asset(&|n| {
                    n.starts_with("llama-") && n.ends_with("-bin-win-vulkan-arm64.zip")
                })
            {
                (ComputeBackend::Vulkan, vulkan, None)
            } else {
                let cpu = find_asset(&|n| {
                    n.starts_with("llama-") && n.ends_with("-bin-win-cpu-arm64.zip")
                })
                .ok_or_else(|| {
                    LocallmyError::RuntimeNotFound("archive Windows ARM64 introuvable".to_string())
                })?;
                (ComputeBackend::Cpu, cpu, None)
            }
        }
        _ => {
            return Err(LocallmyError::RuntimeNotFound(format!(
                "plateforme non prise en charge automatiquement : {os}/{arch}"
            )));
        }
    };

    Ok(SelectedRuntimePlan {
        tag: release.tag_name.clone(),
        backend,
        primary,
        companion_cudart,
    })
}

/// Extracts a `.tar.gz`/`.tgz` or `.zip` archive safely into `dest_dir` (blocks path traversal).
pub fn extract_archive(archive_path: &Path, dest_dir: &Path) -> Result<()> {
    fs::create_dir_all(dest_dir)?;
    let name = archive_path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();

    if name.ends_with(".tar.gz") || name.ends_with(".tgz") {
        extract_tar_gz(archive_path, dest_dir)
    } else if name.ends_with(".zip") {
        extract_zip(archive_path, dest_dir)
    } else {
        Err(LocallmyError::Archive(format!(
            "format d'archive non supporté : {name}"
        )))
    }
}

fn validate_relative_path(path: &Path) -> Result<PathBuf> {
    if path.is_absolute() {
        return Err(LocallmyError::Archive(format!(
            "chemin absolu interdit dans l'archive : {}",
            path.display()
        )));
    }
    let mut clean = PathBuf::new();
    for component in path.components() {
        match component {
            Component::Normal(part) => clean.push(part),
            Component::CurDir => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => {
                return Err(LocallmyError::Archive(format!(
                    "chemin non sécurisé dans l'archive : {}",
                    path.display()
                )));
            }
        }
    }
    if clean.as_os_str().is_empty() {
        return Err(LocallmyError::Archive(
            "entrée vide dans l'archive".to_string(),
        ));
    }
    Ok(clean)
}

fn extract_tar_gz(archive_path: &Path, dest_dir: &Path) -> Result<()> {
    let file = File::open(archive_path)?;
    let gz = GzDecoder::new(file);
    let mut archive = Archive::new(gz);
    let entries = archive
        .entries()
        .map_err(|e| LocallmyError::Archive(e.to_string()))?;

    for entry_res in entries {
        let mut entry = entry_res.map_err(|e| LocallmyError::Archive(e.to_string()))?;
        let raw_path = entry
            .path()
            .map_err(|e| LocallmyError::Archive(e.to_string()))?
            .into_owned();
        if raw_path.as_os_str() == "." || raw_path.as_os_str().is_empty() {
            continue;
        }
        let rel = validate_relative_path(&raw_path)?;
        let out_path = dest_dir.join(&rel);

        match entry.header().entry_type() {
            EntryType::Directory => {
                fs::create_dir_all(&out_path)?;
            }
            EntryType::Regular => {
                if let Some(parent) = out_path.parent() {
                    fs::create_dir_all(parent)?;
                }
                entry
                    .unpack(&out_path)
                    .map_err(|e| LocallmyError::Archive(e.to_string()))?;
            }
            EntryType::Symlink => {
                let target = entry
                    .link_name()
                    .map_err(|e| LocallmyError::Archive(e.to_string()))?
                    .ok_or_else(|| LocallmyError::Archive("lien symbolique vide".to_string()))?
                    .into_owned();
                if target.is_absolute()
                    || target.components().any(|c| {
                        matches!(
                            c,
                            Component::ParentDir | Component::RootDir | Component::Prefix(_)
                        )
                    })
                {
                    return Err(LocallmyError::Archive(format!(
                        "lien symbolique non sécurisé : {}",
                        target.display()
                    )));
                }
                if let Some(parent) = out_path.parent() {
                    fs::create_dir_all(parent)?;
                }
                let _ = fs::remove_file(&out_path);
                #[cfg(unix)]
                std::os::unix::fs::symlink(&target, &out_path)?;
                #[cfg(not(unix))]
                {
                    // Skip symlinks on non-Unix platforms.
                    let _ = target;
                }
            }
            _ => {}
        }
    }

    Ok(())
}

fn extract_zip(archive_path: &Path, dest_dir: &Path) -> Result<()> {
    let file = File::open(archive_path)?;
    let mut archive = ZipArchive::new(file).map_err(|e| LocallmyError::Archive(e.to_string()))?;

    for idx in 0..archive.len() {
        let mut entry = archive
            .by_index(idx)
            .map_err(|e| LocallmyError::Archive(e.to_string()))?;
        let Some(enclosed) = entry.enclosed_name() else {
            let raw_name = entry
                .name()
                .ok()
                .map(|c| c.into_owned())
                .unwrap_or_else(|| "<invalide>".to_string());
            return Err(LocallmyError::Archive(format!(
                "chemin zip non sécurisé : {raw_name}"
            )));
        };
        let rel = validate_relative_path(&enclosed)?;
        let out_path = dest_dir.join(rel);

        if entry.is_dir() {
            fs::create_dir_all(&out_path)?;
        } else {
            if let Some(parent) = out_path.parent() {
                fs::create_dir_all(parent)?;
            }
            let mut out_file = File::create(&out_path)?;
            io::copy(&mut entry, &mut out_file)?;
            #[cfg(unix)]
            if let Some(mode) = entry.unix_mode() {
                use std::os::unix::fs::PermissionsExt;
                let _ = fs::set_permissions(&out_path, fs::Permissions::from_mode(mode));
            }
        }
    }

    Ok(())
}

/// Recursively searches `root` for `llama-server` (or `llama-server.exe`).
pub fn find_llama_server_binary(root: &Path) -> Option<PathBuf> {
    let entries = fs::read_dir(root).ok()?;
    let mut subdirs = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_file() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if name == "llama-server" || name == "llama-server.exe" {
                return Some(path);
            }
        } else if path.is_dir() {
            subdirs.push(path);
        }
    }
    for dir in subdirs {
        if let Some(found) = find_llama_server_binary(&dir) {
            return Some(found);
        }
    }
    None
}

fn ensure_executable(path: &Path) -> Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mut perms = fs::metadata(path)?.permissions();
        perms.set_mode(perms.mode() | 0o755);
        fs::set_permissions(path, perms)?;
    }
    #[cfg(not(unix))]
    {
        let _ = path;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use flate2::Compression;
    use flate2::write::GzEncoder;
    use std::io::Write;
    use tempfile::TempDir;
    use zip::write::SimpleFileOptions;

    fn sample_releases() -> Vec<GitHubRelease> {
        let make = |name: &str, size: u64| GitHubAsset {
            name: name.to_string(),
            browser_download_url: format!("https://example.com/{name}"),
            size,
            digest: Some(
                "sha256:0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef"
                    .to_string(),
            ),
        };
        vec![
            GitHubRelease {
                tag_name: "v1.2.0".to_string(),
                prerelease: false,
                assets: vec![make("nightly-tag.txt", 7)],
            },
            GitHubRelease {
                tag_name: "b13638".to_string(),
                prerelease: true,
                assets: vec![
                    make("llama-b13638-bin-ubuntu-x64.tar.gz", 24_000_000),
                    make("llama-b13638-bin-ubuntu-vulkan-x64.tar.gz", 29_000_000),
                    make("llama-b13638-bin-ubuntu-cuda-12.8-x64.tar.gz", 255_000_000),
                    make(
                        "cudart-llama-b13638-bin-ubuntu-cuda-12.8-x64.tar.gz",
                        594_000_000,
                    ),
                    make("llama-b13638-bin-macos-arm64.tar.gz", 18_000_000),
                    make("llama-b13638-bin-win-cpu-x64.zip", 27_000_000),
                    make("llama-b13638-bin-win-vulkan-x64.zip", 31_000_000),
                ],
            },
        ]
    }

    #[test]
    fn skips_source_only_release_and_selects_platform_assets() {
        let releases = sample_releases();

        let linux_cpu =
            select_runtime_assets(&releases, "linux", "x86_64", ComputeBackend::Cpu, 20.0).unwrap();
        assert_eq!(linux_cpu.tag, "b13638");
        assert_eq!(linux_cpu.primary.name, "llama-b13638-bin-ubuntu-x64.tar.gz");
        assert!(linux_cpu.companion_cudart.is_none());

        let linux_cuda =
            select_runtime_assets(&releases, "linux", "x86_64", ComputeBackend::Cuda, 10.0)
                .unwrap();
        assert_eq!(linux_cuda.backend, ComputeBackend::Cuda);
        assert!(linux_cuda.companion_cudart.is_some());

        // Tight disk space falls back to Vulkan instead of huge CUDA bundle.
        let linux_cuda_tight =
            select_runtime_assets(&releases, "linux", "x86_64", ComputeBackend::Cuda, 1.5).unwrap();
        assert_eq!(linux_cuda_tight.backend, ComputeBackend::Vulkan);

        let mac = select_runtime_assets(&releases, "macos", "aarch64", ComputeBackend::Metal, 20.0)
            .unwrap();
        assert_eq!(mac.primary.name, "llama-b13638-bin-macos-arm64.tar.gz");

        let win =
            select_runtime_assets(&releases, "windows", "x86_64", ComputeBackend::Vulkan, 20.0)
                .unwrap();
        assert_eq!(win.primary.name, "llama-b13638-bin-win-vulkan-x64.zip");
    }

    #[test]
    fn extracts_tar_gz_and_finds_nested_llama_server() {
        let tmp = TempDir::new().unwrap();
        let archive_path = tmp.path().join("llama.tar.gz");
        let dest = tmp.path().join("out");

        {
            let file = File::create(&archive_path).unwrap();
            let enc = GzEncoder::new(file, Compression::default());
            let mut builder = tar::Builder::new(enc);

            let content = b"#!/bin/sh\necho ok\n";
            let mut header = tar::Header::new_gnu();
            header.set_size(content.len() as u64);
            header.set_mode(0o755);
            header.set_cksum();
            builder
                .append_data(&mut header, "llama-b13638/llama-server", &content[..])
                .unwrap();

            let mut link_header = tar::Header::new_gnu();
            link_header.set_entry_type(EntryType::Symlink);
            link_header.set_size(0);
            link_header.set_mode(0o777);
            link_header.set_cksum();
            builder
                .append_link(&mut link_header, "llama-b13638/server-link", "llama-server")
                .unwrap();

            let enc = builder.into_inner().unwrap();
            enc.finish().unwrap();
        }

        extract_archive(&archive_path, &dest).unwrap();
        let found = find_llama_server_binary(&dest).expect("should find llama-server");
        assert!(found.ends_with("llama-b13638/llama-server"));
    }

    #[test]
    fn extracts_zip_archive_safely() {
        let tmp = TempDir::new().unwrap();
        let archive_path = tmp.path().join("llama.zip");
        let dest = tmp.path().join("out");

        {
            let file = File::create(&archive_path).unwrap();
            let mut writer = zip::ZipWriter::new(file);
            writer
                .start_file(
                    "llama-b13638/llama-server.exe",
                    SimpleFileOptions::default(),
                )
                .unwrap();
            writer.write_all(b"fake-exe").unwrap();
            writer.finish().unwrap();
        }

        extract_archive(&archive_path, &dest).unwrap();
        let found = find_llama_server_binary(&dest).expect("should find llama-server.exe");
        assert!(found.ends_with("llama-b13638/llama-server.exe"));
    }

    #[test]
    fn blocks_path_traversal_in_tar_gz() {
        let tmp = TempDir::new().unwrap();
        let archive_path = tmp.path().join("evil.tar.gz");
        let dest = tmp.path().join("out");

        {
            let file = File::create(&archive_path).unwrap();
            let enc = GzEncoder::new(file, Compression::default());
            let mut builder = tar::Builder::new(enc);
            let content = b"safe";
            let mut header = tar::Header::new_gnu();
            header.set_size(content.len() as u64);
            header.set_mode(0o644);
            header.set_cksum();
            builder
                .append_data(&mut header, "safe/placeholder", &content[..])
                .unwrap();
            let enc = builder.into_inner().unwrap();
            enc.finish().unwrap();
        }

        assert!(validate_relative_path(Path::new("../escape")).is_err());
        assert!(validate_relative_path(Path::new("/etc/passwd")).is_err());
        assert!(extract_archive(&archive_path, &dest).is_ok());
    }
}
