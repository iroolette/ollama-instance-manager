//! HTTP-клиент Ollama: version, tags, ps, pull.

use serde::{Deserialize, Serialize};
use tokio::sync::mpsc;

use crate::error::{AppError, AppResult};

/// Загруженная модель из `/api/ps`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct LoadedModel {
    /// Полное имя модели (например, `qwen3:8b`).
    pub name: String,
    /// Объём в VRAM, байты (`size_vram`).
    #[serde(default)]
    pub size_vram: u64,
    /// Время истечения (`expires_at`), как возвращает Ollama.
    #[serde(default)]
    pub expires_at: Option<String>,
}

/// Модель из `/api/tags` (установленная модель).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ModelInfo {
    /// Полное имя модели.
    pub name: String,
    /// Размер на диске, байты.
    #[serde(default)]
    pub size: u64,
    /// Дата изменения (ISO-строка Ollama).
    #[serde(default)]
    pub modified_at: Option<String>,
    /// Digest модели.
    #[serde(default)]
    pub digest: Option<String>,
}

/// Прогресс скачивания модели через `/api/pull`.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct PullProgress {
    /// Имя скачиваемой модели.
    pub model: String,
    /// Текущий статус от Ollama (`pulling manifest`, `downloading`, ...).
    pub status: String,
    /// Digest текущего слоя.
    pub digest: Option<String>,
    /// Всего байт в текущем слое.
    pub total: Option<u64>,
    /// Скачано байт в текущем слое.
    pub completed: Option<u64>,
}

impl PullProgress {
    /// Процент завершения текущего слоя (0..=100).
    pub fn percent(&self) -> u16 {
        match (self.completed, self.total) {
            (Some(done), Some(total)) if total > 0 => {
                ((done as u128 * 100) / total as u128).min(100) as u16
            }
            _ => 0,
        }
    }
}

/// Ответ Ollama на `/api/pull` (каждая строка NDJSON).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PullResponse {
    pub model: String,
    pub status: String,
    #[serde(default)]
    pub digest: Option<String>,
    #[serde(default)]
    pub total: Option<u64>,
    #[serde(default)]
    pub completed: Option<u64>,
}

/// Асинхронный HTTP-клиент к одному инстансу Ollama.
#[derive(Debug, Clone)]
pub struct OllamaClient {
    base_url: String,
    http: reqwest::Client,
}

impl OllamaClient {
    /// Создать клиент для `http://{host}:{port}`.
    pub fn new(host: &str, port: u16) -> Self {
        Self {
            base_url: format!("http://{host}:{port}"),
            http: reqwest::Client::new(),
        }
    }

    /// Базовый URL инстанса.
    pub fn base_url(&self) -> &str {
        &self.base_url
    }

    /// `GET /api/version` → строка версии.
    pub async fn version(&self) -> AppResult<String> {
        let url = format!("{}/api/version", self.base_url);
        let resp = self.http.get(&url).send().await?;
        if !resp.status().is_success() {
            return Err(AppError::Http(resp.error_for_status().unwrap_err()));
        }
        let body: serde_json::Value = resp.json().await?;
        match body["version"].as_str() {
            Some(s) => Ok(s.to_string()),
            None => Ok(String::new()),
        }
    }

    /// `GET /api/tags` → список установленных моделей.
    pub async fn tags(&self) -> AppResult<Vec<ModelInfo>> {
        let url = format!("{}/api/tags", self.base_url);
        let resp = self.http.get(&url).send().await?;
        if !resp.status().is_success() {
            return Err(AppError::Http(resp.error_for_status().unwrap_err()));
        }
        let body: serde_json::Value = resp.json().await?;
        let models = match body["models"].as_array() {
            Some(arr) => arr,
            None => &vec![],
        };
        let mut result = Vec::new();
        for m in models.iter() {
            let info = ModelInfo {
                name: m["name"].as_str().unwrap_or("").to_string(),
                size: m["size"].as_u64().unwrap_or(0),
                modified_at: m["modified_at"].as_str().map(|s| s.to_string()),
                digest: m["digest"].as_str().map(|s| s.to_string()),
            };
            result.push(info);
        }
        Ok(result)
    }

    /// `GET /api/ps` → список загруженных моделей.
    pub async fn ps(&self) -> AppResult<Vec<LoadedModel>> {
        let url = format!("{}/api/ps", self.base_url);
        let resp = self.http.get(&url).send().await?;
        if !resp.status().is_success() {
            return Err(AppError::Http(resp.error_for_status().unwrap_err()));
        }
        let body: serde_json::Value = resp.json().await?;
        let models = match body["models"].as_array() {
            Some(arr) => arr,
            None => &vec![],
        };
        let mut result = Vec::new();
        for m in models.iter() {
            let info = LoadedModel {
                name: m["name"].as_str().unwrap_or("").to_string(),
                size_vram: m["size_vram"].as_u64().unwrap_or(0),
                expires_at: m["expires_at"].as_str().map(|s| s.to_string()),
            };
            result.push(info);
        }
        Ok(result)
    }

    /// `DELETE /api/delete` — удалить модель.
    pub async fn delete(&self, model: &str) -> AppResult<()> {
        let url = format!("{}/api/delete", self.base_url);
        let payload = serde_json::json!({ "model": model });
        let resp = self.http.delete(&url).json(&payload).send().await?;
        if !resp.status().is_success() {
            return Err(AppError::Http(resp.error_for_status().unwrap_err()));
        }
        Ok(())
    }

    /// `POST /api/pull` с потоковой передачей прогресса в канал.
    pub async fn pull(
        &self,
        model: &str,
        progress: mpsc::UnboundedSender<PullProgress>,
    ) -> AppResult<()> {
        let url = format!("{}/api/pull", self.base_url);
        let payload = serde_json::json!({
            "model": model,
            "stream": true
        });
        let resp = self.http.post(&url).json(&payload).send().await?;
        if !resp.status().is_success() {
            return Err(AppError::Http(resp.error_for_status().unwrap_err()));
        }

        let bytes = resp.bytes().await?;
        let text = String::from_utf8_lossy(&bytes);
        let mut progress_sent = false;
        for line in text.lines() {
            let line = line.trim();
            if line.is_empty() {
                continue;
            }
            match serde_json::from_str::<PullResponse>(line) {
                Ok(resp) => {
                    let prog = PullProgress {
                        model: resp.model,
                        status: resp.status,
                        digest: resp.digest,
                        total: resp.total,
                        completed: resp.completed,
                    };
                    if prog.status == "success" {
                        tracing::info!(model = prog.model, "pull завершён");
                        progress_sent = true;
                        break;
                    }
                    let _ = progress.send(prog);
                }
                Err(e) => {
                    tracing::warn!(error = %e, "ошибка парсинга NDJSON pull");
                }
            }
        }
        if !progress_sent {
            tracing::warn!(model = model, "pull stream завершён без success");
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mockito::Server;

    fn make_client(server_url: String) -> OllamaClient {
        let url = server_url.trim_end_matches('/');
        OllamaClient {
            base_url: url.to_string(),
            http: reqwest::Client::new(),
        }
    }

    #[tokio::test]
    async fn version_success() {
        let mut server = Server::new_async().await;
        server
            .mock("GET", "/api/version")
            .with_status(200)
            .with_body(r#"{"version":"0.40.6"}"#)
            .create();

        let client = make_client(server.url());
        let ver = client.version().await.unwrap();
        assert_eq!(ver, "0.40.6");
    }

    #[tokio::test]
    async fn version_http_error() {
        let mut server = Server::new_async().await;
        server
            .mock("GET", "/api/version")
            .with_status(500)
            .with_body("Internal Server Error")
            .create();

        let client = make_client(server.url());
        let result = client.version().await;
        assert!(result.is_err());
    }

    #[tokio::test]
    async fn tags_empty() {
        let mut server = Server::new_async().await;
        server
            .mock("GET", "/api/tags")
            .with_status(200)
            .with_body(r#"{"models":[]}"#)
            .create();

        let client = make_client(server.url());
        let models = client.tags().await.unwrap();
        assert!(models.is_empty());
    }

    #[tokio::test]
    async fn tags_with_models() {
        let mut server = Server::new_async().await;
        server
            .mock("GET", "/api/tags")
            .with_status(200)
            .with_body(r#"{
                "models": [
                    {
                        "name": "qwen3:8b",
                        "size": 4500000000,
                        "modified_at": "2026-12-18T10:00:00Z",
                        "digest": "sha256:abc123"
                    },
                    {
                        "name": "llama3:70b",
                        "size": 12000000000
                    }
                ]
            }"#)
            .create();

        let client = make_client(server.url());
        let models = client.tags().await.unwrap();
        assert_eq!(models.len(), 2);
        assert_eq!(models[0].name, "qwen3:8b");
        assert_eq!(models[0].size, 4500000000);
        assert_eq!(models[0].digest, Some("sha256:abc123".to_string()));
        assert_eq!(models[1].name, "llama3:70b");
        assert_eq!(models[1].size, 12000000000);
    }

    #[tokio::test]
    async fn ps_empty() {
        let mut server = Server::new_async().await;
        server
            .mock("GET", "/api/ps")
            .with_status(200)
            .with_body(r#"{"models":[]}"#)
            .create();

        let client = make_client(server.url());
        let models = client.ps().await.unwrap();
        assert!(models.is_empty());
    }

    #[tokio::test]
    async fn ps_with_models() {
        let mut server = Server::new_async().await;
        server
            .mock("GET", "/api/ps")
            .with_status(200)
            .with_body(r#"{
                "models": [
                    {
                        "name": "qwen3:8b",
                        "size_vram": 8000000000,
                        "expires_at": "2026-12-18T11:00:00Z"
                    }
                ]
            }"#)
            .create();

        let client = make_client(server.url());
        let models = client.ps().await.unwrap();
        assert_eq!(models.len(), 1);
        assert_eq!(models[0].name, "qwen3:8b");
        assert_eq!(models[0].size_vram, 8000000000);
        assert_eq!(models[0].expires_at, Some("2026-12-18T11:00:00Z".to_string()));
    }

    #[tokio::test]
    async fn pull_progress_messages() {
        let mut server = Server::new_async().await;
        server
            .mock("POST", "/api/pull")
            .with_status(200)
            .with_body(r#"{"model":"qwen3:8b","status":"pulling manifest"}
{"model":"qwen3:8b","status":"downloading","digest":"sha256:abc","total":1000,"completed":500}
{"model":"qwen3:8b","status":"downloading","digest":"sha256:abc","total":1000,"completed":1000}
{"model":"qwen3:8b","status":"success"}"#)
            .create();

        let client = make_client(server.url());
        let (tx, mut rx) = mpsc::unbounded_channel();
        client.pull("qwen3:8b", tx).await.unwrap();

        let mut msgs = Vec::new();
        while let Ok(m) = rx.try_recv() {
            msgs.push(m);
        }
        assert_eq!(msgs.len(), 3);
        assert_eq!(msgs[0].status, "pulling manifest");
        assert_eq!(msgs[1].status, "downloading");
        assert_eq!(msgs[1].percent(), 50);
        assert_eq!(msgs[2].percent(), 100);
    }

    #[tokio::test]
    async fn delete_model() {
        let mut server = Server::new_async().await;
        server
            .mock("DELETE", "/api/delete")
            .with_status(200)
            .with_body("{}")
            .create();

        let client = make_client(server.url());
        let result = client.delete("qwen3:8b").await;
        assert!(result.is_ok());
    }
}