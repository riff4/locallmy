//! Live speed mini-benchmark and hardware speed-estimate calibration.

use std::fs;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use futures_util::StreamExt;
use reqwest::Client;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::error::{LocallmyError, Result};
use crate::hardware::ComputeBackend;
use crate::runtime::ActiveSessionInfo;
use crate::storage::StorageManager;

const MAX_BENCHMARK_HISTORY: usize = 20;
const BENCHMARK_PROMPT: &str =
    "Explique en quatre phrases courtes et claires comment fonctionne un processeur d'ordinateur.";

/// Result of a single live inference benchmark against a running local model.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BenchmarkResult {
    pub model_id: String,
    pub model_name: String,
    pub backend: ComputeBackend,
    pub ttft_ms: u64,
    pub tokens_generated: u64,
    pub tokens_per_sec: f64,
    pub words_per_sec: f64,
    pub elapsed_ms: u64,
    pub estimated_tokens_per_sec: f64,
    pub calibration_factor: f64,
    pub measured_at_unix: u64,
}

/// Persisted calibration multiplier and history of recent benchmarks.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CalibrationProfile {
    pub factor: f64,
    pub sample_count: u32,
    pub results: Vec<BenchmarkResult>,
}

impl Default for CalibrationProfile {
    fn default() -> Self {
        Self {
            factor: 1.0,
            sample_count: 0,
            results: Vec::new(),
        }
    }
}

/// Loads persisted benchmark calibration data or returns defaults (`factor = 1.0`).
pub fn load_calibration(storage: &StorageManager) -> CalibrationProfile {
    let path = storage.benchmarks_path();
    let Ok(raw) = fs::read_to_string(path) else {
        return CalibrationProfile::default();
    };
    serde_json::from_str::<CalibrationProfile>(&raw).unwrap_or_default()
}

/// Writes benchmark calibration data to disk.
pub fn save_calibration(storage: &StorageManager, profile: &CalibrationProfile) -> Result<()> {
    storage.ensure_dirs()?;
    let json = serde_json::to_string_pretty(profile)?;
    fs::write(storage.benchmarks_path(), json)?;
    Ok(())
}

/// Records a benchmark measurement, retains the most recent 20 samples, and updates `factor`.
pub fn record_benchmark(profile: &mut CalibrationProfile, result: BenchmarkResult) {
    profile.results.push(result);
    if profile.results.len() > MAX_BENCHMARK_HISTORY {
        let overflow = profile.results.len() - MAX_BENCHMARK_HISTORY;
        profile.results.drain(0..overflow);
    }

    let sum: f64 = profile
        .results
        .iter()
        .map(|r| r.calibration_factor.clamp(0.25, 4.0))
        .sum();
    let count = profile.results.len().max(1);
    profile.sample_count = profile.results.len() as u32;
    profile.factor = ((sum / count as f64) * 100.0).round() / 100.0;
}

/// Extracts a content delta from a single OpenAI-compatible SSE `data:` line.
pub fn parse_openai_sse_delta(line: &str) -> Option<String> {
    let data = line.strip_prefix("data:")?.trim();
    if data.is_empty() || data == "[DONE]" {
        return None;
    }
    let val: serde_json::Value = serde_json::from_str(data).ok()?;
    let delta = val
        .get("choices")?
        .get(0)?
        .get("delta")?
        .get("content")?
        .as_str()?;
    if delta.is_empty() {
        None
    } else {
        Some(delta.to_string())
    }
}

/// Runs a deterministic short streaming prompt against `session` to measure TTFT and speed.
pub async fn run_live_benchmark(
    client: &Client,
    session: &ActiveSessionInfo,
    estimated_tps: f64,
) -> Result<BenchmarkResult> {
    let url = format!(
        "{}/v1/chat/completions",
        session.base_url.trim_end_matches('/')
    );
    let body = json!({
        "model": session.model_id,
        "messages": [
            { "role": "user", "content": BENCHMARK_PROMPT }
        ],
        "stream": true,
        "temperature": 0.2,
        "max_tokens": 96,
    });

    let started = Instant::now();
    let resp = client.post(&url).json(&body).send().await?;
    if !resp.status().is_success() {
        let status = resp.status();
        let text = resp.text().await.unwrap_or_default();
        return Err(LocallmyError::Other(format!(
            "Échec du benchmark (HTTP {status}) : {text}"
        )));
    }

    let mut buffer = String::new();
    let mut output_text = String::new();
    let mut tokens_generated: u64 = 0;
    let mut ttft_ms: Option<u64> = None;
    let mut stream = resp.bytes_stream();

    while let Some(chunk_res) = stream.next().await {
        let chunk = chunk_res?;
        buffer.push_str(&String::from_utf8_lossy(&chunk));
        while let Some(idx) = buffer.find('\n') {
            let line = buffer[..idx].trim().to_string();
            buffer.drain(..=idx);
            if let Some(delta) = parse_openai_sse_delta(&line) {
                if ttft_ms.is_none() {
                    ttft_ms = Some(started.elapsed().as_millis() as u64);
                }
                tokens_generated += 1;
                output_text.push_str(&delta);
            }
        }
    }

    let elapsed = started.elapsed();
    let elapsed_ms = elapsed.as_millis() as u64;
    let elapsed_secs = elapsed.as_secs_f64().max(0.05);
    let ttft_val = ttft_ms.unwrap_or(elapsed_ms);

    let words = output_text.split_whitespace().count() as f64;
    let tokens_per_sec = ((tokens_generated as f64 / elapsed_secs) * 10.0).round() / 10.0;
    let words_per_sec = ((words / elapsed_secs) * 10.0).round() / 10.0;

    let base_estimate = estimated_tps.max(0.5);
    let raw_factor = if tokens_per_sec > 0.0 {
        (tokens_per_sec / base_estimate).clamp(0.25, 4.0)
    } else {
        1.0
    };
    let calibration_factor = (raw_factor * 100.0).round() / 100.0;

    let measured_at_unix = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);

    Ok(BenchmarkResult {
        model_id: session.model_id.clone(),
        model_name: session.model_name.clone(),
        backend: session.backend,
        ttft_ms: ttft_val,
        tokens_generated,
        tokens_per_sec,
        words_per_sec,
        elapsed_ms,
        estimated_tokens_per_sec: (base_estimate * 10.0).round() / 10.0,
        calibration_factor,
        measured_at_unix,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::runtime::SessionProvider;
    use axum::Router;
    use axum::http::header;
    use axum::routing::post;
    use tempfile::TempDir;
    use tokio::net::TcpListener;

    #[test]
    fn averages_and_clamps_calibration_and_persists() {
        let tmp = TempDir::new().unwrap();
        let storage = StorageManager::new(tmp.path().to_path_buf()).unwrap();
        let mut profile = load_calibration(&storage);
        assert_eq!(profile.factor, 1.0);
        assert_eq!(profile.sample_count, 0);

        record_benchmark(
            &mut profile,
            BenchmarkResult {
                model_id: "m1".into(),
                model_name: "M1".into(),
                backend: ComputeBackend::Cpu,
                ttft_ms: 120,
                tokens_generated: 40,
                tokens_per_sec: 12.0,
                words_per_sec: 9.0,
                elapsed_ms: 3300,
                estimated_tokens_per_sec: 10.0,
                calibration_factor: 1.2,
                measured_at_unix: 100,
            },
        );
        record_benchmark(
            &mut profile,
            BenchmarkResult {
                model_id: "m2".into(),
                model_name: "M2".into(),
                backend: ComputeBackend::Cpu,
                ttft_ms: 100,
                tokens_generated: 40,
                tokens_per_sec: 100.0,
                words_per_sec: 70.0,
                elapsed_ms: 400,
                estimated_tokens_per_sec: 10.0,
                calibration_factor: 10.0, // clamped to 4.0
                measured_at_unix: 200,
            },
        );
        assert_eq!(profile.sample_count, 2);
        assert!((profile.factor - 2.6).abs() < 0.01);

        save_calibration(&storage, &profile).unwrap();
        let reloaded = load_calibration(&storage);
        assert_eq!(reloaded, profile);
    }

    #[tokio::test]
    async fn measures_ttft_and_speed_against_mock_sse_server() {
        let app = Router::new().route(
            "/v1/chat/completions",
            post(|| async {
                let body = concat!(
                    "data: {\"choices\":[{\"delta\":{\"content\":\"Un \"}}]}\n\n",
                    "data: {\"choices\":[{\"delta\":{\"content\":\"processeur \"}}]}\n\n",
                    "data: {\"choices\":[{\"delta\":{\"content\":\"calcule \"}}]}\n\n",
                    "data: {\"choices\":[{\"delta\":{\"content\":\"vite.\"}}]}\n\n",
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

        let session = ActiveSessionInfo {
            provider: SessionProvider::Ollama,
            model_id: "mock".into(),
            model_name: "Mock".into(),
            base_url: format!("http://{addr}"),
            port: addr.port(),
            pid: 0,
            backend: ComputeBackend::Cpu,
            ctx_size: 4096,
            gpu_layers: 0,
            started_at_unix: 0,
        };
        let client = Client::builder().no_proxy().build().unwrap();
        let res = run_live_benchmark(&client, &session, 10.0).await.unwrap();
        assert_eq!(res.tokens_generated, 4);
        assert!(res.tokens_per_sec > 0.0);
        assert!(res.words_per_sec > 0.0);
        assert!(res.calibration_factor >= 0.25 && res.calibration_factor <= 4.0);
    }
}
