//! Hardware inspection primitives for `locallmy`.
//!
//! This initial implementation relies only on the Rust standard library and
//! lightweight OS probes so the project builds out of the box with zero
//! external dependencies. Dedicated crates (`sysinfo`, native GPU APIs) can
//! replace the probe internals without changing [`HardwareProfile`].

use std::env;
use std::fs;
use std::path::Path;
use std::process::Command;
use std::thread;

/// Detected GPU acceleration class.
#[derive(Debug, Clone, PartialEq)]
pub enum GpuKind {
    /// No dedicated or unified GPU accelerator detected (CPU-only fallback).
    None,
    /// Apple Silicon unified memory architecture.
    AppleUnified,
    /// Discrete NVIDIA GPU (CUDA).
    Nvidia,
    /// Discrete AMD GPU (ROCm / Vulkan).
    Amd,
    /// Other GPU accelerator (Intel Arc, Vulkan, etc.).
    Other,
}

/// Summary of the host machine's compute and storage capacity.
#[derive(Debug, Clone, PartialEq)]
pub struct HardwareProfile {
    pub os: String,
    pub arch: String,
    pub cpu_cores: usize,
    /// Total system RAM in GiB.
    pub total_ram_gib: f64,
    /// Currently available system RAM in GiB.
    pub available_ram_gib: f64,
    /// Free disk space at the target storage directory in GiB.
    pub free_disk_gib: f64,
    pub gpu_kind: GpuKind,
    /// Dedicated GPU VRAM (or unified memory budget for Apple Silicon) in GiB.
    pub gpu_vram_gib: Option<f64>,
}

impl HardwareProfile {
    /// Effective memory budget (in GiB) usable for loading model weights.
    ///
    /// - If a discrete GPU with VRAM is present, returns VRAM (with CPU offload
    ///   as a future refinement).
    /// - On Apple Silicon unified memory, reserves ~25% for macOS.
    /// - On CPU-only hosts, reserves ~25% of system RAM for the OS.
    pub fn effective_model_memory_gib(&self) -> f64 {
        match (&self.gpu_kind, self.gpu_vram_gib) {
            (GpuKind::Nvidia | GpuKind::Amd | GpuKind::Other, Some(vram)) if vram > 0.0 => vram,
            (GpuKind::AppleUnified, Some(unified)) if unified > 0.0 => unified * 0.75,
            (GpuKind::AppleUnified, None) => self.total_ram_gib * 0.75,
            _ => (self.total_ram_gib * 0.75).max(0.0),
        }
    }

    /// Returns true if the host has hardware GPU acceleration available.
    pub fn has_gpu_acceleration(&self) -> bool {
        !matches!(self.gpu_kind, GpuKind::None)
    }
}

/// Probes the current machine for CPU, memory, disk, and GPU basics.
pub fn detect_hardware(storage_path: &Path) -> HardwareProfile {
    let os = env::consts::OS.to_string();
    let arch = env::consts::ARCH.to_string();
    let cpu_cores = thread::available_parallelism()
        .map(usize::from)
        .unwrap_or(1);

    let (total_ram_gib, available_ram_gib) = detect_ram_gib(&os);
    let free_disk_gib = detect_free_disk_gib(storage_path);
    let (gpu_kind, gpu_vram_gib) = detect_gpu(&os, &arch, total_ram_gib);

    HardwareProfile {
        os,
        arch,
        cpu_cores,
        total_ram_gib,
        available_ram_gib,
        free_disk_gib,
        gpu_kind,
        gpu_vram_gib,
    }
}

fn detect_ram_gib(os: &str) -> (f64, f64) {
    if os == "linux"
        && let Ok(meminfo) = fs::read_to_string("/proc/meminfo")
    {
        let total_kib = parse_meminfo_kib(&meminfo, "MemTotal:");
        let avail_kib = parse_meminfo_kib(&meminfo, "MemAvailable:");
        let total = total_kib
            .map(|k| k as f64 / (1024.0 * 1024.0))
            .unwrap_or(0.0);
        let avail = avail_kib
            .map(|k| k as f64 / (1024.0 * 1024.0))
            .unwrap_or(total);
        return (total, avail);
    }

    if os == "macos"
        && let Ok(output) = Command::new("sysctl").args(["-n", "hw.memsize"]).output()
        && output.status.success()
        && let Ok(bytes) = String::from_utf8_lossy(&output.stdout)
            .trim()
            .parse::<u64>()
    {
        let total = bytes as f64 / (1024.0 * 1024.0 * 1024.0);
        return (total, total * 0.75);
    }

    (0.0, 0.0)
}

fn parse_meminfo_kib(content: &str, key: &str) -> Option<u64> {
    content.lines().find_map(|line| {
        let rest = line.strip_prefix(key)?;
        rest.split_whitespace().next()?.parse::<u64>().ok()
    })
}

fn detect_free_disk_gib(path: &Path) -> f64 {
    if let Ok(output) = Command::new("df").args(["-Pk"]).arg(path).output()
        && output.status.success()
    {
        let stdout = String::from_utf8_lossy(&output.stdout);
        if let Some(data_line) = stdout.lines().nth(1) {
            let cols: Vec<&str> = data_line.split_whitespace().collect();
            if cols.len() >= 4
                && let Ok(avail_kib) = cols[3].parse::<u64>()
            {
                return avail_kib as f64 / (1024.0 * 1024.0);
            }
        }
    }
    0.0
}

fn detect_gpu(os: &str, arch: &str, total_ram_gib: f64) -> (GpuKind, Option<f64>) {
    if os == "macos" && arch == "aarch64" {
        return (GpuKind::AppleUnified, Some(total_ram_gib));
    }

    if let Ok(output) = Command::new("nvidia-smi")
        .args(["--query-gpu=memory.total", "--format=csv,noheader,nounits"])
        .output()
        && output.status.success()
    {
        let stdout = String::from_utf8_lossy(&output.stdout);
        let total_mib: f64 = stdout
            .lines()
            .filter_map(|line| line.trim().parse::<f64>().ok())
            .sum();
        if total_mib > 0.0 {
            return (GpuKind::Nvidia, Some(total_mib / 1024.0));
        }
    }

    (GpuKind::None, None)
}
