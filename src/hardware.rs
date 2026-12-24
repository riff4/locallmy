//! Cross-platform hardware inspection primitives for `locallmy`.
//!
//! Uses `sysinfo` for CPU, RAM, and disk probing, combined with lightweight
//! vendor probes for GPU acceleration (Apple Silicon Metal, NVIDIA CUDA,
//! Linux DRM sysfs AMD/Intel Vulkan, and Windows VideoController fallback).

use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde::{Deserialize, Serialize};
use sysinfo::{Disks, System};

const GIB_BYTES: f64 = 1024.0 * 1024.0 * 1024.0;

/// Detected GPU acceleration class.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GpuKind {
    /// No dedicated or unified GPU accelerator detected (CPU-only fallback).
    None,
    /// Apple Silicon unified memory architecture.
    AppleUnified,
    /// Discrete NVIDIA GPU (CUDA).
    Nvidia,
    /// Discrete AMD GPU (ROCm / Vulkan).
    Amd,
    /// Discrete or high-capacity Intel GPU (Vulkan).
    Intel,
    /// Other GPU accelerator.
    Other,
}

/// Compute backend targeted when selecting the `llama.cpp` runtime binary.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ComputeBackend {
    Cpu,
    Metal,
    Cuda,
    Vulkan,
    Rocm,
}

impl ComputeBackend {
    pub fn as_str(&self) -> &'static str {
        match self {
            ComputeBackend::Cpu => "cpu",
            ComputeBackend::Metal => "metal",
            ComputeBackend::Cuda => "cuda",
            ComputeBackend::Vulkan => "vulkan",
            ComputeBackend::Rocm => "rocm",
        }
    }

    pub fn label_fr(&self) -> &'static str {
        match self {
            ComputeBackend::Cpu => "Processeur (CPU)",
            ComputeBackend::Metal => "Apple Silicon (Metal)",
            ComputeBackend::Cuda => "NVIDIA (CUDA)",
            ComputeBackend::Vulkan => "Carte graphique (Vulkan)",
            ComputeBackend::Rocm => "AMD (ROCm)",
        }
    }

    pub fn from_cli_str(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "cpu" => Some(ComputeBackend::Cpu),
            "metal" => Some(ComputeBackend::Metal),
            "cuda" => Some(ComputeBackend::Cuda),
            "vulkan" => Some(ComputeBackend::Vulkan),
            "rocm" => Some(ComputeBackend::Rocm),
            _ => None,
        }
    }
}

/// Information about a single detected GPU accelerator.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GpuInfo {
    pub name: String,
    pub kind: GpuKind,
    pub vram_gib: Option<f64>,
    pub estimated_bandwidth_gbps: f64,
    pub backend_hint: ComputeBackend,
}

/// Summary of the host machine's compute and storage capacity.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HardwareProfile {
    pub os: String,
    pub os_version: String,
    pub arch: String,
    pub cpu_brand: String,
    pub cpu_physical_cores: usize,
    pub cpu_logical_cores: usize,
    /// Total system RAM in GiB.
    pub total_ram_gib: f64,
    /// Currently available system RAM in GiB.
    pub available_ram_gib: f64,
    /// Free disk space at the target storage directory in GiB.
    pub free_disk_gib: f64,
    /// Total disk capacity at the target storage directory in GiB.
    pub total_disk_gib: f64,
    /// Path inspected for storage capacity.
    pub storage_path: String,
    /// All detected GPUs usable for acceleration.
    pub gpus: Vec<GpuInfo>,
    /// Primary GPU acceleration kind.
    pub gpu_kind: GpuKind,
    /// Display name of the primary GPU, if any.
    pub gpu_name: Option<String>,
    /// Dedicated GPU VRAM (or unified memory budget for Apple Silicon) in GiB.
    pub gpu_vram_gib: Option<f64>,
    /// Recommended inference backend for this machine.
    pub recommended_backend: ComputeBackend,
    /// Estimated effective memory bandwidth (GB/s) for token generation estimates.
    pub estimated_memory_bandwidth_gbps: f64,
}

impl HardwareProfile {
    /// Effective memory budget (in GiB) usable for fully loading a model.
    ///
    /// - Discrete GPU with VRAM: reserves a small display/driver buffer.
    /// - Apple Silicon unified memory: reserves ~25% for macOS.
    /// - CPU-only hosts: reserves ~28% of system RAM for the OS.
    pub fn effective_model_memory_gib(&self) -> f64 {
        match (&self.gpu_kind, self.gpu_vram_gib) {
            (GpuKind::Nvidia | GpuKind::Amd | GpuKind::Intel | GpuKind::Other, Some(vram))
                if vram > 0.0 =>
            {
                (vram - 0.5).max(vram * 0.88)
            }
            (GpuKind::AppleUnified, Some(unified)) if unified > 0.0 => unified * 0.75,
            (GpuKind::AppleUnified, None) => self.total_ram_gib * 0.75,
            _ => (self.total_ram_gib * 0.72).max(0.0),
        }
    }

    /// Combined GPU + system RAM budget (in GiB) usable in hybrid offload mode.
    pub fn hybrid_memory_gib(&self) -> f64 {
        match (&self.gpu_kind, self.gpu_vram_gib) {
            (GpuKind::Nvidia | GpuKind::Amd | GpuKind::Intel | GpuKind::Other, Some(vram))
                if vram > 0.0 =>
            {
                vram * 0.85 + self.total_ram_gib * 0.45
            }
            _ => self.effective_model_memory_gib(),
        }
    }

    /// Returns true if the host has hardware GPU acceleration available.
    pub fn has_gpu_acceleration(&self) -> bool {
        !matches!(self.gpu_kind, GpuKind::None)
    }

    /// Returns true if the host has a discrete GPU eligible for CPU+GPU hybrid offload.
    pub fn has_discrete_gpu(&self) -> bool {
        matches!(
            self.gpu_kind,
            GpuKind::Nvidia | GpuKind::Amd | GpuKind::Intel | GpuKind::Other
        ) && self.gpu_vram_gib.unwrap_or(0.0) > 0.0
    }

    /// Estimates token generation speed (tokens/sec) using a memory-bandwidth model.
    pub fn estimate_tokens_per_sec(
        &self,
        active_weight_gib: f64,
        full_gpu: bool,
        hybrid_offload: bool,
    ) -> f64 {
        let weight_gb = active_weight_gib.max(0.25);
        let efficiency = match self.recommended_backend {
            ComputeBackend::Cuda => 0.70,
            ComputeBackend::Metal => 0.65,
            ComputeBackend::Vulkan | ComputeBackend::Rocm => 0.55,
            ComputeBackend::Cpu => 0.40,
        };

        let raw = if full_gpu && self.has_gpu_acceleration() {
            (self.estimated_memory_bandwidth_gbps / weight_gb) * efficiency
        } else if hybrid_offload {
            ((38.0 * 1.35) / weight_gb) * 0.40
        } else {
            let cpu_ram_bw = estimated_cpu_bandwidth_gbps(self.cpu_logical_cores);
            (cpu_ram_bw / weight_gb) * 0.40
        };

        raw.clamp(0.8, 180.0)
    }

    /// Returns a plain-French summary of this machine for non-technical users.
    pub fn machine_summary_fr(&self) -> String {
        let mem = self.effective_model_memory_gib();
        if self.has_gpu_acceleration() {
            let gpu_label = self
                .gpu_name
                .as_deref()
                .unwrap_or(self.recommended_backend.label_fr());
            format!(
                "{gpu_label} détecté ({mem:.1} Go utilisables pour l'IA) · {:.1} Go libres sur disque",
                self.free_disk_gib
            )
        } else {
            format!(
                "Mode processeur ({} cœurs, {:.1} Go de RAM, {mem:.1} Go utilisables) · {:.1} Go libres sur disque",
                self.cpu_logical_cores, self.total_ram_gib, self.free_disk_gib
            )
        }
    }
}

/// Probes the current machine for CPU, memory, disk, and GPU capabilities.
pub fn detect_hardware(storage_path: &Path) -> HardwareProfile {
    let os = env::consts::OS.to_string();
    let arch = env::consts::ARCH.to_string();

    let os_version = System::long_os_version().ok().unwrap_or_else(|| os.clone());

    let (cpu_logical_cores, cpu_physical_cores, cpu_brand, total_ram_gib, available_ram_gib) =
        if let Ok(mut sys) = System::new() {
            sys.refresh_cpu_all();
            sys.refresh_memory();

            let logical = sys.cpus().len().max(1);
            let physical = System::physical_core_count().unwrap_or(logical).max(1);
            let brand = sys
                .cpus()
                .first()
                .map(|c| c.brand().trim().to_string())
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| format!("CPU {arch}"));

            let total = bytes_to_gib(sys.total_memory());
            let avail_raw = bytes_to_gib(sys.available_memory());
            let avail = if avail_raw > 0.0 {
                avail_raw
            } else {
                total * 0.70
            };
            (logical, physical, brand, total, avail)
        } else {
            let logical = std::thread::available_parallelism()
                .map(usize::from)
                .unwrap_or(1);
            (logical, logical, format!("CPU {arch}"), 0.0, 0.0)
        };

    let (free_disk_gib, total_disk_gib) = detect_disk_space_gib(storage_path);
    let gpus = detect_gpus(&os, &arch, &cpu_brand, total_ram_gib);

    let (gpu_kind, gpu_name, gpu_vram_gib, recommended_backend, estimated_memory_bandwidth_gbps) =
        if let Some(primary) = select_primary_gpu(&gpus) {
            (
                primary.kind,
                Some(primary.name.clone()),
                primary.vram_gib,
                primary.backend_hint,
                primary.estimated_bandwidth_gbps,
            )
        } else {
            (
                GpuKind::None,
                None,
                None,
                ComputeBackend::Cpu,
                estimated_cpu_bandwidth_gbps(cpu_logical_cores),
            )
        };

    HardwareProfile {
        os,
        os_version,
        arch,
        cpu_brand,
        cpu_physical_cores,
        cpu_logical_cores,
        total_ram_gib,
        available_ram_gib,
        free_disk_gib,
        total_disk_gib,
        storage_path: storage_path.display().to_string(),
        gpus,
        gpu_kind,
        gpu_name,
        gpu_vram_gib,
        recommended_backend,
        estimated_memory_bandwidth_gbps,
    }
}

fn bytes_to_gib(bytes: u64) -> f64 {
    bytes as f64 / GIB_BYTES
}

fn estimated_cpu_bandwidth_gbps(logical_cores: usize) -> f64 {
    if logical_cores >= 16 {
        45.0
    } else if logical_cores >= 8 {
        38.0
    } else {
        30.0
    }
}

fn select_primary_gpu(gpus: &[GpuInfo]) -> Option<&GpuInfo> {
    gpus.iter().max_by(|a, b| {
        let rank = |k: GpuKind| match k {
            GpuKind::Nvidia => 4,
            GpuKind::AppleUnified => 4,
            GpuKind::Amd => 3,
            GpuKind::Intel => 2,
            GpuKind::Other => 1,
            GpuKind::None => 0,
        };
        rank(a.kind).cmp(&rank(b.kind)).then_with(|| {
            a.vram_gib
                .unwrap_or(0.0)
                .partial_cmp(&b.vram_gib.unwrap_or(0.0))
                .unwrap_or(std::cmp::Ordering::Equal)
        })
    })
}

fn existing_canonical_ancestor(path: &Path) -> PathBuf {
    let mut candidate = if path.is_absolute() {
        path.to_path_buf()
    } else {
        env::current_dir()
            .map(|cwd| cwd.join(path))
            .unwrap_or_else(|_| path.to_path_buf())
    };

    while !candidate.exists() {
        if !candidate.pop() {
            return PathBuf::from("/");
        }
    }

    let canonical = fs::canonicalize(&candidate).unwrap_or(candidate);
    strip_windows_verbatim_prefix(canonical)
}

fn strip_windows_verbatim_prefix(path: PathBuf) -> PathBuf {
    #[cfg(windows)]
    {
        if let Some(raw) = path.to_str() {
            if let Some(unc) = raw.strip_prefix(r"\\?\UNC\") {
                return PathBuf::from(format!(r"\\{unc}"));
            }
            if let Some(stripped) = raw.strip_prefix(r"\\?\") {
                return PathBuf::from(stripped);
            }
        }
    }
    path
}

fn detect_disk_space_gib(storage_path: &Path) -> (f64, f64) {
    let target = existing_canonical_ancestor(storage_path);
    if let Ok(disks) = Disks::new_with_refreshed_list() {
        let best = disks
            .iter()
            .filter(|disk| target.starts_with(disk.mount_point()))
            .max_by_key(|disk| disk.mount_point().as_os_str().len());

        if let Some(disk) = best {
            return (
                bytes_to_gib(disk.available_space()),
                bytes_to_gib(disk.total_space()),
            );
        }
    }

    #[cfg(unix)]
    if let Some(space) = detect_disk_df_gib(&target) {
        return space;
    }

    (0.0, 0.0)
}

#[cfg(unix)]
fn detect_disk_df_gib(path: &Path) -> Option<(f64, f64)> {
    let output = Command::new("df").args(["-Pk"]).arg(path).output().ok()?;
    if !output.status.success() {
        return None;
    }
    let stdout = String::from_utf8_lossy(&output.stdout);
    let data_line = stdout.lines().nth(1)?;
    let cols: Vec<&str> = data_line.split_whitespace().collect();
    if cols.len() >= 4 {
        let total_kib = cols[1].parse::<u64>().ok()?;
        let avail_kib = cols[3].parse::<u64>().ok()?;
        return Some((
            avail_kib as f64 / (1024.0 * 1024.0),
            total_kib as f64 / (1024.0 * 1024.0),
        ));
    }
    None
}

fn detect_gpus(os: &str, arch: &str, cpu_brand: &str, total_ram_gib: f64) -> Vec<GpuInfo> {
    if os == "macos" && arch == "aarch64" {
        return vec![GpuInfo {
            name: format!("{cpu_brand} (Apple Silicon)"),
            kind: GpuKind::AppleUnified,
            vram_gib: Some(total_ram_gib),
            estimated_bandwidth_gbps: estimate_apple_bandwidth_gbps(cpu_brand),
            backend_hint: ComputeBackend::Metal,
        }];
    }

    let mut gpus = detect_nvidia_gpus();

    if os == "linux" {
        gpus.extend(detect_linux_drm_gpus());
    }

    if os == "windows" && gpus.is_empty() {
        gpus.extend(detect_windows_gpus());
    }

    gpus
}

/// Estimates unified memory bandwidth for Apple Silicon chips.
pub fn estimate_apple_bandwidth_gbps(cpu_brand: &str) -> f64 {
    let lower = cpu_brand.to_ascii_lowercase();
    if lower.contains("ultra") {
        800.0
    } else if lower.contains("max") {
        400.0
    } else if lower.contains("pro") {
        200.0
    } else if lower.contains("m4") || lower.contains("m5") {
        120.0
    } else {
        100.0
    }
}

/// Estimates memory bandwidth for NVIDIA GPUs based on model naming.
pub fn estimate_nvidia_bandwidth_gbps(name: &str) -> f64 {
    let upper = name.to_ascii_uppercase();
    if upper.contains("5090") || upper.contains("4090") {
        1000.0
    } else if upper.contains("5080") || upper.contains("4080") || upper.contains("3090") {
        760.0
    } else if upper.contains("5070") || upper.contains("4070") || upper.contains("3080") {
        504.0
    } else if upper.contains("4060") || upper.contains("3060") || upper.contains("3070") {
        320.0
    } else {
        240.0
    }
}

/// Parses CSV lines emitted by `nvidia-smi --query-gpu=name,memory.total --format=csv,noheader,nounits`.
pub fn parse_nvidia_smi_output(stdout: &str) -> Vec<GpuInfo> {
    stdout
        .lines()
        .filter_map(|line| {
            let line = line.trim();
            if line.is_empty() {
                return None;
            }
            let (name, mem) = line.rsplit_once(',')?;
            let vram_mib = mem.trim().parse::<f64>().ok()?;
            if vram_mib <= 0.0 {
                return None;
            }
            let name = name.trim().to_string();
            Some(GpuInfo {
                estimated_bandwidth_gbps: estimate_nvidia_bandwidth_gbps(&name),
                name,
                kind: GpuKind::Nvidia,
                vram_gib: Some(vram_mib / 1024.0),
                backend_hint: ComputeBackend::Cuda,
            })
        })
        .collect()
}

fn detect_nvidia_gpus() -> Vec<GpuInfo> {
    let Ok(output) = Command::new("nvidia-smi")
        .args([
            "--query-gpu=name,memory.total",
            "--format=csv,noheader,nounits",
        ])
        .output()
    else {
        return Vec::new();
    };
    if !output.status.success() {
        return Vec::new();
    }
    parse_nvidia_smi_output(&String::from_utf8_lossy(&output.stdout))
}

fn detect_linux_drm_gpus() -> Vec<GpuInfo> {
    let Ok(entries) = fs::read_dir("/sys/class/drm") else {
        return Vec::new();
    };

    let mut found = Vec::new();
    for entry in entries.flatten() {
        let fname = entry.file_name().to_string_lossy().into_owned();
        // Only match top-level cards like `card0`, `card1`, not `card0-DP-1`.
        if !fname.starts_with("card") || fname.contains('-') {
            continue;
        }
        let dev = entry.path().join("device");
        let Ok(vendor_raw) = fs::read_to_string(dev.join("vendor")) else {
            continue;
        };
        let vendor = vendor_raw.trim().to_ascii_lowercase();
        let (kind, default_name, bw) = match vendor.as_str() {
            "0x1002" => (GpuKind::Amd, "GPU AMD", 280.0),
            "0x8086" => (GpuKind::Intel, "GPU Intel", 200.0),
            _ => continue,
        };

        let vram_bytes = fs::read_to_string(dev.join("mem_info_vram_total"))
            .ok()
            .and_then(|s| s.trim().parse::<u64>().ok())
            .unwrap_or(0);
        let vram_gib = bytes_to_gib(vram_bytes);
        // Require at least 2 GiB dedicated VRAM so small iGPUs don't masquerade as discrete GPUs.
        if vram_gib < 2.0 {
            continue;
        }

        found.push(GpuInfo {
            name: format!("{default_name} ({vram_gib:.1} Go VRAM)"),
            kind,
            vram_gib: Some(vram_gib),
            estimated_bandwidth_gbps: bw,
            backend_hint: ComputeBackend::Vulkan,
        });
    }

    found
}

fn detect_windows_gpus() -> Vec<GpuInfo> {
    let Ok(output) = Command::new("powershell")
        .args([
            "-NoProfile",
            "-Command",
            "Get-CimInstance Win32_VideoController | Select-Object Name,AdapterRAM | ConvertTo-Json",
        ])
        .output()
    else {
        return Vec::new();
    };
    if !output.status.success() {
        return Vec::new();
    }

    let stdout = String::from_utf8_lossy(&output.stdout);
    let Ok(value) = serde_json::from_str::<serde_json::Value>(stdout.trim()) else {
        return Vec::new();
    };

    let items: Vec<&serde_json::Value> = match &value {
        serde_json::Value::Array(arr) => arr.iter().collect(),
        obj @ serde_json::Value::Object(_) => vec![obj],
        _ => Vec::new(),
    };

    let mut found = Vec::new();
    for item in items {
        let name = item
            .get("Name")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim();
        let ram_bytes = item.get("AdapterRAM").and_then(|v| v.as_u64()).unwrap_or(0);
        let vram_gib = bytes_to_gib(ram_bytes);
        if name.is_empty() || vram_gib < 2.0 {
            continue;
        }
        let lower = name.to_ascii_lowercase();
        let (kind, backend, bw) = if lower.contains("nvidia") {
            (
                GpuKind::Nvidia,
                ComputeBackend::Cuda,
                estimate_nvidia_bandwidth_gbps(name),
            )
        } else if lower.contains("amd") || lower.contains("radeon") {
            (GpuKind::Amd, ComputeBackend::Vulkan, 280.0)
        } else if lower.contains("intel") {
            (GpuKind::Intel, ComputeBackend::Vulkan, 200.0)
        } else {
            (GpuKind::Other, ComputeBackend::Vulkan, 160.0)
        };
        found.push(GpuInfo {
            name: name.to_string(),
            kind,
            vram_gib: Some(vram_gib),
            estimated_bandwidth_gbps: bw,
            backend_hint: backend,
        });
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_nvidia_smi_csv_output() {
        let sample = "\
NVIDIA GeForce RTX 4090, 24564
NVIDIA GeForce RTX 3060, 12288
";
        let gpus = parse_nvidia_smi_output(sample);
        assert_eq!(gpus.len(), 2);
        assert_eq!(gpus[0].name, "NVIDIA GeForce RTX 4090");
        assert_eq!(gpus[0].kind, GpuKind::Nvidia);
        assert_eq!(gpus[0].backend_hint, ComputeBackend::Cuda);
        assert!((gpus[0].vram_gib.unwrap() - 23.988).abs() < 0.05);
        assert_eq!(gpus[0].estimated_bandwidth_gbps, 1000.0);
        assert_eq!(gpus[1].estimated_bandwidth_gbps, 320.0);
    }

    #[test]
    fn estimates_apple_bandwidth_by_tier() {
        assert_eq!(estimate_apple_bandwidth_gbps("Apple M3 Ultra"), 800.0);
        assert_eq!(estimate_apple_bandwidth_gbps("Apple M3 Max"), 400.0);
        assert_eq!(estimate_apple_bandwidth_gbps("Apple M4 Pro"), 200.0);
        assert_eq!(estimate_apple_bandwidth_gbps("Apple M4"), 120.0);
        assert_eq!(estimate_apple_bandwidth_gbps("Apple M2"), 100.0);
    }

    #[test]
    fn discrete_gpu_computes_effective_and_hybrid_memory() {
        let hw = HardwareProfile {
            os: "linux".into(),
            os_version: "Ubuntu 24.04".into(),
            arch: "x86_64".into(),
            cpu_brand: "Test CPU".into(),
            cpu_physical_cores: 8,
            cpu_logical_cores: 16,
            total_ram_gib: 32.0,
            available_ram_gib: 24.0,
            free_disk_gib: 100.0,
            total_disk_gib: 500.0,
            storage_path: "/tmp".into(),
            gpus: vec![],
            gpu_kind: GpuKind::Nvidia,
            gpu_name: Some("RTX 4070".into()),
            gpu_vram_gib: Some(12.0),
            recommended_backend: ComputeBackend::Cuda,
            estimated_memory_bandwidth_gbps: 504.0,
        };
        assert!((hw.effective_model_memory_gib() - 11.5).abs() < 0.01);
        assert!(hw.hybrid_memory_gib() > hw.effective_model_memory_gib());
        assert!(hw.estimate_tokens_per_sec(5.0, true, false) > 30.0);
        assert!(hw.estimate_tokens_per_sec(5.0, false, false) < 10.0);
    }

    #[test]
    fn detects_current_host_hardware_sensibly() {
        let hw = detect_hardware(Path::new("."));
        assert!(hw.cpu_logical_cores >= 1);
        assert!(hw.total_ram_gib > 0.0);
        assert!(hw.free_disk_gib > 0.0);
    }
}
