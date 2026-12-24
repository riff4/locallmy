use std::io::{self, BufRead, Write};
use std::path::PathBuf;
use std::time::Instant;

use clap::{Parser, Subcommand};
use futures_util::StreamExt;
use reqwest::Client;
use serde_json::json;

use locallmy::benchmark::{
    load_calibration, parse_openai_sse_delta, record_benchmark, run_live_benchmark,
    save_calibration,
};
use locallmy::catalog::{
    DEFAULT_CATALOG_MANIFEST_URL, UseCase, find_model_by_id, load_catalog_with_cache,
    refresh_remote_catalog,
};
use locallmy::downloader::{download_file_resumable, format_eta_fr};
use locallmy::error::{LocallmyError, Result};
use locallmy::hardware::{ComputeBackend, detect_hardware};
use locallmy::ollama::{
    normalize_ollama_url, parse_ollama_model_id, probe_ollama, resolve_ollama_url,
};
use locallmy::recommender::{
    CompatibilityIssue, evaluate_model_calibrated, recommend_models_calibrated,
};
use locallmy::runtime::{RuntimeManager, ensure_runtime_installed};
use locallmy::server::{AppState, serve};
use locallmy::storage::StorageManager;
use locallmy::updater::{apply_update, check_for_update, cleanup_old_binary_on_startup};

const DEFAULT_UI_PORT: u16 = 4141;
const MODEL_DISK_MARGIN_BYTES: u64 = 512 * 1024 * 1024;

#[derive(Parser)]
#[command(
    name = "locallmy",
    version,
    about = "Testez les meilleurs LLMs open-source en local, sans jargon, après analyse de votre PC."
)]
struct Cli {
    /// Dossier local de stockage des modèles et du moteur llama.cpp.
    #[arg(long, global = true, env = "LOCALLMY_DATA_DIR")]
    data_dir: Option<PathBuf>,

    /// Forcer un backend matériel (auto, cpu, vulkan, cuda, metal, rocm).
    #[arg(long, global = true, default_value = "auto")]
    backend: String,

    /// Chemin vers un binaire llama-server déjà installé.
    #[arg(long, global = true, env = "LOCALLMY_LLAMA_SERVER")]
    llama_server_path: Option<PathBuf>,

    /// URL du manifeste JSON distant du catalogue de modèles.
    #[arg(long, global = true, env = "LOCALLMY_CATALOG_URL")]
    catalog_url: Option<String>,

    /// URL du serveur Ollama local (optionnel).
    #[arg(long, global = true, env = "LOCALLMY_OLLAMA_URL")]
    ollama_url: Option<String>,

    #[command(subcommand)]
    command: Option<Commands>,
}

#[derive(Subcommand)]
enum Commands {
    /// Lancer l'interface Web locale zéro-jargon (action par défaut).
    Ui {
        #[arg(long, default_value_t = DEFAULT_UI_PORT)]
        port: u16,
        #[arg(long)]
        no_open: bool,
    },
    /// Analyser l'espace disque, la RAM, le CPU, le GPU et Ollama.
    Scan {
        #[arg(long)]
        json: bool,
    },
    /// Lister les modèles recommandés et compatibles pour cette machine.
    Models {
        #[arg(long, default_value = "general")]
        use_case: String,
        #[arg(long)]
        all: bool,
        #[arg(long)]
        json: bool,
    },
    /// Actualiser le catalogue JSON distant sans réinstaller l'application.
    CatalogRefresh {
        #[arg(long)]
        url: Option<String>,
    },
    /// Lancer un mini-benchmark réel (tokens/sec & temps au premier token).
    Benchmark {
        /// Modèle du catalogue ou référence `ollama:<nom>`.
        model_id: Option<String>,
    },
    /// Vérifier (et installer avec --apply) les mises à jour de locallmy.
    Update {
        #[arg(long)]
        apply: bool,
    },
    /// Télécharger, vérifier (SHA-256) et lancer un modèle en local (supporte `ollama:<nom>`).
    Run {
        model_id: String,
        /// Garder seulement le serveur local ouvert sans boucle de chat CLI.
        #[arg(long)]
        server_only: bool,
    },
    /// Afficher l'espace disque utilisé par locallmy.
    Storage {
        #[arg(long)]
        json: bool,
    },
    /// Supprimer un modèle ou tout nettoyer pour libérer l'espace disque.
    Clean {
        #[arg(long)]
        model: Option<String>,
        #[arg(long)]
        all: bool,
        #[arg(long)]
        include_runtime: bool,
    },
}

#[tokio::main]
async fn main() {
    cleanup_old_binary_on_startup();
    if let Err(err) = run_cli().await {
        eprintln!("Erreur : {err}");
        std::process::exit(1);
    }
}

async fn run_cli() -> Result<()> {
    let cli = Cli::parse();
    let data_dir = cli
        .data_dir
        .unwrap_or_else(StorageManager::default_data_dir);
    let storage = StorageManager::new(data_dir)?;
    let preferred_backend = if cli.backend.eq_ignore_ascii_case("auto") {
        None
    } else {
        ComputeBackend::from_cli_str(&cli.backend)
    };
    let manifest_url = cli
        .catalog_url
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| DEFAULT_CATALOG_MANIFEST_URL.to_string());
    let ollama_url = cli
        .ollama_url
        .as_deref()
        .and_then(normalize_ollama_url)
        .unwrap_or_else(resolve_ollama_url);

    let (catalog, catalog_meta) = load_catalog_with_cache(&storage, &manifest_url);
    let calibration = load_calibration(&storage);
    let hw = detect_hardware(storage.root());
    let client = Client::builder()
        .user_agent(format!("locallmy/{}", env!("CARGO_PKG_VERSION")))
        .build()?;

    match cli.command.unwrap_or(Commands::Ui {
        port: DEFAULT_UI_PORT,
        no_open: false,
    }) {
        Commands::Ui { port, no_open } => {
            let ollama = probe_ollama(&client, &ollama_url).await;
            let state = AppState::with_options(
                storage,
                hw,
                catalog,
                catalog_meta,
                manifest_url,
                ollama,
                ollama_url,
                preferred_backend,
                cli.llama_server_path,
            );
            serve(state, port, !no_open).await?;
        }
        Commands::Scan { json } => {
            let ollama = probe_ollama(&client, &ollama_url).await;
            if json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&json!({
                        "hardware": hw,
                        "catalog": catalog_meta,
                        "calibration": calibration,
                        "ollama": ollama,
                    }))?
                );
            } else {
                println!(
                    "locallmy v{} — Analyse matérielle locale\n",
                    env!("CARGO_PKG_VERSION")
                );
                println!("Système         : {} ({})", hw.os_version, hw.arch);
                println!(
                    "CPU             : {} ({} physiques / {} logiques)",
                    hw.cpu_brand, hw.cpu_physical_cores, hw.cpu_logical_cores
                );
                println!(
                    "RAM             : {:.1} GiB totales ({:.1} GiB disponibles)",
                    hw.total_ram_gib, hw.available_ram_gib
                );
                println!(
                    "Disque libre    : {:.1} GiB ({})",
                    hw.free_disk_gib, hw.storage_path
                );
                println!("Accélération    : {}", hw.recommended_backend.label_fr());
                if let Some(gpu_name) = &hw.gpu_name {
                    println!(
                        "GPU             : {gpu_name}{}",
                        hw.gpu_vram_gib
                            .map(|v| format!(" ({v:.1} GiB)"))
                            .unwrap_or_default()
                    );
                }
                println!(
                    "Budget mémoire  : {:.1} GiB utilisables pour un modèle",
                    hw.effective_model_memory_gib()
                );
                println!(
                    "Catalogue       : {} modèles ({}, maj {})",
                    catalog_meta.model_count, catalog_meta.source, catalog_meta.updated_at
                );
                println!(
                    "Calibration     : x{:.2} ({} benchmark(s))",
                    calibration.factor, calibration.sample_count
                );
                if ollama.available {
                    println!(
                        "Ollama          : détecté ({} modèle(s) prêt(s))",
                        ollama.models.len()
                    );
                } else {
                    println!("Ollama          : non détecté");
                }
                println!("\nRésumé : {}", hw.machine_summary_fr());
            }
        }
        Commands::Models {
            use_case,
            all,
            json,
        } => {
            let parsed_uc = UseCase::from_str_loose(&use_case).unwrap_or(UseCase::GeneralChat);
            let ollama = probe_ollama(&client, &ollama_url).await;
            match recommend_models_calibrated(&hw, &catalog, Some(parsed_uc), calibration.factor) {
                Ok(bundle) => {
                    if json {
                        println!("{}", serde_json::to_string_pretty(&bundle)?);
                    } else {
                        println!(
                            "Usage : {} (catalogue {} · calibration x{:.2})\n",
                            parsed_uc.label_fr(),
                            catalog_meta.source,
                            calibration.factor
                        );
                        let list = if all {
                            &bundle.all_compatible
                        } else {
                            &bundle.profiles
                        };
                        for rec in list {
                            let installed = if storage.is_model_installed(&rec.model.id) {
                                " [Installé]"
                            } else {
                                ""
                            };
                            let cal_tag = if rec.is_calibrated { " [Calibré]" } else { "" };
                            println!(
                                "  • [{}] {} ({}){installed}{cal_tag}",
                                rec.tier.label_fr(),
                                rec.model.display_name,
                                rec.model.id
                            );
                            println!(
                                "    {} | {} | {}",
                                rec.disk_usage_label,
                                rec.estimated_speed_label,
                                rec.execution_mode.label_fr()
                            );
                            println!("    {}", rec.model.summary);
                        }
                        if ollama.available && !ollama.models.is_empty() {
                            println!("\nModèles Ollama détectés :");
                            for om in &ollama.models {
                                println!(
                                    "  • ollama:{} ({})",
                                    om.name,
                                    format_bytes_human(om.size_bytes)
                                );
                            }
                        }
                        println!(
                            "\nPour tester un modèle : locallmy run <id>  (ex. locallmy run {})",
                            bundle
                                .profiles
                                .first()
                                .map(|r| r.model.id.as_str())
                                .unwrap_or("qwen3-4b")
                        );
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
        Commands::CatalogRefresh { url } => {
            let target = url.as_deref().unwrap_or(&manifest_url);
            let (models, meta) = refresh_remote_catalog(&client, &storage, target).await?;
            println!(
                "Catalogue mis à jour : {} modèles (version {}).",
                models.len(),
                meta.updated_at
            );
        }
        Commands::Benchmark { model_id } => {
            let chosen_id = match model_id {
                Some(id) => id,
                None => storage
                    .list_installed_models()?
                    .into_iter()
                    .find(|m| !m.is_partial)
                    .map(|m| m.id)
                    .ok_or_else(|| {
                        LocallmyError::Other(
                            "Aucun modèle installé. Précisez un ID ou lancez `locallmy run <id>` d'abord."
                                .to_string(),
                        )
                    })?,
            };

            let mut runtime = RuntimeManager::new();
            let (session, est_tps) = if let Some(ollama_name) = parse_ollama_model_id(&chosen_id) {
                let s = runtime
                    .activate_ollama_session(&ollama_url, ollama_name, hw.recommended_backend)
                    .await;
                (s, 15.0)
            } else {
                let model = find_model_by_id(&catalog, &chosen_id)
                    .cloned()
                    .ok_or_else(|| LocallmyError::ModelNotFound(chosen_id.clone()))?;
                let rec = evaluate_model_calibrated(&hw, &model, Some(model.primary_use_case), 1.0)
                    .ok_or_else(|| {
                        LocallmyError::Other(
                            "Ce modèle dépasse la mémoire disponible sur votre machine."
                                .to_string(),
                        )
                    })?;
                let bin_path = ensure_runtime_installed(
                    &client,
                    &storage,
                    &hw,
                    preferred_backend,
                    cli.llama_server_path.as_deref(),
                    None,
                    |p| eprintln!("[Moteur] {} ({:.0}%)", p.message, p.percent),
                )
                .await?;
                let model_path = storage.model_path(&model.id)?;
                if !storage.is_model_installed(&model.id) {
                    return Err(LocallmyError::Other(format!(
                        "Le modèle {} n'est pas encore installé.",
                        model.id
                    )));
                }
                let s = runtime
                    .start_model(&client, &bin_path, &model, &model_path, &hw, &rec)
                    .await?;
                (s, rec.estimated_tokens_per_sec)
            };

            println!("Mini-benchmark en cours sur {}…", session.model_name);
            let res = run_live_benchmark(&client, &session, est_tps).await?;
            runtime.stop().await;

            let mut cal = load_calibration(&storage);
            record_benchmark(&mut cal, res.clone());
            save_calibration(&storage, &cal)?;

            println!("TTFT             : {} ms", res.ttft_ms);
            println!("Tokens générés   : {}", res.tokens_generated);
            println!("Vitesse réelle   : {:.1} tokens/sec", res.tokens_per_sec);
            println!("Vitesse lisible  : {:.1} mots/sec", res.words_per_sec);
            println!(
                "Facteur calibré  : x{:.2} (nouvelle moyenne x{:.2})",
                res.calibration_factor, cal.factor
            );
        }
        Commands::Update { apply } => {
            let info =
                check_for_update(&client, env!("CARGO_PKG_VERSION"), &hw.os, &hw.arch).await?;
            if !info.update_available {
                println!("locallmy v{} est déjà à jour.", info.current_version);
            } else {
                println!(
                    "Nouvelle version disponible : v{} (actuelle : v{}).",
                    info.latest_version, info.current_version
                );
                if apply {
                    let res = apply_update(&client, &storage, &info).await?;
                    println!("{}", res.message);
                } else {
                    println!("Lancez `locallmy update --apply` pour installer la mise à jour.");
                }
            }
        }
        Commands::Run {
            model_id,
            server_only,
        } => {
            let mut runtime = RuntimeManager::new();
            let session = if let Some(ollama_name) = parse_ollama_model_id(&model_id) {
                runtime
                    .activate_ollama_session(&ollama_url, ollama_name, hw.recommended_backend)
                    .await
            } else {
                let model = find_model_by_id(&catalog, &model_id)
                    .cloned()
                    .ok_or_else(|| LocallmyError::ModelNotFound(model_id.clone()))?;
                let rec = evaluate_model_calibrated(
                    &hw,
                    &model,
                    Some(model.primary_use_case),
                    calibration.factor,
                )
                .ok_or_else(|| {
                    LocallmyError::Other(
                        "Ce modèle dépasse la mémoire disponible sur votre machine.".to_string(),
                    )
                })?;

                let bin_path = ensure_runtime_installed(
                    &client,
                    &storage,
                    &hw,
                    preferred_backend,
                    cli.llama_server_path.as_deref(),
                    None,
                    |p| {
                        eprintln!("[Moteur] {} ({:.0}%)", p.message, p.percent);
                    },
                )
                .await?;

                let model_path = storage.model_path(&model.id)?;
                let part_path = storage.model_part_path(&model.id)?;
                if !storage.is_model_installed(&model.id) {
                    let free_bytes = (hw.free_disk_gib.max(0.0) * 1024.0 * 1024.0 * 1024.0) as u64;
                    download_file_resumable(
                        &client,
                        &model.download_url,
                        &model_path,
                        &part_path,
                        Some(&model.sha256),
                        Some(model.file_size_bytes),
                        Some(free_bytes),
                        MODEL_DISK_MARGIN_BYTES,
                        None,
                        |p| {
                            let eta_suffix = match p.eta_seconds {
                                Some(sec) if sec > 0 => {
                                    format!(" · ~{} restantes", format_eta_fr(sec))
                                }
                                _ => String::new(),
                            };
                            eprint!(
                                "\r[Modèle] {:<64} {:>3.0}%{eta_suffix:<22}",
                                p.message, p.percent
                            );
                            let _ = io::stderr().flush();
                        },
                    )
                    .await?;
                    eprintln!();
                }

                runtime
                    .start_model(&client, &bin_path, &model, &model_path, &hw, &rec)
                    .await?
            };

            println!(
                "Modèle prêt : {} ({})",
                session.model_name, session.base_url
            );

            if server_only {
                println!("Mode --server-only actif. Appuyez sur Ctrl+C pour arrêter.");
                let _ = tokio::signal::ctrl_c().await;
            } else {
                interactive_cli_chat(&client, &session.base_url, &session.model_id).await?;
            }

            runtime.stop().await;
        }
        Commands::Storage { json } => {
            let summary = storage.summary(hw.free_disk_gib)?;
            if json {
                println!("{}", serde_json::to_string_pretty(&summary)?);
            } else {
                println!("Dossier local   : {}", summary.data_dir);
                println!("Disque libre    : {:.1} GiB", summary.free_disk_gib);
                println!(
                    "Modèles         : {}",
                    format_bytes_human(summary.models_bytes)
                );
                println!(
                    "Partiels        : {}",
                    format_bytes_human(summary.partial_bytes)
                );
                println!(
                    "Moteur local    : {}",
                    format_bytes_human(summary.runtime_bytes)
                );
                println!(
                    "Documents RAG   : {}",
                    format_bytes_human(summary.documents_bytes)
                );
                println!(
                    "Total locallmy  : {}",
                    format_bytes_human(summary.total_bytes)
                );
                if summary.installed_models.is_empty() {
                    println!("\nAucun modèle installé.");
                } else {
                    println!("\nModèles présents :");
                    for m in summary.installed_models {
                        let tag = if m.is_partial { " (partiel)" } else { "" };
                        println!("  • {}{} — {}", m.id, tag, format_bytes_human(m.size_bytes));
                    }
                }
            }
        }
        Commands::Clean {
            model,
            all,
            include_runtime,
        } => {
            if let Some(id) = model {
                let freed = storage.delete_model(&id)?;
                println!(
                    "Modèle {id} supprimé — {} libérés.",
                    format_bytes_human(freed)
                );
            } else if all || include_runtime {
                let freed = storage.cleanup_all(include_runtime)?;
                println!("Nettoyage terminé — {} libérés.", format_bytes_human(freed));
            } else {
                println!("Précisez --model <id> ou --all (optionnel : --include-runtime).");
            }
        }
    }

    Ok(())
}

async fn interactive_cli_chat(client: &Client, base_url: &str, model_id: &str) -> Result<()> {
    println!("Tapez votre question puis Entrée (tapez 'exit' ou 'quit' pour quitter).\n");
    let mut messages = Vec::<serde_json::Value>::new();
    let url = format!("{}/v1/chat/completions", base_url.trim_end_matches('/'));
    let stdin = io::stdin();

    loop {
        print!("\nVous > ");
        io::stdout().flush()?;
        let mut line = String::new();
        let read = stdin.lock().read_line(&mut line)?;
        if read == 0 {
            break;
        }
        let prompt = line.trim();
        if prompt.is_empty() {
            continue;
        }
        if matches!(prompt, "exit" | "quit") {
            break;
        }

        messages.push(json!({ "role": "user", "content": prompt }));
        let resp = client
            .post(&url)
            .json(&json!({
                "model": model_id,
                "messages": messages,
                "stream": true,
            }))
            .send()
            .await?
            .error_for_status()?;

        print!("IA > ");
        io::stdout().flush()?;

        let started = Instant::now();
        let mut answer = String::new();
        let mut buffer = String::new();
        let mut stream = resp.bytes_stream();
        while let Some(chunk) = stream.next().await {
            let chunk = chunk?;
            buffer.push_str(&String::from_utf8_lossy(&chunk));
            while let Some(idx) = buffer.find('\n') {
                let sse_line = buffer[..idx].trim().to_string();
                buffer.drain(..=idx);
                if let Some(delta) = parse_openai_sse_delta(&sse_line) {
                    print!("{delta}");
                    io::stdout().flush()?;
                    answer.push_str(&delta);
                }
            }
        }
        let secs = started.elapsed().as_secs_f64().max(0.05);
        let words = answer.split_whitespace().count() as f64;
        println!("\n[~{:.1} mots/sec · hors-ligne]", words / secs);
        messages.push(json!({ "role": "assistant", "content": answer }));
    }

    Ok(())
}

fn format_bytes_human(bytes: u64) -> String {
    let gib = bytes as f64 / (1024.0 * 1024.0 * 1024.0);
    if gib >= 1.0 {
        return format!("{gib:.1} Go");
    }
    let mib = bytes as f64 / (1024.0 * 1024.0);
    format!("{mib:.1} Mo")
}
