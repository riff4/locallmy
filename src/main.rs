use std::io::{self, BufRead, Write};
use std::path::PathBuf;
use std::time::Instant;

use clap::{Parser, Subcommand};
use futures_util::StreamExt;
use reqwest::Client;
use serde_json::json;

use locallmy::catalog::{UseCase, default_catalog, find_model_by_id};
use locallmy::downloader::download_file_resumable;
use locallmy::error::{LocallmyError, Result};
use locallmy::hardware::{ComputeBackend, detect_hardware};
use locallmy::recommender::{CompatibilityIssue, evaluate_model, recommend_models};
use locallmy::runtime::{RuntimeManager, ensure_runtime_installed};
use locallmy::server::{AppState, parse_openai_sse_delta, serve};
use locallmy::storage::StorageManager;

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
    /// Analyser l'espace disque, la RAM, le CPU et le GPU disponibles.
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
    /// Télécharger, vérifier (SHA-256) et lancer un modèle en local.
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
    let catalog = default_catalog();
    let hw = detect_hardware(storage.root());

    match cli.command.unwrap_or(Commands::Ui {
        port: DEFAULT_UI_PORT,
        no_open: false,
    }) {
        Commands::Ui { port, no_open } => {
            let state = AppState::new(
                storage,
                hw,
                catalog,
                preferred_backend,
                cli.llama_server_path,
            );
            serve(state, port, !no_open).await?;
        }
        Commands::Scan { json } => {
            if json {
                println!("{}", serde_json::to_string_pretty(&hw)?);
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
                println!("\nRésumé : {}", hw.machine_summary_fr());
            }
        }
        Commands::Models {
            use_case,
            all,
            json,
        } => {
            let parsed_uc = UseCase::from_str_loose(&use_case).unwrap_or(UseCase::GeneralChat);
            match recommend_models(&hw, &catalog, Some(parsed_uc)) {
                Ok(bundle) => {
                    if json {
                        println!("{}", serde_json::to_string_pretty(&bundle)?);
                    } else {
                        println!("Usage : {}\n", parsed_uc.label_fr());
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
                            println!(
                                "  • [{}] {} ({}){installed}",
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
        Commands::Run {
            model_id,
            server_only,
        } => {
            let model = find_model_by_id(&catalog, &model_id)
                .cloned()
                .ok_or_else(|| LocallmyError::ModelNotFound(model_id.clone()))?;
            let rec =
                evaluate_model(&hw, &model, Some(model.primary_use_case)).ok_or_else(|| {
                    LocallmyError::Other(
                        "Ce modèle dépasse la mémoire disponible sur votre machine.".to_string(),
                    )
                })?;

            let client = Client::builder()
                .user_agent(format!("locallmy/{}", env!("CARGO_PKG_VERSION")))
                .build()?;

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
                        eprint!("\r[Modèle] {:<52} {:>3.0}%", p.message, p.percent);
                        let _ = io::stderr().flush();
                    },
                )
                .await?;
                eprintln!();
            }

            let mut runtime = RuntimeManager::new();
            let session = runtime
                .start_model(&client, &bin_path, &model, &model_path, &hw, &rec)
                .await?;
            println!(
                "Modèle prêt : {} (http://127.0.0.1:{})",
                session.model_name, session.port
            );

            if server_only {
                println!("Mode --server-only actif. Appuyez sur Ctrl+C pour arrêter.");
                let _ = tokio::signal::ctrl_c().await;
            } else {
                interactive_cli_chat(&client, session.port, &model.id).await?;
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

async fn interactive_cli_chat(client: &Client, port: u16, model_id: &str) -> Result<()> {
    println!("Tapez votre question puis Entrée (tapez 'exit' ou 'quit' pour quitter).\n");
    let mut messages = Vec::<serde_json::Value>::new();
    let url = format!("http://127.0.0.1:{port}/v1/chat/completions");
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
