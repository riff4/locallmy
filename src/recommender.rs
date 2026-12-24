//! Model recommendation engine based on free disk space, compute capacity, and user intent.

use serde::{Deserialize, Serialize};

use crate::catalog::{ModelEntry, UseCase};
use crate::hardware::HardwareProfile;

/// Safety buffer kept free on disk so model downloads never fill the user's drive.
pub const DISK_SAFETY_MARGIN_GIB: f64 = 2.0;

/// Approximate disk space reserved for the `llama-server` runtime binary and shared libraries.
pub const RUNTIME_OVERHEAD_GIB: f64 = 0.25;

/// User-friendly label shown instead of quantization jargon.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FitTier {
    Fast,
    Recommended,
    MaxQuality,
}

impl FitTier {
    pub fn label_fr(&self) -> &'static str {
        match self {
            FitTier::Fast => "Rapide",
            FitTier::Recommended => "Recommandé pour votre PC",
            FitTier::MaxQuality => "Qualité max",
        }
    }
}

/// How the model will be placed across GPU and CPU memory.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExecutionMode {
    FullGpu,
    HybridOffload,
    CpuOnly,
}

impl ExecutionMode {
    pub fn label_fr(&self) -> &'static str {
        match self {
            ExecutionMode::FullGpu => "100 % sur votre carte graphique (rapide)",
            ExecutionMode::HybridOffload => "Hybride GPU + mémoire (équilibré)",
            ExecutionMode::CpuOnly => "Sur le processeur (modéré)",
        }
    }
}

/// Result of evaluating a model against the local hardware profile.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Recommendation {
    pub model: ModelEntry,
    pub tier: FitTier,
    pub execution_mode: ExecutionMode,
    pub estimated_tokens_per_sec: f64,
    pub estimated_words_per_sec: f64,
    pub estimated_speed_label: String,
    pub disk_usage_label: String,
    pub fit_score: u8,
    pub recommended_gpu_layers: u32,
    pub recommended_ctx: u32,
    pub is_calibrated: bool,
}

/// Reason why no model from the catalog could be recommended.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "reason", rename_all = "snake_case")]
pub enum CompatibilityIssue {
    InsufficientDisk {
        free_gib: f64,
        min_needed_gib: f64,
    },
    InsufficientMemory {
        available_gib: f64,
        min_needed_gib: f64,
    },
}

/// Top 1–3 curated profile cards alongside all compatible alternatives.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RecommendationBundle {
    pub profiles: Vec<Recommendation>,
    pub all_compatible: Vec<Recommendation>,
}

/// Evaluates a single model entry against `hardware` regardless of catalog ranking.
pub fn evaluate_model(
    hardware: &HardwareProfile,
    model: &ModelEntry,
    use_case: Option<UseCase>,
) -> Option<Recommendation> {
    evaluate_model_calibrated(hardware, model, use_case, 1.0)
}

/// Evaluates a single model entry using a live benchmark calibration factor.
pub fn evaluate_model_calibrated(
    hardware: &HardwareProfile,
    model: &ModelEntry,
    use_case: Option<UseCase>,
    calibration_factor: f64,
) -> Option<Recommendation> {
    let effective_mem = hardware.effective_model_memory_gib();
    let hybrid_mem = hardware.hybrid_memory_gib();

    let (execution_mode, recommended_gpu_layers, full_gpu, hybrid_offload) =
        if hardware.has_gpu_acceleration() && model.min_memory_gib <= effective_mem {
            (ExecutionMode::FullGpu, 99, true, false)
        } else if hardware.has_discrete_gpu() && model.min_memory_gib <= hybrid_mem {
            let vram = hardware.gpu_vram_gib.unwrap_or(0.0);
            let ratio = (vram / model.min_memory_gib.max(0.5)).clamp(0.25, 0.90);
            let ngl = (ratio * 40.0).round().clamp(15.0, 40.0) as u32;
            (ExecutionMode::HybridOffload, ngl, false, true)
        } else if !hardware.has_gpu_acceleration() && model.min_memory_gib <= effective_mem {
            (ExecutionMode::CpuOnly, 0, false, false)
        } else {
            return None;
        };

    let factor = calibration_factor.clamp(0.25, 4.0);
    let is_calibrated = (factor - 1.0).abs() > 0.02;
    let base_tps =
        hardware.estimate_tokens_per_sec(model.active_weight_gib(), full_gpu, hybrid_offload);
    let tps = (base_tps * factor).clamp(0.8, 250.0);
    let wps = (tps * 0.75).max(0.6);

    let speed_qual = match wps {
        w if w >= 25.0 => "Très fluide",
        w if w >= 12.0 => "Fluide",
        w if w >= 5.0 => "Confortable",
        _ => "Lent mais utilisable",
    };

    let estimated_speed_label = format!("~{wps:.0} mots/sec · {speed_qual}");
    let disk_usage_label = format!(
        "{:.1} Go sur vos {:.1} Go libres",
        model.disk_size_gib, hardware.free_disk_gib
    );

    let speed_component = (tps / 30.0).clamp(0.0, 1.0) * 24.0;
    let use_case_bonus = match use_case {
        Some(uc) if model.primary_use_case == uc => 12.0,
        Some(uc) if model.supports(uc) => 5.0,
        _ => 4.0,
    };
    let slow_penalty = if wps < 4.0 { 16.0 } else { 0.0 };
    let hybrid_penalty = if execution_mode == ExecutionMode::HybridOffload {
        8.0
    } else {
        0.0
    };
    let raw_score = (model.quality_score as f64 * 0.72) + speed_component + use_case_bonus
        - slow_penalty
        - hybrid_penalty;
    let fit_score = raw_score.round().clamp(1.0, 100.0) as u8;

    Some(Recommendation {
        model: model.clone(),
        tier: FitTier::Recommended,
        execution_mode,
        estimated_tokens_per_sec: (tps * 10.0).round() / 10.0,
        estimated_words_per_sec: (wps * 10.0).round() / 10.0,
        estimated_speed_label,
        disk_usage_label,
        fit_score,
        recommended_gpu_layers,
        recommended_ctx: model.recommended_ctx,
        is_calibrated,
    })
}

/// Selects and ranks compatible models from `catalog` for `hardware`.
pub fn recommend_models(
    hardware: &HardwareProfile,
    catalog: &[ModelEntry],
    use_case: Option<UseCase>,
) -> Result<RecommendationBundle, CompatibilityIssue> {
    recommend_models_calibrated(hardware, catalog, use_case, 1.0)
}

/// Selects and ranks compatible models using a live benchmark calibration factor.
pub fn recommend_models_calibrated(
    hardware: &HardwareProfile,
    catalog: &[ModelEntry],
    use_case: Option<UseCase>,
    calibration_factor: f64,
) -> Result<RecommendationBundle, CompatibilityIssue> {
    let required_overhead = DISK_SAFETY_MARGIN_GIB + RUNTIME_OVERHEAD_GIB;
    let usable_disk = (hardware.free_disk_gib - required_overhead).max(0.0);

    let min_disk = catalog
        .iter()
        .map(|m| m.disk_size_gib)
        .fold(f64::INFINITY, f64::min);
    let min_mem = catalog
        .iter()
        .map(|m| m.min_memory_gib)
        .fold(f64::INFINITY, f64::min);

    let mut disk_and_mem_ok: Vec<Recommendation> = catalog
        .iter()
        .filter(|m| m.disk_size_gib <= usable_disk)
        .filter_map(|m| evaluate_model_calibrated(hardware, m, use_case, calibration_factor))
        .collect();

    if disk_and_mem_ok.is_empty() {
        if usable_disk < min_disk {
            return Err(CompatibilityIssue::InsufficientDisk {
                free_gib: hardware.free_disk_gib,
                min_needed_gib: min_disk + required_overhead,
            });
        }
        return Err(CompatibilityIssue::InsufficientMemory {
            available_gib: hardware.effective_model_memory_gib(),
            min_needed_gib: min_mem,
        });
    }

    let mut candidates = if let Some(uc) = use_case {
        let filtered: Vec<Recommendation> = disk_and_mem_ok
            .iter()
            .filter(|r| r.model.supports(uc))
            .cloned()
            .collect();
        if filtered.is_empty() {
            disk_and_mem_ok.clone()
        } else {
            filtered
        }
    } else {
        disk_and_mem_ok.clone()
    };

    candidates.sort_by(|a, b| {
        b.fit_score
            .cmp(&a.fit_score)
            .then_with(|| b.model.quality_score.cmp(&a.model.quality_score))
    });

    let recommended_id = candidates[0].model.id.clone();

    let fast_id = candidates
        .iter()
        .filter(|r| {
            r.model.id != recommended_id
                && r.model.disk_size_gib < candidates[0].model.disk_size_gib
        })
        .max_by(|a, b| {
            a.estimated_tokens_per_sec
                .partial_cmp(&b.estimated_tokens_per_sec)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then_with(|| a.model.quality_score.cmp(&b.model.quality_score))
        })
        .map(|r| r.model.id.clone());

    let max_quality_id = candidates
        .iter()
        .filter(|r| {
            r.model.id != recommended_id
                && Some(r.model.id.as_str()) != fast_id.as_deref()
                && r.model.quality_score > candidates[0].model.quality_score
        })
        .max_by(|a, b| a.model.quality_score.cmp(&b.model.quality_score))
        .map(|r| r.model.id.clone());

    let mut profiles = Vec::new();
    if let Some(fid) = &fast_id
        && let Some(mut rec) = candidates.iter().find(|r| &r.model.id == fid).cloned()
    {
        rec.tier = FitTier::Fast;
        profiles.push(rec);
    }

    let mut main_rec = candidates[0].clone();
    main_rec.tier = FitTier::Recommended;
    profiles.push(main_rec);

    if let Some(qid) = &max_quality_id
        && let Some(mut rec) = candidates.iter().find(|r| &r.model.id == qid).cloned()
    {
        rec.tier = FitTier::MaxQuality;
        profiles.push(rec);
    }

    // Apply tier badges to `all_compatible` as well.
    disk_and_mem_ok.sort_by(|a, b| {
        b.fit_score
            .cmp(&a.fit_score)
            .then_with(|| b.model.quality_score.cmp(&a.model.quality_score))
    });
    for rec in &mut disk_and_mem_ok {
        if rec.model.id == recommended_id {
            rec.tier = FitTier::Recommended;
        } else if Some(rec.model.id.as_str()) == fast_id.as_deref() {
            rec.tier = FitTier::Fast;
        } else if Some(rec.model.id.as_str()) == max_quality_id.as_deref() {
            rec.tier = FitTier::MaxQuality;
        }
    }

    Ok(RecommendationBundle {
        profiles,
        all_compatible: disk_and_mem_ok,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::default_catalog;
    use crate::hardware::{ComputeBackend, GpuKind};

    fn sample_hardware(
        ram_gib: f64,
        disk_gib: f64,
        gpu_kind: GpuKind,
        vram: Option<f64>,
        backend: ComputeBackend,
        bw: f64,
    ) -> HardwareProfile {
        HardwareProfile {
            os: "linux".into(),
            os_version: "Ubuntu 24.04".into(),
            arch: "x86_64".into(),
            cpu_brand: "Test CPU".into(),
            cpu_physical_cores: 8,
            cpu_logical_cores: 8,
            total_ram_gib: ram_gib,
            available_ram_gib: ram_gib * 0.8,
            free_disk_gib: disk_gib,
            total_disk_gib: 512.0,
            storage_path: "/tmp".into(),
            gpus: vec![],
            gpu_kind,
            gpu_name: None,
            gpu_vram_gib: vram,
            recommended_backend: backend,
            estimated_memory_bandwidth_gbps: bw,
        }
    }

    #[test]
    fn blocks_when_disk_space_lacks_safety_margin() {
        let hw = sample_hardware(16.0, 2.3, GpuKind::None, None, ComputeBackend::Cpu, 38.0);
        let res = recommend_models(&hw, &default_catalog(), None);
        assert!(matches!(
            res,
            Err(CompatibilityIssue::InsufficientDisk { .. })
        ));
    }

    #[test]
    fn blocks_when_memory_is_too_low() {
        let hw = sample_hardware(1.0, 50.0, GpuKind::None, None, ComputeBackend::Cpu, 30.0);
        let res = recommend_models(&hw, &default_catalog(), None);
        assert!(matches!(
            res,
            Err(CompatibilityIssue::InsufficientMemory { .. })
        ));
    }

    #[test]
    fn recommends_cpu_models_on_modest_laptop() {
        let hw = sample_hardware(8.0, 40.0, GpuKind::None, None, ComputeBackend::Cpu, 38.0);
        let bundle = recommend_models(&hw, &default_catalog(), Some(UseCase::GeneralChat))
            .expect("should fit compact models");
        assert!(!bundle.profiles.is_empty());
        assert!(
            bundle
                .profiles
                .iter()
                .any(|r| r.tier == FitTier::Recommended)
        );
        assert!(
            bundle
                .profiles
                .iter()
                .all(|r| r.execution_mode == ExecutionMode::CpuOnly)
        );
    }

    #[test]
    fn enables_hybrid_offload_on_discrete_gpu_plus_ram() {
        let hw = sample_hardware(
            32.0,
            100.0,
            GpuKind::Nvidia,
            Some(8.0),
            ComputeBackend::Cuda,
            320.0,
        );
        let bundle = recommend_models(&hw, &default_catalog(), Some(UseCase::Coding))
            .expect("should fit coding models");
        assert!(
            bundle
                .all_compatible
                .iter()
                .any(|r| r.execution_mode == ExecutionMode::HybridOffload)
        );
        assert!(
            bundle
                .all_compatible
                .iter()
                .any(|r| r.execution_mode == ExecutionMode::FullGpu)
        );
    }

    #[test]
    fn ranks_multiple_tiers_on_high_memory_apple_silicon() {
        let hw = sample_hardware(
            32.0,
            120.0,
            GpuKind::AppleUnified,
            Some(32.0),
            ComputeBackend::Metal,
            200.0,
        );
        let bundle = recommend_models(&hw, &default_catalog(), Some(UseCase::DocumentSummary))
            .expect("should fit catalog");
        assert!(bundle.profiles.len() >= 2);
        assert!(
            bundle
                .profiles
                .iter()
                .any(|r| r.tier == FitTier::Recommended)
        );
        assert!(
            bundle
                .all_compatible
                .iter()
                .any(|r| r.model.id == "qwen3.8-27b")
        );
    }

    #[test]
    fn applies_calibration_factor_to_speed_estimates() {
        let hw = sample_hardware(16.0, 80.0, GpuKind::None, None, ComputeBackend::Cpu, 38.0);
        let catalog = default_catalog();
        let model = &catalog[0];

        let baseline = evaluate_model(&hw, model, None).unwrap();
        let faster = evaluate_model_calibrated(&hw, model, None, 1.5).unwrap();
        assert!(!baseline.is_calibrated);
        assert!(faster.is_calibrated);
        assert!(faster.estimated_tokens_per_sec > baseline.estimated_tokens_per_sec);
        assert!(faster.estimated_words_per_sec > baseline.estimated_words_per_sec);
    }
}
