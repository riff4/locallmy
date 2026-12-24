//! Resumable HTTP downloader with SHA-256 integrity verification and cancellation support.

use std::fs::{self, File};
use std::io::Read;
use std::path::Path;
use std::time::{Duration, Instant};

use futures_util::StreamExt;
use reqwest::header::{CONTENT_RANGE, RANGE};
use reqwest::{Client, StatusCode};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tokio::io::AsyncWriteExt;
use tokio::sync::watch;

use crate::error::{LocallmyError, Result};

const GIB_BYTES: f64 = 1024.0 * 1024.0 * 1024.0;
const PROGRESS_EMIT_INTERVAL: Duration = Duration::from_millis(100);
const HASH_BUFFER_BYTES: usize = 1024 * 1024;

/// High-level phase reported during preparation and download jobs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DownloadPhase {
    Checking,
    Downloading,
    Verifying,
    Extracting,
    Starting,
    Completed,
    Cancelled,
    Failed,
}

/// Progress snapshot emitted while downloading, verifying, extracting, or starting.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DownloadProgress {
    pub phase: DownloadPhase,
    pub downloaded_bytes: u64,
    pub total_bytes: Option<u64>,
    pub percent: f64,
    pub speed_bytes_per_sec: f64,
    #[serde(default)]
    pub eta_seconds: Option<u64>,
    pub message: String,
}

/// Computes estimated remaining download time in seconds from current progress and speed.
pub fn compute_eta_seconds(
    downloaded: u64,
    total: Option<u64>,
    speed_bytes_per_sec: f64,
) -> Option<u64> {
    let total_bytes = total?;
    if downloaded >= total_bytes {
        return Some(0);
    }
    if speed_bytes_per_sec < 1024.0 || !speed_bytes_per_sec.is_finite() {
        return None;
    }
    let remaining = total_bytes.saturating_sub(downloaded) as f64;
    Some((remaining / speed_bytes_per_sec).ceil() as u64)
}

/// Formats an ETA duration in seconds into a concise French string.
pub fn format_eta_fr(seconds: u64) -> String {
    if seconds < 60 {
        format!("{seconds} s")
    } else if seconds < 3600 {
        let mins = seconds / 60;
        let secs = seconds % 60;
        format!("{mins} min {secs:02} s")
    } else {
        let hours = seconds / 3600;
        let mins = (seconds % 3600) / 60;
        format!("{hours} h {mins:02} min")
    }
}

/// Downloads `url` into `dest_path` using `part_path` for HTTP Range resumption.
///
/// If cancelled via `cancel`, the `.part` file is intentionally preserved so the
/// next attempt can resume where it stopped. On SHA-256 mismatch, the `.part`
/// file is deleted and [`LocallmyError::ChecksumMismatch`] is returned.
#[allow(clippy::too_many_arguments)]
pub async fn download_file_resumable<F>(
    client: &Client,
    url: &str,
    dest_path: &Path,
    part_path: &Path,
    expected_sha256: Option<&str>,
    expected_size: Option<u64>,
    free_disk_bytes: Option<u64>,
    disk_margin_bytes: u64,
    cancel: Option<&watch::Receiver<bool>>,
    mut on_progress: F,
) -> Result<u64>
where
    F: FnMut(DownloadProgress) + Send,
{
    if let Some(parent) = dest_path.parent() {
        fs::create_dir_all(parent)?;
    }
    if let Some(parent) = part_path.parent() {
        fs::create_dir_all(parent)?;
    }

    check_cancelled(cancel)?;

    let existing_len = fs::metadata(part_path)
        .ok()
        .filter(|m| m.is_file())
        .map(|m| m.len())
        .unwrap_or(0);

    if let (Some(total), Some(free)) = (expected_size, free_disk_bytes) {
        let remaining = total.saturating_sub(existing_len);
        let required = remaining.saturating_add(disk_margin_bytes);
        if free < required {
            return Err(LocallmyError::InsufficientDisk {
                free_gib: free as f64 / GIB_BYTES,
                required_gib: required as f64 / GIB_BYTES,
            });
        }
    }

    on_progress(DownloadProgress {
        phase: DownloadPhase::Checking,
        downloaded_bytes: existing_len,
        total_bytes: expected_size,
        percent: compute_percent(existing_len, expected_size),
        speed_bytes_per_sec: 0.0,
        eta_seconds: None,
        message: "Préparation du téléchargement…".to_string(),
    });

    let mut req = client.get(url);
    if existing_len > 0 {
        req = req.header(RANGE, format!("bytes={existing_len}-"));
    }

    let response = req.send().await?;
    let status = response.status();

    let (mut file, mut downloaded, total_bytes, skip_body) = match status {
        StatusCode::PARTIAL_CONTENT => {
            let total = response
                .headers()
                .get(CONTENT_RANGE)
                .and_then(|v| v.to_str().ok())
                .and_then(parse_content_range_total)
                .or_else(|| response.content_length().map(|len| existing_len + len))
                .or(expected_size);
            let f = tokio::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(part_path)
                .await?;
            (f, existing_len, total, false)
        }
        StatusCode::OK => {
            let total = response.content_length().or(expected_size);
            let f = tokio::fs::OpenOptions::new()
                .create(true)
                .write(true)
                .truncate(true)
                .open(part_path)
                .await?;
            (f, 0, total, false)
        }
        StatusCode::RANGE_NOT_SATISFIABLE => {
            let f = tokio::fs::OpenOptions::new()
                .read(true)
                .write(true)
                .open(part_path)
                .await?;
            (f, existing_len, expected_size.or(Some(existing_len)), true)
        }
        _ => {
            return Err(LocallmyError::Other(format!(
                "Téléchargement refusé par le serveur (HTTP {status}) pour {url}"
            )));
        }
    };

    if !skip_body {
        let start = Instant::now();
        let bytes_at_start = downloaded;
        let mut last_emit = Instant::now()
            .checked_sub(PROGRESS_EMIT_INTERVAL)
            .unwrap_or_else(Instant::now);
        let mut last_sample_time = start;
        let mut last_sample_bytes = downloaded;
        let mut smoothed_speed: f64 = 0.0;

        let mut stream = response.bytes_stream();
        while let Some(chunk_res) = stream.next().await {
            check_cancelled(cancel)?;
            let chunk = chunk_res?;
            file.write_all(&chunk).await?;
            downloaded += chunk.len() as u64;

            let now = Instant::now();
            if now.duration_since(last_emit) >= PROGRESS_EMIT_INTERVAL {
                let elapsed = start.elapsed().as_secs_f64().max(0.001);
                let cumulative_speed = downloaded.saturating_sub(bytes_at_start) as f64 / elapsed;
                let window_secs = now.duration_since(last_sample_time).as_secs_f64();
                if window_secs >= 0.05 {
                    let window_speed =
                        downloaded.saturating_sub(last_sample_bytes) as f64 / window_secs;
                    smoothed_speed = if smoothed_speed <= 0.0 {
                        cumulative_speed.max(window_speed)
                    } else {
                        0.35 * window_speed + 0.65 * smoothed_speed
                    };
                    last_sample_time = now;
                    last_sample_bytes = downloaded;
                } else if smoothed_speed <= 0.0 {
                    smoothed_speed = cumulative_speed;
                }

                let eta_seconds = compute_eta_seconds(downloaded, total_bytes, smoothed_speed);
                let speed_mb = smoothed_speed / 1_048_576.0;
                let message = format!("Téléchargement en cours ({speed_mb:.1} Mo/s)…");
                on_progress(DownloadProgress {
                    phase: DownloadPhase::Downloading,
                    downloaded_bytes: downloaded,
                    total_bytes,
                    percent: compute_percent(downloaded, total_bytes),
                    speed_bytes_per_sec: smoothed_speed,
                    eta_seconds,
                    message,
                });
                last_emit = now;
            }
        }

        let elapsed = start.elapsed().as_secs_f64().max(0.001);
        let speed = downloaded.saturating_sub(bytes_at_start) as f64 / elapsed;
        on_progress(DownloadProgress {
            phase: DownloadPhase::Downloading,
            downloaded_bytes: downloaded,
            total_bytes: total_bytes.or(Some(downloaded)),
            percent: compute_percent(downloaded, total_bytes.or(Some(downloaded))),
            speed_bytes_per_sec: speed,
            eta_seconds: Some(0),
            message: "Téléchargement terminé.".to_string(),
        });
    }

    file.flush().await?;
    file.sync_all().await?;
    drop(file);

    check_cancelled(cancel)?;

    if let Some(expected) = expected_sha256 {
        on_progress(DownloadProgress {
            phase: DownloadPhase::Verifying,
            downloaded_bytes: downloaded,
            total_bytes: total_bytes.or(Some(downloaded)),
            percent: 100.0,
            speed_bytes_per_sec: 0.0,
            eta_seconds: None,
            message: "Vérification d'intégrité SHA-256…".to_string(),
        });

        let verify_path = part_path.to_path_buf();
        let expected_owned = expected.to_string();
        let verify_res =
            tokio::task::spawn_blocking(move || verify_file_sha256(&verify_path, &expected_owned))
                .await
                .map_err(|e| {
                    LocallmyError::Other(format!("Tâche de vérification interrompue : {e}"))
                })?;

        if let Err(err) = verify_res {
            let _ = fs::remove_file(part_path);
            return Err(err);
        }
    }

    if dest_path.exists() {
        let _ = fs::remove_file(dest_path);
    }
    fs::rename(part_path, dest_path)?;

    on_progress(DownloadProgress {
        phase: DownloadPhase::Completed,
        downloaded_bytes: downloaded,
        total_bytes: Some(downloaded),
        percent: 100.0,
        speed_bytes_per_sec: 0.0,
        eta_seconds: None,
        message: "Fichier vérifié et prêt.".to_string(),
    });

    Ok(downloaded)
}

/// Computes the lowercase hex SHA-256 digest of a file and compares it to `expected_hex`.
pub fn verify_file_sha256(path: &Path, expected_hex: &str) -> Result<()> {
    let actual = compute_file_sha256(path)?;
    let expected = expected_hex.trim().to_ascii_lowercase();
    if actual != expected {
        return Err(LocallmyError::ChecksumMismatch { expected, actual });
    }
    Ok(())
}

/// Streams a file through SHA-256 and returns the lowercase hexadecimal digest.
pub fn compute_file_sha256(path: &Path) -> Result<String> {
    let mut file = File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buffer = vec![0u8; HASH_BUFFER_BYTES];
    loop {
        let read = file.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
    }
    Ok(hex::encode(hasher.finalize()))
}

fn check_cancelled(cancel: Option<&watch::Receiver<bool>>) -> Result<()> {
    if cancel.is_some_and(|rx| *rx.borrow()) {
        return Err(LocallmyError::Cancelled);
    }
    Ok(())
}

fn compute_percent(downloaded: u64, total: Option<u64>) -> f64 {
    match total {
        Some(t) if t > 0 => ((downloaded as f64 / t as f64) * 100.0).clamp(0.0, 100.0),
        _ => 0.0,
    }
}

fn parse_content_range_total(header_value: &str) -> Option<u64> {
    let (_, total_part) = header_value.rsplit_once('/')?;
    let trimmed = total_part.trim();
    if trimmed == "*" {
        None
    } else {
        trimmed.parse::<u64>().ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::Router;
    use axum::body::Body;
    use axum::extract::State;
    use axum::http::{HeaderMap, Response, header};
    use axum::routing::get;
    use std::sync::Arc;
    use tempfile::TempDir;
    use tokio::net::TcpListener;

    async fn serve_bytes(State(data): State<Arc<Vec<u8>>>, headers: HeaderMap) -> Response<Body> {
        if let Some(range) = headers.get(header::RANGE).and_then(|v| v.to_str().ok())
            && let Some(start_str) = range
                .strip_prefix("bytes=")
                .and_then(|s| s.strip_suffix('-'))
            && let Ok(start) = start_str.parse::<usize>()
        {
            if start >= data.len() {
                return Response::builder()
                    .status(StatusCode::RANGE_NOT_SATISFIABLE)
                    .body(Body::empty())
                    .unwrap();
            }
            let slice = data[start..].to_vec();
            let content_range = format!("bytes {start}-{}/{}", data.len() - 1, data.len());
            return Response::builder()
                .status(StatusCode::PARTIAL_CONTENT)
                .header(header::CONTENT_RANGE, content_range)
                .header(header::CONTENT_LENGTH, slice.len())
                .body(Body::from(slice))
                .unwrap();
        }

        Response::builder()
            .status(StatusCode::OK)
            .header(header::CONTENT_LENGTH, data.len())
            .body(Body::from(data.as_ref().clone()))
            .unwrap()
    }

    async fn start_mock_server(payload: Vec<u8>) -> String {
        let app = Router::new()
            .route("/file.bin", get(serve_bytes))
            .with_state(Arc::new(payload));
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });
        format!("http://{addr}/file.bin")
    }

    #[tokio::test]
    async fn resumes_partial_download_and_verifies_sha256() {
        let payload: Vec<u8> = (0..4096).map(|i| (i % 251) as u8).collect();
        let mut hasher = Sha256::new();
        hasher.update(&payload);
        let expected_sha = hex::encode(hasher.finalize());

        let url = start_mock_server(payload.clone()).await;
        let tmp = TempDir::new().unwrap();
        let dest = tmp.path().join("model.gguf");
        let part = tmp.path().join("model.gguf.part");
        // Seed the first 1000 bytes to force HTTP 206 resume.
        fs::write(&part, &payload[..1000]).unwrap();

        let client = Client::builder().no_proxy().build().unwrap();
        let mut phases = Vec::new();
        let total = download_file_resumable(
            &client,
            &url,
            &dest,
            &part,
            Some(&expected_sha),
            Some(payload.len() as u64),
            Some(10_000_000),
            0,
            None,
            |p| phases.push(p.phase),
        )
        .await
        .unwrap();

        assert_eq!(total, payload.len() as u64);
        assert_eq!(fs::read(&dest).unwrap(), payload);
        assert!(!part.exists());
        assert!(phases.contains(&DownloadPhase::Verifying));
        assert!(phases.contains(&DownloadPhase::Completed));
    }

    #[tokio::test]
    async fn deletes_part_file_on_checksum_mismatch() {
        let payload = b"corrupted payload data".to_vec();
        let url = start_mock_server(payload).await;
        let tmp = TempDir::new().unwrap();
        let dest = tmp.path().join("bad.gguf");
        let part = tmp.path().join("bad.gguf.part");

        let client = Client::builder().no_proxy().build().unwrap();
        let err = download_file_resumable(
            &client,
            &url,
            &dest,
            &part,
            Some("0000000000000000000000000000000000000000000000000000000000000000"),
            None,
            None,
            0,
            None,
            |_| {},
        )
        .await
        .unwrap_err();

        assert!(matches!(err, LocallmyError::ChecksumMismatch { .. }));
        assert!(!dest.exists());
        assert!(!part.exists());
    }

    #[tokio::test]
    async fn rejects_when_free_disk_below_margin() {
        let tmp = TempDir::new().unwrap();
        let client = Client::new();
        let err = download_file_resumable(
            &client,
            "http://127.0.0.1:1/unused",
            &tmp.path().join("m.gguf"),
            &tmp.path().join("m.gguf.part"),
            None,
            Some(5_000_000),
            Some(6_000_000),
            2_000_000,
            None,
            |_| {},
        )
        .await
        .unwrap_err();

        assert!(matches!(err, LocallmyError::InsufficientDisk { .. }));
    }

    #[test]
    fn computes_and_formats_eta_properly() {
        assert_eq!(compute_eta_seconds(100, None, 10_000.0), None);
        assert_eq!(compute_eta_seconds(100, Some(1000), 100.0), None);
        assert_eq!(compute_eta_seconds(1000, Some(1000), 10_000.0), Some(0));
        assert_eq!(compute_eta_seconds(0, Some(100_000), 10_000.0), Some(10));
        assert_eq!(format_eta_fr(45), "45 s");
        assert_eq!(format_eta_fr(135), "2 min 15 s");
        assert_eq!(format_eta_fr(3900), "1 h 05 min");
    }
}
