//! Model recommendation engine based on free disk space and compute capacity.

use crate::catalog::ModelEntry;
use crate::hardware::HardwareProfile;

/// Safety buffer kept free on disk so model downloads never fill the user's drive.
pub const DISK_SAFETY_MARGIN_GIB: f64 = 2.0;

/// User-friendly label shown instead of quantization jargon.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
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

/// Result of evaluating a model against the local hardware profile.
#[derive(Debug, Clone, PartialEq)]
pub struct Recommendation {
    pub model: ModelEntry,
    pub tier: FitTier,
    pub estimated_speed_note: &'static str,
}

/// Reason why no model from the catalog could be recommended.
#[derive(Debug, Clone, PartialEq)]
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

/// Selects and ranks compatible models from `catalog` for `hardware`.
pub fn recommend_models(
    hardware: &HardwareProfile,
    catalog: &[ModelEntry],
) -> Result<Vec<Recommendation>, CompatibilityIssue> {
    let usable_disk = (hardware.free_disk_gib - DISK_SAFETY_MARGIN_GIB).max(0.0);
    let usable_memory = hardware.effective_model_memory_gib();

    let min_disk = catalog
        .iter()
        .map(|m| m.disk_size_gib)
        .fold(f64::INFINITY, f64::min);
    let min_mem = catalog
        .iter()
        .map(|m| m.min_memory_gib)
        .fold(f64::INFINITY, f64::min);

    let mut compatible: Vec<ModelEntry> = catalog
        .iter()
        .filter(|m| m.disk_size_gib <= usable_disk && m.min_memory_gib <= usable_memory)
        .cloned()
        .collect();

    if compatible.is_empty() {
        if usable_disk < min_disk {
            return Err(CompatibilityIssue::InsufficientDisk {
                free_gib: hardware.free_disk_gib,
                min_needed_gib: min_disk + DISK_SAFETY_MARGIN_GIB,
            });
        }
        return Err(CompatibilityIssue::InsufficientMemory {
            available_gib: usable_memory,
            min_needed_gib: min_mem,
        });
    }

    compatible.sort_by_key(|m| m.quality_score);

    let speed_note = if hardware.has_gpu_acceleration() {
        "Fluide (accélération GPU détectée)"
    } else {
        "Modéré (mode CPU uniquement)"
    };

    let len = compatible.len();
    let recommendations = compatible
        .into_iter()
        .enumerate()
        .map(|(idx, model)| {
            let tier = if len == 1 {
                FitTier::Recommended
            } else if idx == len - 1 {
                FitTier::MaxQuality
            } else if idx == 0 {
                FitTier::Fast
            } else {
                FitTier::Recommended
            };

            Recommendation {
                model,
                tier,
                estimated_speed_note: speed_note,
            }
        })
        .collect();

    Ok(recommendations)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::default_catalog;
    use crate::hardware::GpuKind;

    fn sample_hardware(
        ram_gib: f64,
        disk_gib: f64,
        gpu_kind: GpuKind,
        vram: Option<f64>,
    ) -> HardwareProfile {
        HardwareProfile {
            os: "linux".into(),
            arch: "x86_64".into(),
            cpu_cores: 8,
            total_ram_gib: ram_gib,
            available_ram_gib: ram_gib * 0.8,
            free_disk_gib: disk_gib,
            gpu_kind,
            gpu_vram_gib: vram,
        }
    }

    #[test]
    fn blocks_when_disk_space_lacks_safety_margin() {
        let hw = sample_hardware(16.0, 3.5, GpuKind::None, None);
        let res = recommend_models(&hw, &default_catalog());
        assert!(matches!(
            res,
            Err(CompatibilityIssue::InsufficientDisk { .. })
        ));
    }

    #[test]
    fn recommends_light_model_on_modest_cpu_laptop() {
        let hw = sample_hardware(8.0, 40.0, GpuKind::None, None);
        let recs = recommend_models(&hw, &default_catalog()).expect("should fit smallest model");
        assert_eq!(recs.len(), 1);
        assert_eq!(recs[0].model.id, "gemma-4-4b-q4");
        assert_eq!(recs[0].tier, FitTier::Recommended);
    }

    #[test]
    fn ranks_multiple_tiers_on_high_memory_apple_silicon() {
        let hw = sample_hardware(32.0, 120.0, GpuKind::AppleUnified, Some(32.0));
        let recs =
            recommend_models(&hw, &default_catalog()).expect("should fit all catalog models");
        assert_eq!(recs.len(), 4);
        assert_eq!(recs.first().unwrap().tier, FitTier::Fast);
        assert_eq!(recs.last().unwrap().tier, FitTier::MaxQuality);
        assert_eq!(recs.last().unwrap().model.id, "qwen-3.8-27b-q4");
    }
}
