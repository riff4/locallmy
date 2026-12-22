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
    println!("Système         : {} ({})", hw.os_version, hw.arch);
    println!(
        "CPU             : {} ({} cœurs logiques)",
        hw.cpu_brand, hw.cpu_logical_cores
    );
    println!("RAM totale      : {:.1} GiB", hw.total_ram_gib);
    println!("Disque libre    : {:.1} GiB", hw.free_disk_gib);
    println!("Backend         : {}", hw.recommended_backend.label_fr());
    println!("Résumé          : {}\n", hw.machine_summary_fr());

    let catalog = default_catalog();
    match recommend_models(&hw, &catalog, None) {
        Ok(bundle) => {
            println!("Profils recommandés pour votre machine :");
            for rec in bundle.profiles {
                println!(
                    "  • [{}] {} — {} | {} | {}",
                    rec.tier.label_fr(),
                    rec.model.display_name,
                    rec.disk_usage_label,
                    rec.estimated_speed_label,
                    rec.execution_mode.label_fr()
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
