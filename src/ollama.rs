//! Optional integration with an already-installed local Ollama daemon.

use std::env;
use std::time::Duration;

use reqwest::Client;
use serde::{Deserialize, Serialize};

pub const DEFAULT_OLLAMA_URL: &str = "http://127.0.0.1:11434";
const PROBE_TIMEOUT: Duration = Duration::from_millis(800);

/// Summary of a model currently available in the user's local Ollama installation.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OllamaModel {
    pub name: String,
    pub size_bytes: u64,
    pub parameter_size: Option<String>,
    pub quantization_level: Option<String>,
    pub family: Option<String>,
}

/// Reachability and model inventory of a local Ollama daemon.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OllamaStatus {
    pub available: bool,
    pub base_url: String,
    pub version: Option<String>,
    pub models: Vec<OllamaModel>,
}

impl OllamaStatus {
    pub fn unavailable(base_url: impl Into<String>) -> Self {
        Self {
            available: false,
            base_url: base_url.into(),
            version: None,
            models: Vec::new(),
        }
    }
}

/// Resolves the target Ollama base URL from env vars or defaults to `http://127.0.0.1:11434`.
pub fn resolve_ollama_url() -> String {
    if let Ok(custom) = env::var("LOCALLMY_OLLAMA_URL")
        && let Some(normalized) = normalize_ollama_url(&custom)
    {
        return normalized;
    }
    if let Ok(host) = env::var("OLLAMA_HOST")
        && let Some(normalized) = normalize_ollama_url(&host)
    {
        return normalized;
    }
    DEFAULT_OLLAMA_URL.to_string()
}

/// Normalizes a user-supplied Ollama URL/host (adds `http://` if missing, strips trailing `/`).
pub fn normalize_ollama_url(raw: &str) -> Option<String> {
    let trimmed = raw.trim().trim_end_matches('/');
    if trimmed.is_empty() {
        return None;
    }
    if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
        Some(trimmed.to_string())
    } else {
        Some(format!("http://{trimmed}"))
    }
}

/// Prefixes an Ollama model name into a unified `locallmy` identifier.
pub fn ollama_model_id(name: &str) -> String {
    format!("ollama:{name}")
}

/// Extracts the raw Ollama model name from an `ollama:<name>` identifier.
pub fn parse_ollama_model_id(id: &str) -> Option<&str> {
    id.strip_prefix("ollama:")
        .map(str::trim)
        .filter(|s| !s.is_empty())
}

#[derive(Debug, Deserialize)]
struct TagsResponse {
    #[serde(default)]
    models: Vec<TagEntry>,
}

#[derive(Debug, Deserialize)]
struct TagEntry {
    name: String,
    #[serde(default)]
    size: u64,
    #[serde(default)]
    details: Option<TagDetails>,
}

#[derive(Debug, Deserialize)]
struct TagDetails {
    #[serde(default)]
    parameter_size: Option<String>,
    #[serde(default)]
    quantization_level: Option<String>,
    #[serde(default)]
    family: Option<String>,
}

#[derive(Debug, Deserialize)]
struct VersionResponse {
    #[serde(default)]
    version: Option<String>,
}

/// Quickly probes a local Ollama instance without slowing startup if it is not installed.
pub async fn probe_ollama(client: &Client, base_url: &str) -> OllamaStatus {
    let base = normalize_ollama_url(base_url).unwrap_or_else(|| DEFAULT_OLLAMA_URL.to_string());
    let tags_url = format!("{base}/api/tags");

    let Ok(resp) = client.get(&tags_url).timeout(PROBE_TIMEOUT).send().await else {
        return OllamaStatus::unavailable(base);
    };
    if !resp.status().is_success() {
        return OllamaStatus::unavailable(base);
    }

    let Ok(tags) = resp.json::<TagsResponse>().await else {
        return OllamaStatus::unavailable(base);
    };

    let version_url = format!("{base}/api/version");
    let version = match client.get(&version_url).timeout(PROBE_TIMEOUT).send().await {
        Ok(r) if r.status().is_success() => r
            .json::<VersionResponse>()
            .await
            .ok()
            .and_then(|v| v.version),
        _ => None,
    };

    let models = tags
        .models
        .into_iter()
        .map(|entry| {
            let (parameter_size, quantization_level, family) = match entry.details {
                Some(d) => (d.parameter_size, d.quantization_level, d.family),
                None => (None, None, None),
            };
            OllamaModel {
                name: entry.name,
                size_bytes: entry.size,
                parameter_size,
                quantization_level,
                family,
            }
        })
        .collect();

    OllamaStatus {
        available: true,
        base_url: base,
        version,
        models,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::Router;
    use axum::http::header;
    use axum::routing::get;
    use tokio::net::TcpListener;

    #[test]
    fn normalizes_urls_and_model_ids() {
        assert_eq!(
            normalize_ollama_url("127.0.0.1:11434/"),
            Some("http://127.0.0.1:11434".to_string())
        );
        assert_eq!(
            normalize_ollama_url("https://localhost:11434///"),
            Some("https://localhost:11434".to_string())
        );
        assert_eq!(normalize_ollama_url("   "), None);

        assert_eq!(ollama_model_id("llama3.2:3b"), "ollama:llama3.2:3b");
        assert_eq!(
            parse_ollama_model_id("ollama:llama3.2:3b"),
            Some("llama3.2:3b")
        );
        assert_eq!(parse_ollama_model_id("qwen3-4b"), None);
    }

    #[tokio::test]
    async fn probes_mock_ollama_server() {
        let app = Router::new()
            .route(
                "/api/tags",
                get(|| async {
                    (
                        [(header::CONTENT_TYPE, "application/json")],
                        r#"{"models":[{"name":"qwen3:4b","size":2500000000,"details":{"parameter_size":"4.0B","quantization_level":"Q4_K_M","family":"qwen3"}}]}"#,
                    )
                }),
            )
            .route(
                "/api/version",
                get(|| async {
                    (
                        [(header::CONTENT_TYPE, "application/json")],
                        r#"{"version":"0.6.5"}"#,
                    )
                }),
            );

        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });

        let client = Client::builder().no_proxy().build().unwrap();
        let status = probe_ollama(&client, &format!("http://{addr}")).await;
        assert!(status.available);
        assert_eq!(status.version.as_deref(), Some("0.6.5"));
        assert_eq!(status.models.len(), 1);
        assert_eq!(status.models[0].name, "qwen3:4b");
        assert_eq!(status.models[0].parameter_size.as_deref(), Some("4.0B"));
    }

    #[tokio::test]
    async fn returns_unavailable_fast_when_unreachable() {
        let client = Client::new();
        let status = probe_ollama(&client, "http://127.0.0.1:1").await;
        assert!(!status.available);
        assert!(status.models.is_empty());
    }
}
