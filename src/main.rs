use std::path::Path;

use locallmy::catalog::default_catalog;
use locallmy::hardware::detect_hardware;
use locallmy::recommender::{CompatibilityIssue, recommend_models};

fn main() {
    println!(
        "locallmy v{} — Analyse matérielle locale\n",
        env!("CARGO_PKG_VERSION")
    );

    let hw = detect_hardware(Path::new("."));
    println!("Système         : {} ({})", hw.os, hw.arch);
    println!("Cœurs CPU       : {}", hw.cpu_cores);
    println!("RAM totale      : {:.1} GiB", hw.total_ram_gib);
    println!("Disque libre    : {:.1} GiB", hw.free_disk_gib);
    println!(
        "GPU / VRAM      : {:?}{}",
        hw.gpu_kind,
        hw.gpu_vram_gib
            .map(|v| format!(" ({v:.1} GiB)"))
            .unwrap_or_default()
    );
    println!(
        "Budget mémoire  : {:.1} GiB utilisables pour un modèle\n",
        hw.effective_model_memory_gib()
    );

    let catalog = default_catalog();
    match recommend_models(&hw, &catalog) {
        Ok(recommendations) => {
            println!("Modèles compatibles pour votre machine :");
            for rec in recommendations {
                println!(
                    "  • [{}] {} — {:.1} Go sur disque | {}",
                    rec.tier.label_fr(),
                    rec.model.display_name,
                    rec.model.disk_size_gib,
                    rec.estimated_speed_note
                );
                println!("    {}", rec.model.summary);
            }
        }
        Err(CompatibilityIssue::InsufficientDisk {
            free_gib,
            min_needed_gib,
        }) => {
            println!(
                "Espace disque insuffisant ({free_gib:.1} GiB libres). Il faut au moins {min_needed_gib:.1} GiB (marge de sécurité incluse)."
            );
        }
        Err(CompatibilityIssue::InsufficientMemory {
            available_gib,
            min_needed_gib,
        }) => {
            println!(
                "Mémoire disponible insuffisante ({available_gib:.1} GiB utilisables, minimum requis : {min_needed_gib:.1} GiB)."
            );
        }
    }
}
