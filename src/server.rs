//! Embedded local HTTP/SSE server and zero-jargon Web UI for `locallmy` v1.0.

use std::collections::HashMap;
use std::convert::Infallible;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use axum::extract::{DefaultBodyLimit, Path as AxumPath, Query, State};
use axum::http::{StatusCode, header};
use axum::response::sse::{Event, KeepAlive, Sse};
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, post};
use axum::{Json, Router};
use base64::Engine;
use futures_util::StreamExt;
use reqwest::Client;
use serde::{Deserialize, Serialize};
use serde_json::json;
use tokio::net::TcpListener;
use tokio::sync::{Mutex, RwLock, broadcast, mpsc, watch};

pub use crate::benchmark::parse_openai_sse_delta;
use crate::benchmark::{
    CalibrationProfile, load_calibration, record_benchmark, run_live_benchmark, save_calibration,
};
use crate::catalog::{
    CatalogMetadata, DEFAULT_CATALOG_MANIFEST_URL, DEFAULT_CATALOG_UPDATED_AT, ModelEntry, UseCase,
    find_model_by_id, refresh_remote_catalog,
};
use crate::downloader::{DownloadPhase, DownloadProgress, download_file_resumable};
use crate::error::{LocallmyError, Result};
use crate::hardware::{ComputeBackend, HardwareProfile, detect_hardware};
use crate::ollama::{
    OllamaStatus, ollama_model_id, parse_ollama_model_id, probe_ollama, resolve_ollama_url,
};
use crate::rag::{DocumentManager, DocumentSummary, RetrievedChunk, build_rag_system_prompt};
use crate::recommender::{
    CompatibilityIssue, RecommendationBundle, evaluate_model_calibrated,
    recommend_models_calibrated,
};
use crate::runtime::{ActiveSessionInfo, RuntimeManager, ensure_runtime_installed};
use crate::storage::{StorageManager, StorageSummary};
use crate::updater::{apply_update, check_for_update};

const INDEX_HTML: &str = include_str!("../web/index.html");
const STYLE_CSS: &str = include_str!("../web/style.css");
const APP_JS: &str = include_str!("../web/app.js");
const MODEL_DISK_MARGIN_BYTES: u64 = 512 * 1024 * 1024;
const EVENT_CHANNEL_CAPACITY: usize = 64;
const MAX_DOCUMENT_UPLOAD_BODY_BYTES: usize = 30 * 1024 * 1024;

/// Progress state tracked for the active preparation/download job.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct JobStatus {
    pub model_id: String,
    pub model_name: String,
    pub phase: DownloadPhase,
    pub downloaded_bytes: u64,
    pub total_bytes: Option<u64>,
    pub percent: f64,
    pub speed_bytes_per_sec: f64,
    #[serde(default)]
    pub eta_seconds: Option<u64>,
    pub message: String,
}

impl JobStatus {
    fn from_progress(model: &ModelEntry, p: DownloadProgress) -> Self {
        Self {
            model_id: model.id.clone(),
            model_name: model.display_name.clone(),
            phase: p.phase,
            downloaded_bytes: p.downloaded_bytes,
            total_bytes: p.total_bytes,
            percent: p.percent,
            speed_bytes_per_sec: p.speed_bytes_per_sec,
            eta_seconds: p.eta_seconds,
            message: p.message,
        }
    }

    fn is_running(&self) -> bool {
        matches!(
            self.phase,
            DownloadPhase::Checking
                | DownloadPhase::Downloading
                | DownloadPhase::Verifying
                | DownloadPhase::Extracting
                | DownloadPhase::Starting
        )
    }
}

/// Real-time events broadcast over `/api/events` (SSE).
#[derive(Debug, Clone, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ServerEvent {
    JobProgress { job: JobStatus },
    SessionStarted { session: ActiveSessionInfo },
    SessionStopped,
}

/// Shared state held by the local `axum` server.
pub struct AppState {
    pub storage: StorageManager,
    pub hardware: RwLock<HardwareProfile>,
    pub catalog: RwLock<Vec<ModelEntry>>,
    pub catalog_meta: RwLock<CatalogMetadata>,
    pub manifest_url: String,
    pub calibration: RwLock<CalibrationProfile>,
    pub ollama: RwLock<OllamaStatus>,
    pub ollama_url: String,
    pub documents: RwLock<DocumentManager>,
    pub runtime: Mutex<RuntimeManager>,
    pub job_state: RwLock<Option<JobStatus>>,
    pub job_cancel: Mutex<Option<watch::Sender<bool>>>,
    pub events_tx: broadcast::Sender<ServerEvent>,
    pub http: Client,
    pub local_http: Client,
    pub preferred_backend: Option<ComputeBackend>,
    pub custom_llama_server: Option<PathBuf>,
}

impl AppState {
    pub fn new(
        storage: StorageManager,
        hardware: HardwareProfile,
        catalog: Vec<ModelEntry>,
        preferred_backend: Option<ComputeBackend>,
        custom_llama_server: Option<PathBuf>,
    ) -> Arc<Self> {
        let model_count = catalog.len();
        let meta = CatalogMetadata {
            source: "builtin".to_string(),
            updated_at: DEFAULT_CATALOG_UPDATED_AT.to_string(),
            model_count,
            manifest_url: DEFAULT_CATALOG_MANIFEST_URL.to_string(),
        };
        let ollama_url = resolve_ollama_url();
        let ollama_status = OllamaStatus::unavailable(ollama_url.clone());
        Self::with_options(
            storage,
            hardware,
            catalog,
            meta,
            DEFAULT_CATALOG_MANIFEST_URL.to_string(),
            ollama_status,
            ollama_url,
            preferred_backend,
            custom_llama_server,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub fn with_options(
        storage: StorageManager,
        hardware: HardwareProfile,
        catalog: Vec<ModelEntry>,
        catalog_meta: CatalogMetadata,
        manifest_url: String,
        ollama: OllamaStatus,
        ollama_url: String,
        preferred_backend: Option<ComputeBackend>,
        custom_llama_server: Option<PathBuf>,
    ) -> Arc<Self> {
        let (events_tx, _) = broadcast::channel(EVENT_CHANNEL_CAPACITY);
        let http = Client::builder()
            .user_agent(format!("locallmy/{}", env!("CARGO_PKG_VERSION")))
            .build()
            .unwrap_or_else(|_| Client::new());
        let local_http = Client::builder()
            .no_proxy()
            .user_agent(format!("locallmy/{}", env!("CARGO_PKG_VERSION")))
            .build()
            .unwrap_or_else(|_| Client::new());
        let calibration = load_calibration(&storage);
        let documents = DocumentManager::new(storage.documents_dir()).unwrap_or_else(|_| {
            DocumentManager::new(std::env::temp_dir().join("locallmy-docs")).expect("temp docs dir")
        });

        Arc::new(Self {
            storage,
            hardware: RwLock::new(hardware),
            catalog: RwLock::new(catalog),
            catalog_meta: RwLock::new(catalog_meta),
            manifest_url,
            calibration: RwLock::new(calibration),
            ollama: RwLock::new(ollama),
            ollama_url,
            documents: RwLock::new(documents),
            runtime: Mutex::new(RuntimeManager::new()),
            job_state: RwLock::new(None),
            job_cancel: Mutex::new(None),
            events_tx,
            http,
            local_http,
            preferred_backend,
            custom_llama_server,
        })
    }

    pub async fn status_payload(&self) -> Result<StatusPayload> {
        let hardware = self.hardware.read().await.clone();
        let catalog = self.catalog.read().await.clone();
        let catalog_meta = self.catalog_meta.read().await.clone();
        let calibration = self.calibration.read().await.clone();
        let ollama = self.ollama.read().await.clone();
        let documents = self.documents.read().await.list();
        let effective_memory_gib = hardware.effective_model_memory_gib();
        let storage = self.storage.summary(hardware.free_disk_gib)?;
        let active_session = self.runtime.lock().await.active_session();
        let active_job = self.job_state.read().await.clone();

        let mut recommendations = HashMap::new();
        for (key, uc) in [
            ("general_chat", UseCase::GeneralChat),
            ("coding", UseCase::Coding),
            ("document_summary", UseCase::DocumentSummary),
        ] {
            let entry = match recommend_models_calibrated(
                &hardware,
                &catalog,
                Some(uc),
                calibration.factor,
            ) {
                Ok(bundle) => RecommendationOrIssue::Bundle(bundle),
                Err(issue) => RecommendationOrIssue::Issue(issue),
            };
            recommendations.insert(key.to_string(), entry);
        }

        Ok(StatusPayload {
            version: env!("CARGO_PKG_VERSION").to_string(),
            effective_memory_gib,
            hardware,
            catalog_meta,
            calibration,
            ollama,
            documents,
            recommendations,
            storage,
            active_session,
            active_job,
        })
    }

    async fn emit_job(&self, job: JobStatus) {
        *self.job_state.write().await = Some(job.clone());
        let _ = self.events_tx.send(ServerEvent::JobProgress { job });
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(untagged)]
pub enum RecommendationOrIssue {
    Bundle(RecommendationBundle),
    Issue(CompatibilityIssue),
}

#[derive(Debug, Clone, Serialize)]
pub struct StatusPayload {
    pub version: String,
    pub effective_memory_gib: f64,
    pub hardware: HardwareProfile,
    pub catalog_meta: CatalogMetadata,
    pub calibration: CalibrationProfile,
    pub ollama: OllamaStatus,
    pub documents: Vec<DocumentSummary>,
    pub recommendations: HashMap<String, RecommendationOrIssue>,
    pub storage: StorageSummary,
    pub active_session: Option<ActiveSessionInfo>,
    pub active_job: Option<JobStatus>,
}

#[derive(Debug, Deserialize)]
struct RecommendationsQuery {
    use_case: Option<String>,
}

#[derive(Debug, Deserialize)]
struct CleanupRequest {
    #[serde(default)]
    include_runtime: bool,
}

#[derive(Debug, Deserialize)]
struct OllamaUseRequest {
    model: String,
}

#[derive(Debug, Deserialize)]
struct UploadDocumentRequest {
    filename: String,
    content_base64: String,
}

#[derive(Debug, Deserialize)]
struct CompareRequest {
    model_a: String,
    model_b: String,
    prompt: String,
    #[serde(default)]
    creativity: Option<String>,
    #[serde(default)]
    use_documents: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChatMessage {
    pub role: String,
    pub content: String,
}

#[derive(Debug, Deserialize)]
struct ChatRequest {
    messages: Vec<ChatMessage>,
    #[serde(default)]
    creativity: Option<String>,
    #[serde(default)]
    use_documents: bool,
    #[serde(default)]
    document_ids: Option<Vec<String>>,
}

#[derive(Debug, Clone, Serialize)]
struct ChatStreamEvent {
    #[serde(skip_serializing_if = "Option::is_none")]
    delta: Option<String>,
    done: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    stats: Option<ChatStats>,
    #[serde(skip_serializing_if = "Option::is_none")]
    sources: Option<Vec<RetrievedChunk>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
struct ChatStats {
    tokens: u64,
    words_per_sec: f64,
    elapsed_ms: u64,
}

#[derive(Debug, Clone, Serialize)]
struct CompareStats {
    ttft_ms: u64,
    tokens: u64,
    tokens_per_sec: f64,
    words_per_sec: f64,
    elapsed_ms: u64,
}

#[derive(Debug, Clone, Serialize)]
struct CompareStreamEvent {
    side: String,
    phase: String,
    model_name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    delta: Option<String>,
    done: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    stats: Option<CompareStats>,
    #[serde(skip_serializing_if = "Option::is_none")]
    sources: Option<Vec<RetrievedChunk>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<String>,
}

/// Builds the full local `axum` router (also reused in unit/integration tests).
pub fn build_router(state: Arc<AppState>) -> Router {
    let documents_route = Router::new()
        .route("/api/documents", get(list_documents).post(upload_document))
        .layer(DefaultBodyLimit::max(MAX_DOCUMENT_UPLOAD_BODY_BYTES));

    Router::new()
        .route("/", get(serve_index))
        .route("/assets/style.css", get(serve_css))
        .route("/assets/app.js", get(serve_js))
        .route("/api/status", get(get_status))
        .route("/api/hardware/refresh", post(refresh_hardware))
        .route("/api/recommendations", get(get_recommendations))
        .route("/api/catalog/refresh", post(refresh_catalog))
        .route("/api/ollama/status", get(get_ollama_status))
        .route("/api/ollama/use", post(use_ollama_model))
        .route("/api/benchmark", get(get_benchmark).post(run_benchmark))
        .route("/api/compare", post(compare_models))
        .route("/api/documents/{id}", delete(delete_document))
        .route("/api/update/check", get(check_update_api))
        .route("/api/update/apply", post(apply_update_api))
        .route("/api/models/{id}/prepare", post(prepare_model))
        .route("/api/models/{id}", delete(delete_model))
        .route("/api/jobs/cancel", post(cancel_job))
        .route("/api/events", get(events_sse))
        .route("/api/session/stop", post(stop_session))
        .route("/api/chat", post(chat_stream))
        .route("/api/storage/cleanup", post(cleanup_storage))
        .merge(documents_route)
        .with_state(state)
}

/// Runs the embedded local server on `127.0.0.1:<port>` (falling back to an ephemeral port if busy).
pub async fn serve(state: Arc<AppState>, port: u16, open_browser: bool) -> Result<()> {
    let preferred_addr = SocketAddr::from(([127, 0, 0, 1], port));
    let listener = match TcpListener::bind(preferred_addr).await {
        Ok(l) => l,
        Err(_) => TcpListener::bind(SocketAddr::from(([127, 0, 0, 1], 0))).await?,
    };
    let bound_addr = listener.local_addr()?;
    let url = format!("http://{bound_addr}");

    println!(
        "locallmy v{} est prêt sur : {url}",
        env!("CARGO_PKG_VERSION")
    );
    println!("Appuyez sur Ctrl+C pour arrêter proprement le serveur et le moteur local.");

    if open_browser {
        let _ = open::that(&url);
    }

    let app = build_router(Arc::clone(&state));
    let shutdown_state = Arc::clone(&state);

    axum::serve(listener, app)
        .with_graceful_shutdown(async move {
            let _ = tokio::signal::ctrl_c().await;
            println!("\nArrêt de locallmy et libération de la mémoire…");
            if let Some(cancel_tx) = shutdown_state.job_cancel.lock().await.take() {
                let _ = cancel_tx.send(true);
            }
            shutdown_state.runtime.lock().await.stop().await;
        })
        .await
        .map_err(|e| LocallmyError::Other(e.to_string()))?;

    Ok(())
}

async fn serve_index() -> impl IntoResponse {
    (
        [(header::CONTENT_TYPE, "text/html; charset=utf-8")],
        INDEX_HTML,
    )
}

async fn serve_css() -> impl IntoResponse {
    (
        [(header::CONTENT_TYPE, "text/css; charset=utf-8")],
        STYLE_CSS,
    )
}

async fn serve_js() -> impl IntoResponse {
    (
        [(
            header::CONTENT_TYPE,
            "application/javascript; charset=utf-8",
        )],
        APP_JS,
    )
}

fn json_error(status: StatusCode, msg: impl Into<String>) -> Response {
    (status, Json(json!({ "error": msg.into() }))).into_response()
}

fn temperature_from_creativity(creativity: Option<&str>) -> f64 {
    match creativity {
        Some("precise") => 0.2,
        Some("creative") => 1.0,
        _ => 0.7,
    }
}

async fn get_status(State(state): State<Arc<AppState>>) -> Response {
    match state.status_payload().await {
        Ok(payload) => Json(payload).into_response(),
        Err(err) => json_error(StatusCode::INTERNAL_SERVER_ERROR, err.to_string()),
    }
}

async fn refresh_hardware(State(state): State<Arc<AppState>>) -> Response {
    let hw = detect_hardware(state.storage.root());
    *state.hardware.write().await = hw;
    get_status(State(state)).await
}

async fn get_recommendations(
    State(state): State<Arc<AppState>>,
    Query(query): Query<RecommendationsQuery>,
) -> Response {
    let use_case = query.use_case.as_deref().and_then(UseCase::from_str_loose);
    let hw = state.hardware.read().await.clone();
    let catalog = state.catalog.read().await.clone();
    let cal_factor = state.calibration.read().await.factor;
    match recommend_models_calibrated(&hw, &catalog, use_case, cal_factor) {
        Ok(bundle) => Json(bundle).into_response(),
        Err(issue) => (StatusCode::OK, Json(issue)).into_response(),
    }
}

async fn refresh_catalog(State(state): State<Arc<AppState>>) -> Response {
    match refresh_remote_catalog(&state.http, &state.storage, &state.manifest_url).await {
        Ok((models, meta)) => {
            *state.catalog.write().await = models;
            *state.catalog_meta.write().await = meta;
            get_status(State(state)).await
        }
        Err(err) => json_error(
            StatusCode::BAD_GATEWAY,
            format!("Impossible d'actualiser le catalogue distant : {err}"),
        ),
    }
}

async fn get_ollama_status(State(state): State<Arc<AppState>>) -> Response {
    let status = probe_ollama(&state.local_http, &state.ollama_url).await;
    *state.ollama.write().await = status.clone();
    Json(status).into_response()
}

async fn use_ollama_model(
    State(state): State<Arc<AppState>>,
    Json(req): Json<OllamaUseRequest>,
) -> Response {
    let model_name = req.model.trim();
    if model_name.is_empty() {
        return json_error(StatusCode::BAD_REQUEST, "Nom de modèle Ollama manquant.");
    }
    let backend = state.hardware.read().await.recommended_backend;
    let ollama_url = state.ollama_url.clone();
    let session = state
        .runtime
        .lock()
        .await
        .activate_ollama_session(&ollama_url, model_name, backend)
        .await;
    let _ = state.events_tx.send(ServerEvent::SessionStarted {
        session: session.clone(),
    });
    Json(session).into_response()
}

async fn get_benchmark(State(state): State<Arc<AppState>>) -> Response {
    Json(state.calibration.read().await.clone()).into_response()
}

async fn run_benchmark(State(state): State<Arc<AppState>>) -> Response {
    let Some(session) = state.runtime.lock().await.active_session() else {
        return json_error(
            StatusCode::CONFLICT,
            "Aucun modèle actif. Démarrez un modèle avant de lancer le mini-benchmark.",
        );
    };

    let hw = state.hardware.read().await.clone();
    let catalog = state.catalog.read().await.clone();
    let estimated_tps = find_model_by_id(&catalog, &session.model_id)
        .and_then(|m| evaluate_model_calibrated(&hw, m, Some(m.primary_use_case), 1.0))
        .map(|r| r.estimated_tokens_per_sec)
        .unwrap_or(15.0);

    let result = match run_live_benchmark(&state.local_http, &session, estimated_tps).await {
        Ok(r) => r,
        Err(err) => return json_error(StatusCode::BAD_GATEWAY, err.to_string()),
    };

    let mut cal = state.calibration.write().await;
    record_benchmark(&mut cal, result.clone());
    if let Err(err) = save_calibration(&state.storage, &cal) {
        return json_error(StatusCode::INTERNAL_SERVER_ERROR, err.to_string());
    }

    Json(json!({
        "result": result,
        "calibration": cal.clone(),
    }))
    .into_response()
}

async fn list_documents(State(state): State<Arc<AppState>>) -> Response {
    Json(state.documents.read().await.list()).into_response()
}

async fn upload_document(
    State(state): State<Arc<AppState>>,
    Json(req): Json<UploadDocumentRequest>,
) -> Response {
    let bytes = match base64::engine::general_purpose::STANDARD.decode(req.content_base64.trim()) {
        Ok(b) => b,
        Err(_) => {
            return json_error(
                StatusCode::BAD_REQUEST,
                "Encodage base64 invalide pour le document.",
            );
        }
    };

    let mut docs = state.documents.write().await;
    match docs.add_from_bytes(&req.filename, &bytes) {
        Ok(summary) => (StatusCode::CREATED, Json(summary)).into_response(),
        Err(err) => json_error(StatusCode::BAD_REQUEST, err.to_string()),
    }
}

async fn delete_document(
    State(state): State<Arc<AppState>>,
    AxumPath(doc_id): AxumPath<String>,
) -> Response {
    if let Err(err) = StorageManager::validate_safe_id(&doc_id) {
        return json_error(StatusCode::BAD_REQUEST, err.to_string());
    }

    let removed = match state.documents.write().await.delete(&doc_id) {
        Ok(r) => r,
        Err(err) => return json_error(StatusCode::INTERNAL_SERVER_ERROR, err.to_string()),
    };

    if removed {
        Json(json!({ "deleted": true, "id": doc_id })).into_response()
    } else {
        json_error(StatusCode::NOT_FOUND, "Document introuvable.")
    }
}

async fn check_update_api(State(state): State<Arc<AppState>>) -> Response {
    let hw = state.hardware.read().await.clone();
    match check_for_update(&state.http, env!("CARGO_PKG_VERSION"), &hw.os, &hw.arch).await {
        Ok(result) => Json(result).into_response(),
        Err(err) => json_error(
            StatusCode::BAD_GATEWAY,
            format!("Impossible de vérifier les mises à jour : {err}"),
        ),
    }
}

async fn apply_update_api(State(state): State<Arc<AppState>>) -> Response {
    let hw = state.hardware.read().await.clone();
    let info =
        match check_for_update(&state.http, env!("CARGO_PKG_VERSION"), &hw.os, &hw.arch).await {
            Ok(r) => r,
            Err(err) => {
                return json_error(
                    StatusCode::BAD_GATEWAY,
                    format!("Impossible de vérifier les mises à jour : {err}"),
                );
            }
        };
    match apply_update(&state.http, &state.storage, &info).await {
        Ok(res) => Json(res).into_response(),
        Err(err) => json_error(StatusCode::INTERNAL_SERVER_ERROR, err.to_string()),
    }
}

async fn prepare_model(
    State(state): State<Arc<AppState>>,
    AxumPath(model_id): AxumPath<String>,
) -> Response {
    if let Err(err) = StorageManager::validate_safe_id(&model_id) {
        return json_error(StatusCode::BAD_REQUEST, err.to_string());
    }
    let catalog = state.catalog.read().await.clone();
    let Some(model) = find_model_by_id(&catalog, &model_id).cloned() else {
        return json_error(
            StatusCode::NOT_FOUND,
            format!("Modèle inconnu : {model_id}"),
        );
    };

    if state
        .job_state
        .read()
        .await
        .as_ref()
        .is_some_and(JobStatus::is_running)
    {
        return json_error(
            StatusCode::CONFLICT,
            "Une autre préparation est déjà en cours.",
        );
    }

    let (cancel_tx, cancel_rx) = watch::channel(false);
    *state.job_cancel.lock().await = Some(cancel_tx);

    let initial = JobStatus {
        model_id: model.id.clone(),
        model_name: model.display_name.clone(),
        phase: DownloadPhase::Checking,
        downloaded_bytes: 0,
        total_bytes: Some(model.file_size_bytes),
        percent: 0.0,
        speed_bytes_per_sec: 0.0,
        eta_seconds: None,
        message: "Vérification de votre configuration et du moteur local…".to_string(),
    };
    state.emit_job(initial).await;

    let bg_state = Arc::clone(&state);
    tokio::spawn(async move {
        let outcome = run_prepare_pipeline(Arc::clone(&bg_state), model.clone(), cancel_rx).await;
        *bg_state.job_cancel.lock().await = None;

        match outcome {
            Ok(session) => {
                bg_state
                    .emit_job(JobStatus {
                        model_id: model.id.clone(),
                        model_name: model.display_name.clone(),
                        phase: DownloadPhase::Completed,
                        downloaded_bytes: model.file_size_bytes,
                        total_bytes: Some(model.file_size_bytes),
                        percent: 100.0,
                        speed_bytes_per_sec: 0.0,
                        eta_seconds: None,
                        message: "Modèle prêt pour la discussion hors-ligne.".to_string(),
                    })
                    .await;
                let _ = bg_state
                    .events_tx
                    .send(ServerEvent::SessionStarted { session });
            }
            Err(LocallmyError::Cancelled) => {
                bg_state
                    .emit_job(JobStatus {
                        model_id: model.id,
                        model_name: model.display_name,
                        phase: DownloadPhase::Cancelled,
                        downloaded_bytes: 0,
                        total_bytes: None,
                        percent: 0.0,
                        speed_bytes_per_sec: 0.0,
                        eta_seconds: None,
                        message: "Préparation annulée (reprise possible plus tard).".to_string(),
                    })
                    .await;
            }
            Err(err) => {
                bg_state
                    .emit_job(JobStatus {
                        model_id: model.id,
                        model_name: model.display_name,
                        phase: DownloadPhase::Failed,
                        downloaded_bytes: 0,
                        total_bytes: None,
                        percent: 0.0,
                        speed_bytes_per_sec: 0.0,
                        eta_seconds: None,
                        message: err.to_string(),
                    })
                    .await;
            }
        }
    });

    (StatusCode::ACCEPTED, Json(json!({ "started": true }))).into_response()
}

async fn run_prepare_pipeline(
    state: Arc<AppState>,
    model: ModelEntry,
    cancel_rx: watch::Receiver<bool>,
) -> Result<ActiveSessionInfo> {
    let hw = state.hardware.read().await.clone();

    // 1. Ensure llama-server runtime is present.
    let (prog_tx, mut prog_rx) = mpsc::channel::<DownloadProgress>(32);
    let relay_state = Arc::clone(&state);
    let relay_model = model.clone();
    let relay = tokio::spawn(async move {
        while let Some(progress) = prog_rx.recv().await {
            relay_state
                .emit_job(JobStatus::from_progress(&relay_model, progress))
                .await;
        }
    });

    let binary_path = ensure_runtime_installed(
        &state.http,
        &state.storage,
        &hw,
        state.preferred_backend,
        state.custom_llama_server.as_deref(),
        Some(&cancel_rx),
        |p| {
            let _ = prog_tx.try_send(p);
        },
    )
    .await;

    let binary_path = match binary_path {
        Ok(b) => b,
        Err(e) => {
            drop(prog_tx);
            let _ = relay.await;
            return Err(e);
        }
    };

    // 2. Ensure GGUF model is downloaded and SHA-256 verified.
    let model_path = state.storage.model_path(&model.id)?;
    let part_path = state.storage.model_part_path(&model.id)?;

    if !state.storage.is_model_installed(&model.id) {
        let free_bytes = (hw.free_disk_gib.max(0.0) * 1024.0 * 1024.0 * 1024.0) as u64;
        let dl_res = download_file_resumable(
            &state.http,
            &model.download_url,
            &model_path,
            &part_path,
            Some(&model.sha256),
            Some(model.file_size_bytes),
            Some(free_bytes),
            MODEL_DISK_MARGIN_BYTES,
            Some(&cancel_rx),
            |p| {
                let _ = prog_tx.try_send(p);
            },
        )
        .await;
        if let Err(e) = dl_res {
            drop(prog_tx);
            let _ = relay.await;
            return Err(e);
        }
    }

    drop(prog_tx);
    let _ = relay.await;

    if *cancel_rx.borrow() {
        return Err(LocallmyError::Cancelled);
    }

    // 3. Start llama-server on an ephemeral localhost port.
    state
        .emit_job(JobStatus {
            model_id: model.id.clone(),
            model_name: model.display_name.clone(),
            phase: DownloadPhase::Starting,
            downloaded_bytes: model.file_size_bytes,
            total_bytes: Some(model.file_size_bytes),
            percent: 100.0,
            speed_bytes_per_sec: 0.0,
            eta_seconds: None,
            message: "Chargement du modèle en mémoire locale…".to_string(),
        })
        .await;

    let cal_factor = state.calibration.read().await.factor;
    let rec = evaluate_model_calibrated(&hw, &model, Some(model.primary_use_case), cal_factor)
        .ok_or_else(|| {
            LocallmyError::Other(
                "Ce modèle dépasse la mémoire disponible sur votre ordinateur.".to_string(),
            )
        })?;

    let session = state
        .runtime
        .lock()
        .await
        .start_model(
            &state.local_http,
            &binary_path,
            &model,
            &model_path,
            &hw,
            &rec,
        )
        .await?;

    // Refresh disk reading after download.
    *state.hardware.write().await = detect_hardware(state.storage.root());
    Ok(session)
}

async fn cancel_job(State(state): State<Arc<AppState>>) -> Response {
    if let Some(cancel_tx) = state.job_cancel.lock().await.as_ref() {
        let _ = cancel_tx.send(true);
        return Json(json!({ "cancelled": true })).into_response();
    }
    Json(json!({ "cancelled": false })).into_response()
}

async fn events_sse(
    State(state): State<Arc<AppState>>,
) -> Sse<impl futures_util::Stream<Item = std::result::Result<Event, Infallible>>> {
    let mut rx = state.events_tx.subscribe();
    let initial_job = state.job_state.read().await.clone();

    let (tx, out_rx) = mpsc::channel::<std::result::Result<Event, Infallible>>(32);
    tokio::spawn(async move {
        if let Some(job) = initial_job
            && let Ok(data) = serde_json::to_string(&ServerEvent::JobProgress { job })
            && tx.send(Ok(Event::default().data(data))).await.is_err()
        {
            return;
        }
        while let Ok(evt) = rx.recv().await {
            if let Ok(data) = serde_json::to_string(&evt)
                && tx.send(Ok(Event::default().data(data))).await.is_err()
            {
                break;
            }
        }
    });

    let stream = futures_util::stream::unfold(out_rx, |mut r| async move {
        r.recv().await.map(|item| (item, r))
    });

    Sse::new(stream).keep_alive(KeepAlive::new().interval(Duration::from_secs(15)))
}

async fn stop_session(State(state): State<Arc<AppState>>) -> Response {
    state.runtime.lock().await.stop().await;
    let _ = state.events_tx.send(ServerEvent::SessionStopped);
    Json(json!({ "stopped": true })).into_response()
}

async fn delete_model(
    State(state): State<Arc<AppState>>,
    AxumPath(model_id): AxumPath<String>,
) -> Response {
    if let Err(err) = StorageManager::validate_safe_id(&model_id) {
        return json_error(StatusCode::BAD_REQUEST, err.to_string());
    }

    let should_stop = state
        .runtime
        .lock()
        .await
        .active_session()
        .is_some_and(|s| s.model_id == model_id);
    if should_stop {
        state.runtime.lock().await.stop().await;
        let _ = state.events_tx.send(ServerEvent::SessionStopped);
    }

    let freed_bytes = match state.storage.delete_model(&model_id) {
        Ok(b) => b,
        Err(err) => return json_error(StatusCode::INTERNAL_SERVER_ERROR, err.to_string()),
    };

    let hw = detect_hardware(state.storage.root());
    let storage = match state.storage.summary(hw.free_disk_gib) {
        Ok(s) => s,
        Err(err) => return json_error(StatusCode::INTERNAL_SERVER_ERROR, err.to_string()),
    };
    *state.hardware.write().await = hw.clone();

    Json(json!({
        "freed_bytes": freed_bytes,
        "storage": storage,
        "hardware": hw,
    }))
    .into_response()
}

async fn cleanup_storage(
    State(state): State<Arc<AppState>>,
    Json(req): Json<CleanupRequest>,
) -> Response {
    state.runtime.lock().await.stop().await;
    let _ = state.events_tx.send(ServerEvent::SessionStopped);

    let freed_bytes = match state.storage.cleanup_all(req.include_runtime) {
        Ok(b) => b,
        Err(err) => return json_error(StatusCode::INTERNAL_SERVER_ERROR, err.to_string()),
    };
    let _ = state.documents.write().await.clear();

    let hw = detect_hardware(state.storage.root());
    let storage = match state.storage.summary(hw.free_disk_gib) {
        Ok(s) => s,
        Err(err) => return json_error(StatusCode::INTERNAL_SERVER_ERROR, err.to_string()),
    };
    *state.hardware.write().await = hw.clone();

    Json(json!({
        "freed_bytes": freed_bytes,
        "storage": storage,
        "hardware": hw,
    }))
    .into_response()
}

async fn chat_stream(State(state): State<Arc<AppState>>, Json(req): Json<ChatRequest>) -> Response {
    let session = match state.runtime.lock().await.active_session() {
        Some(s) => s,
        None => {
            return json_error(
                StatusCode::CONFLICT,
                "Aucun modèle n'est actuellement démarré. Lancez un modèle avant d'envoyer un message.",
            );
        }
    };

    let temperature = temperature_from_creativity(req.creativity.as_deref());
    let mut outbound_messages = Vec::with_capacity(req.messages.len() + 1);
    let mut retrieved_sources: Vec<RetrievedChunk> = Vec::new();

    if req.use_documents {
        let query = req
            .messages
            .iter()
            .rev()
            .find(|m| m.role == "user")
            .map(|m| m.content.as_str())
            .unwrap_or("");
        let hits = state
            .documents
            .read()
            .await
            .retrieve(query, req.document_ids.as_deref(), 4);
        if !hits.is_empty() {
            outbound_messages.push(ChatMessage {
                role: "system".to_string(),
                content: build_rag_system_prompt(&hits),
            });
            retrieved_sources = hits;
        }
    }
    outbound_messages.extend(req.messages);

    let upstream_url = format!(
        "{}/v1/chat/completions",
        session.base_url.trim_end_matches('/')
    );
    let upstream_body = json!({
        "model": session.model_id,
        "messages": outbound_messages,
        "stream": true,
        "temperature": temperature,
    });

    let upstream_resp = match state
        .local_http
        .post(&upstream_url)
        .json(&upstream_body)
        .send()
        .await
    {
        Ok(r) => r,
        Err(err) => {
            return json_error(
                StatusCode::BAD_GATEWAY,
                format!("Impossible de joindre le moteur local : {err}"),
            );
        }
    };

    if !upstream_resp.status().is_success() {
        let status = upstream_resp.status();
        let body = upstream_resp.text().await.unwrap_or_default();
        return json_error(
            StatusCode::BAD_GATEWAY,
            format!("Erreur du moteur local ({status}) : {body}"),
        );
    }

    let (tx, rx) = mpsc::channel::<std::result::Result<Event, Infallible>>(64);
    tokio::spawn(async move {
        let started = Instant::now();
        let mut line_buffer = String::new();
        let mut token_count: u64 = 0;
        let mut word_acc = String::new();
        let mut stream = upstream_resp.bytes_stream();

        while let Some(chunk_res) = stream.next().await {
            let chunk = match chunk_res {
                Ok(c) => c,
                Err(err) => {
                    let payload = ChatStreamEvent {
                        delta: None,
                        done: true,
                        stats: None,
                        sources: None,
                        error: Some(format!("Flux interrompu : {err}")),
                    };
                    if let Ok(json) = serde_json::to_string(&payload) {
                        let _ = tx.send(Ok(Event::default().data(json))).await;
                    }
                    return;
                }
            };

            line_buffer.push_str(&String::from_utf8_lossy(&chunk));

            while let Some(newline_idx) = line_buffer.find('\n') {
                let line = line_buffer[..newline_idx].trim().to_string();
                line_buffer.drain(..=newline_idx);

                if let Some(delta) = parse_openai_sse_delta(&line) {
                    token_count += 1;
                    word_acc.push_str(&delta);
                    let payload = ChatStreamEvent {
                        delta: Some(delta),
                        done: false,
                        stats: None,
                        sources: None,
                        error: None,
                    };
                    if let Ok(json) = serde_json::to_string(&payload)
                        && tx.send(Ok(Event::default().data(json))).await.is_err()
                    {
                        return;
                    }
                }
            }
        }

        let elapsed = started.elapsed();
        let elapsed_secs = elapsed.as_secs_f64().max(0.05);
        let words = word_acc.split_whitespace().count() as f64;
        let final_evt = ChatStreamEvent {
            delta: None,
            done: true,
            stats: Some(ChatStats {
                tokens: token_count,
                words_per_sec: (words / elapsed_secs).max(0.1),
                elapsed_ms: elapsed.as_millis() as u64,
            }),
            sources: if retrieved_sources.is_empty() {
                None
            } else {
                Some(retrieved_sources)
            },
            error: None,
        };
        if let Ok(json) = serde_json::to_string(&final_evt) {
            let _ = tx.send(Ok(Event::default().data(json))).await;
        }
    });

    let out_stream =
        futures_util::stream::unfold(
            rx,
            |mut r| async move { r.recv().await.map(|item| (item, r)) },
        );

    Sse::new(out_stream).into_response()
}

async fn compare_models(
    State(state): State<Arc<AppState>>,
    Json(req): Json<CompareRequest>,
) -> Response {
    let prompt = req.prompt.trim().to_string();
    if prompt.is_empty() {
        return json_error(StatusCode::BAD_REQUEST, "La question est vide.");
    }
    let model_a = req.model_a.trim().to_string();
    let model_b = req.model_b.trim().to_string();
    if model_a.is_empty() || model_b.is_empty() {
        return json_error(
            StatusCode::BAD_REQUEST,
            "Sélectionnez deux modèles pour lancer la comparaison.",
        );
    }

    let temperature = temperature_from_creativity(req.creativity.as_deref());
    let (tx, rx) = mpsc::channel::<std::result::Result<Event, Infallible>>(128);
    let bg_state = Arc::clone(&state);

    tokio::spawn(async move {
        let mut outbound_messages = Vec::new();
        let sources = if req.use_documents {
            let hits = bg_state.documents.read().await.retrieve(&prompt, None, 4);
            if !hits.is_empty() {
                outbound_messages.push(ChatMessage {
                    role: "system".to_string(),
                    content: build_rag_system_prompt(&hits),
                });
            }
            hits
        } else {
            Vec::new()
        };
        outbound_messages.push(ChatMessage {
            role: "user".to_string(),
            content: prompt,
        });

        for (side, model_ref) in [("a", model_a), ("b", model_b)] {
            let emit = |evt: CompareStreamEvent| {
                let tx_ref = tx.clone();
                async move {
                    if let Ok(data) = serde_json::to_string(&evt) {
                        let _ = tx_ref.send(Ok(Event::default().data(data))).await;
                    }
                }
            };

            emit(CompareStreamEvent {
                side: side.to_string(),
                phase: "starting".to_string(),
                model_name: model_ref.clone(),
                delta: None,
                done: false,
                stats: None,
                sources: None,
                error: None,
            })
            .await;

            let session = match activate_compare_target(&bg_state, &model_ref).await {
                Ok(s) => s,
                Err(err) => {
                    emit(CompareStreamEvent {
                        side: side.to_string(),
                        phase: "error".to_string(),
                        model_name: model_ref,
                        delta: None,
                        done: true,
                        stats: None,
                        sources: None,
                        error: Some(err.to_string()),
                    })
                    .await;
                    continue;
                }
            };

            let _ = bg_state.events_tx.send(ServerEvent::SessionStarted {
                session: session.clone(),
            });

            let upstream_url = format!(
                "{}/v1/chat/completions",
                session.base_url.trim_end_matches('/')
            );
            let body = json!({
                "model": session.model_id,
                "messages": outbound_messages,
                "stream": true,
                "temperature": temperature,
            });

            let started = Instant::now();
            let resp = match bg_state
                .local_http
                .post(&upstream_url)
                .json(&body)
                .send()
                .await
            {
                Ok(r) if r.status().is_success() => r,
                Ok(r) => {
                    let status = r.status();
                    let err_body = r.text().await.unwrap_or_default();
                    emit(CompareStreamEvent {
                        side: side.to_string(),
                        phase: "error".to_string(),
                        model_name: session.model_name,
                        delta: None,
                        done: true,
                        stats: None,
                        sources: None,
                        error: Some(format!("Erreur ({status}) : {err_body}")),
                    })
                    .await;
                    continue;
                }
                Err(err) => {
                    emit(CompareStreamEvent {
                        side: side.to_string(),
                        phase: "error".to_string(),
                        model_name: session.model_name,
                        delta: None,
                        done: true,
                        stats: None,
                        sources: None,
                        error: Some(err.to_string()),
                    })
                    .await;
                    continue;
                }
            };

            let mut line_buffer = String::new();
            let mut token_count: u64 = 0;
            let mut word_acc = String::new();
            let mut ttft_ms: Option<u64> = None;
            let mut stream = resp.bytes_stream();

            while let Some(chunk_res) = stream.next().await {
                let Ok(chunk) = chunk_res else {
                    break;
                };
                line_buffer.push_str(&String::from_utf8_lossy(&chunk));
                while let Some(newline_idx) = line_buffer.find('\n') {
                    let line = line_buffer[..newline_idx].trim().to_string();
                    line_buffer.drain(..=newline_idx);
                    if let Some(delta) = parse_openai_sse_delta(&line) {
                        if ttft_ms.is_none() {
                            ttft_ms = Some(started.elapsed().as_millis() as u64);
                        }
                        token_count += 1;
                        word_acc.push_str(&delta);
                        emit(CompareStreamEvent {
                            side: side.to_string(),
                            phase: "streaming".to_string(),
                            model_name: session.model_name.clone(),
                            delta: Some(delta),
                            done: false,
                            stats: None,
                            sources: None,
                            error: None,
                        })
                        .await;
                    }
                }
            }

            let elapsed = started.elapsed();
            let elapsed_ms = elapsed.as_millis() as u64;
            let elapsed_secs = elapsed.as_secs_f64().max(0.05);
            let words = word_acc.split_whitespace().count() as f64;
            let tokens_per_sec = ((token_count as f64 / elapsed_secs) * 10.0).round() / 10.0;
            let words_per_sec = ((words / elapsed_secs) * 10.0).round() / 10.0;

            emit(CompareStreamEvent {
                side: side.to_string(),
                phase: "done".to_string(),
                model_name: session.model_name,
                delta: None,
                done: true,
                stats: Some(CompareStats {
                    ttft_ms: ttft_ms.unwrap_or(elapsed_ms),
                    tokens: token_count,
                    tokens_per_sec,
                    words_per_sec,
                    elapsed_ms,
                }),
                sources: if sources.is_empty() {
                    None
                } else {
                    Some(sources.clone())
                },
                error: None,
            })
            .await;
        }
    });

    let out_stream =
        futures_util::stream::unfold(
            rx,
            |mut r| async move { r.recv().await.map(|item| (item, r)) },
        );
    Sse::new(out_stream).into_response()
}

async fn activate_compare_target(
    state: &Arc<AppState>,
    model_ref: &str,
) -> Result<ActiveSessionInfo> {
    if let Some(ollama_name) = parse_ollama_model_id(model_ref) {
        let backend = state.hardware.read().await.recommended_backend;
        let session = state
            .runtime
            .lock()
            .await
            .activate_ollama_session(&state.ollama_url, ollama_name, backend)
            .await;
        return Ok(session);
    }

    let catalog = state.catalog.read().await.clone();
    let model = find_model_by_id(&catalog, model_ref)
        .cloned()
        .ok_or_else(|| LocallmyError::ModelNotFound(model_ref.to_string()))?;

    if !state.storage.is_model_installed(&model.id) {
        return Err(LocallmyError::Other(format!(
            "Le modèle {} n'est pas encore téléchargé sur le disque.",
            model.display_name
        )));
    }

    let hw = state.hardware.read().await.clone();
    let binary_path = state
        .custom_llama_server
        .clone()
        .filter(|p| p.is_file())
        .or_else(|| state.storage.runtime_binary_path().ok().flatten())
        .ok_or_else(|| {
            LocallmyError::RuntimeNotFound(
                "Le moteur llama-server n'est pas encore installé.".to_string(),
            )
        })?;

    let cal_factor = state.calibration.read().await.factor;
    let rec = evaluate_model_calibrated(&hw, &model, Some(model.primary_use_case), cal_factor)
        .ok_or_else(|| {
            LocallmyError::Other(
                "Ce modèle dépasse la mémoire disponible sur votre machine.".to_string(),
            )
        })?;

    let model_path = state.storage.model_path(&model.id)?;
    state
        .runtime
        .lock()
        .await
        .start_model(
            &state.local_http,
            &binary_path,
            &model,
            &model_path,
            &hw,
            &rec,
        )
        .await
}

/// Utility helper exposed for clients assembling `ollama:` references.
pub fn format_ollama_ref(name: &str) -> String {
    ollama_model_id(name)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::default_catalog;
    use crate::hardware::GpuKind;
    use axum::body::{Body, to_bytes};
    use axum::http::Request;
    use tempfile::TempDir;
    use tower::ServiceExt;

    fn test_state() -> (TempDir, Arc<AppState>) {
        let tmp = TempDir::new().unwrap();
        let storage = StorageManager::new(tmp.path().to_path_buf()).unwrap();
        let hw = HardwareProfile {
            os: "linux".into(),
            os_version: "Ubuntu 24.04".into(),
            arch: "x86_64".into(),
            cpu_brand: "Test CPU".into(),
            cpu_physical_cores: 4,
            cpu_logical_cores: 8,
            total_ram_gib: 16.0,
            available_ram_gib: 12.0,
            free_disk_gib: 80.0,
            total_disk_gib: 256.0,
            storage_path: tmp.path().display().to_string(),
            gpus: vec![],
            gpu_kind: GpuKind::None,
            gpu_name: None,
            gpu_vram_gib: None,
            recommended_backend: ComputeBackend::Cpu,
            estimated_memory_bandwidth_gbps: 38.0,
        };
        let state = AppState::new(storage, hw, default_catalog(), None, None);
        (tmp, state)
    }

    async fn spawn_mock_openai_sse() -> String {
        let app = Router::new().route(
            "/v1/chat/completions",
            post(|| async {
                let body = concat!(
                    "data: {\"choices\":[{\"delta\":{\"content\":\"Bonjour \"}}]}\n\n",
                    "data: {\"choices\":[{\"delta\":{\"content\":\"local!\"}}]}\n\n",
                    "data: [DONE]\n\n"
                );
                ([(header::CONTENT_TYPE, "text/event-stream")], body)
            }),
        );
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });
        format!("http://{addr}")
    }

    #[tokio::test]
    async fn serves_embedded_web_assets_and_status_api() {
        let (_tmp, state) = test_state();
        let app = build_router(state);

        let html_resp = app
            .clone()
            .oneshot(Request::builder().uri("/").body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(html_resp.status(), StatusCode::OK);
        let html_bytes = to_bytes(html_resp.into_body(), usize::MAX).await.unwrap();
        let html = String::from_utf8_lossy(&html_bytes);
        assert!(html.contains("locallmy"));

        let status_resp = app
            .oneshot(
                Request::builder()
                    .uri("/api/status")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(status_resp.status(), StatusCode::OK);
        let body = to_bytes(status_resp.into_body(), usize::MAX).await.unwrap();
        let json: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(json["version"], env!("CARGO_PKG_VERSION"));
        assert!(json["recommendations"]["general_chat"]["profiles"].is_array());
        assert!(json["catalog_meta"]["source"].is_string());
        assert!(json["calibration"]["factor"].is_number());
        assert!(json["ollama"]["available"].is_boolean());
        assert!(json["documents"].is_array());
    }

    #[tokio::test]
    async fn rejects_chat_when_no_session_is_active() {
        let (_tmp, state) = test_state();
        let app = build_router(state);

        let resp = app
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/chat")
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        r#"{"messages":[{"role":"user","content":"Bonjour"}]}"#,
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::CONFLICT);
    }

    #[tokio::test]
    async fn deletes_model_and_cleans_storage_via_api() {
        let (_tmp, state) = test_state();
        let path = state.storage.model_path("qwen3-0.6b").unwrap();
        std::fs::write(&path, vec![7u8; 2048]).unwrap();
        let app = build_router(state);

        let del_resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("DELETE")
                    .uri("/api/models/qwen3-0.6b")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(del_resp.status(), StatusCode::OK);
        let body = to_bytes(del_resp.into_body(), usize::MAX).await.unwrap();
        let json: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(json["freed_bytes"], 2048);

        let bad_resp = app
            .oneshot(
                Request::builder()
                    .method("DELETE")
                    .uri("/api/models/bad..id")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(bad_resp.status(), StatusCode::BAD_REQUEST);
    }

    #[tokio::test]
    async fn supports_documents_rag_ollama_chat_benchmark_and_compare() {
        let mock_url = spawn_mock_openai_sse().await;
        let tmp = TempDir::new().unwrap();
        let storage = StorageManager::new(tmp.path().to_path_buf()).unwrap();
        let hw = HardwareProfile {
            os: "windows".into(),
            os_version: "Windows 11".into(),
            arch: "x86_64".into(),
            cpu_brand: "Test CPU".into(),
            cpu_physical_cores: 4,
            cpu_logical_cores: 8,
            total_ram_gib: 16.0,
            available_ram_gib: 12.0,
            free_disk_gib: 80.0,
            total_disk_gib: 256.0,
            storage_path: tmp.path().display().to_string(),
            gpus: vec![],
            gpu_kind: GpuKind::None,
            gpu_name: None,
            gpu_vram_gib: None,
            recommended_backend: ComputeBackend::Cpu,
            estimated_memory_bandwidth_gbps: 38.0,
        };
        let meta = CatalogMetadata {
            source: "builtin".into(),
            updated_at: DEFAULT_CATALOG_UPDATED_AT.into(),
            model_count: default_catalog().len(),
            manifest_url: DEFAULT_CATALOG_MANIFEST_URL.into(),
        };
        let state = AppState::with_options(
            storage,
            hw,
            default_catalog(),
            meta,
            DEFAULT_CATALOG_MANIFEST_URL.into(),
            OllamaStatus::unavailable(mock_url.clone()),
            mock_url.clone(),
            None,
            None,
        );
        let app = build_router(state);

        // 1. Upload markdown document
        let doc_b64 = base64::engine::general_purpose::STANDARD
            .encode("Le code secret du projet locallmy est Alpha-42.");
        let upload_resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/documents")
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        json!({"filename": "memo.md", "content_base64": doc_b64}).to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(upload_resp.status(), StatusCode::CREATED);
        let uploaded: serde_json::Value =
            serde_json::from_slice(&to_bytes(upload_resp.into_body(), usize::MAX).await.unwrap())
                .unwrap();
        let doc_id = uploaded["id"].as_str().unwrap().to_string();

        // 2. Activate mock Ollama model
        let use_resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/ollama/use")
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(r#"{"model":"qwen3:4b"}"#))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(use_resp.status(), StatusCode::OK);

        // 3. Chat with RAG enabled and verify cited sources in SSE stream
        let chat_resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/chat")
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        r#"{"messages":[{"role":"user","content":"Quel est le code secret ?"}],"use_documents":true}"#,
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(chat_resp.status(), StatusCode::OK);
        let chat_sse =
            String::from_utf8_lossy(&to_bytes(chat_resp.into_body(), usize::MAX).await.unwrap())
                .into_owned();
        assert!(chat_sse.contains("Bonjour "));
        assert!(chat_sse.contains("memo.md"));

        // 4. Run live benchmark
        let bench_resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/benchmark")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(bench_resp.status(), StatusCode::OK);
        let bench_json: serde_json::Value =
            serde_json::from_slice(&to_bytes(bench_resp.into_body(), usize::MAX).await.unwrap())
                .unwrap();
        assert_eq!(bench_json["calibration"]["sample_count"], 1);

        // 5. Side-by-side compare across two Ollama model IDs
        let cmp_resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/compare")
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        r#"{"model_a":"ollama:m1","model_b":"ollama:m2","prompt":"Salut"}"#,
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(cmp_resp.status(), StatusCode::OK);
        let cmp_sse =
            String::from_utf8_lossy(&to_bytes(cmp_resp.into_body(), usize::MAX).await.unwrap())
                .into_owned();
        assert!(cmp_sse.contains(r#""side":"a""#));
        assert!(cmp_sse.contains(r#""side":"b""#));

        // 6. Delete uploaded document
        let del_resp = app
            .oneshot(
                Request::builder()
                    .method("DELETE")
                    .uri(format!("/api/documents/{doc_id}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(del_resp.status(), StatusCode::OK);
    }

    #[test]
    fn parses_openai_sse_delta_lines() {
        assert_eq!(
            parse_openai_sse_delta(r#"data: {"choices":[{"delta":{"content":"Bonjour"}}]}"#),
            Some("Bonjour".to_string())
        );
        assert_eq!(parse_openai_sse_delta("data: [DONE]"), None);
        assert_eq!(
            parse_openai_sse_delta(r#"data: {"choices":[{"delta":{}}]}"#),
            None
        );
    }
}
