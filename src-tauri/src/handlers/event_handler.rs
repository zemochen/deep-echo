/// Event Handler for Backend Event Processing
/// 
/// This module provides the event handler that manages events from the Python backend
/// and forwards them to the frontend. It implements event listening, processing,
/// and forwarding mechanisms.

use crate::models::event::{ErrorInfo, event_names};
use crate::models::response::{TranscriptData, ResponseData, SystemStatus};
use crate::models::request::ConfigData;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::sync::Arc;
use tokio::sync::Mutex;
use tauri::Window;
use anyhow::Result;

/// Backend event structure received from Python
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", content = "data")]
pub enum BackendEvent {
    AudioStarted,
    AudioStopped,
    TranscriptionComplete(TranscriptData),
    ResponseReady(ResponseData),
    StatusChanged(SystemStatus),
    ConfigUpdated(ConfigData),
    Error(ErrorInfo),
}

/// Map a pushed backend event (`{"type": ..., "data": ...}`) onto the typed
/// event that [`EventHandler`] forwards to the window. Unknown kinds are dropped.
pub fn backend_event_from(kind: &str, data: &Value) -> Option<BackendEvent> {
    Some(match kind {
        "transcript-updated" => BackendEvent::TranscriptionComplete(transcript_from(data)),
        "response-generated" => BackendEvent::ResponseReady(response_from(data)),
        "audio-started" => BackendEvent::AudioStarted,
        "audio-stopped" => BackendEvent::AudioStopped,
        "error-occurred" => BackendEvent::Error(ErrorInfo {
            code: data
                .get("component")
                .and_then(Value::as_str)
                .unwrap_or("backend")
                .to_string(),
            message: data
                .get("error")
                .and_then(Value::as_str)
                .unwrap_or("unknown backend error")
                .to_string(),
            details: Some(data.clone()),
        }),
        _ => return None,
    })
}

fn transcript_from(data: &Value) -> TranscriptData {
    let timestamp = timestamp_ms(data.get("timestamp"));
    let source = data
        .get("source")
        .and_then(Value::as_str)
        .unwrap_or("microphone");
    TranscriptData {
        id: data
            .get("id")
            .and_then(Value::as_str)
            .map(str::to_string)
            .unwrap_or_else(|| format!("transcript-{timestamp}-{source}")),
        timestamp,
        source: source.to_string(),
        text: data
            .get("text")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string(),
        confidence: data.get("confidence").and_then(Value::as_f64).unwrap_or(1.0) as f32,
    }
}

fn response_from(data: &Value) -> ResponseData {
    ResponseData {
        id: data
            .get("id")
            .and_then(Value::as_str)
            .unwrap_or("response")
            .to_string(),
        timestamp: timestamp_ms(data.get("timestamp")),
        provider: data
            .get("provider")
            .and_then(Value::as_str)
            .unwrap_or("unknown")
            .to_string(),
        text: data
            .get("text")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string(),
        context: data
            .get("context")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string(),
    }
}

/// Python sends naive UTC ISO strings (e.g. `2026-11-17T20:30:00.123456`).
/// The frontend feeds the value to `new Date()`, so convert to epoch millis.
pub fn timestamp_ms(value: Option<&Value>) -> u64 {
    let parsed = match value {
        Some(Value::Number(number)) => number.as_u64(),
        Some(Value::String(text)) => parse_iso_ms(text),
        _ => None,
    };
    parsed.unwrap_or_else(|| chrono::Utc::now().timestamp_millis().max(0) as u64)
}

fn parse_iso_ms(text: &str) -> Option<u64> {
    if let Ok(datetime) = chrono::DateTime::parse_from_rfc3339(text) {
        return Some(datetime.timestamp_millis().max(0) as u64);
    }
    const FORMATS: [&str; 4] = [
        "%Y-%m-%dT%H:%M:%S%.f",
        "%Y-%m-%d %H:%M:%S%.f",
        "%Y-%m-%dT%H:%M:%S",
        "%Y-%m-%d %H:%M:%S",
    ];
    FORMATS.iter().find_map(|format| {
        chrono::NaiveDateTime::parse_from_str(text, format)
            .ok()
            .map(|naive| naive.and_utc().timestamp_millis().max(0) as u64)
    })
}

/// Event handler manages backend events and forwards them to frontend
pub struct EventHandler {
    window: Arc<Mutex<Option<Window>>>,
    event_queue: Arc<Mutex<Vec<BackendEvent>>>,
}

impl EventHandler {
    /// Create a new event handler
    pub fn new() -> Self {
        Self {
            window: Arc::new(Mutex::new(None)),
            event_queue: Arc::new(Mutex::new(Vec::new())),
        }
    }

    /// Set the Tauri window for event emission
    pub async fn set_window(&self, window: Window) {
        let mut w = self.window.lock().await;
        *w = Some(window);
    }

    /// Process a backend event and forward to frontend
    pub async fn handle_event(&self, event: BackendEvent) -> Result<()> {
        // Add to queue (bounded: the queue is now fed by the live push bridge)
        {
            let mut queue = self.event_queue.lock().await;
            queue.push(event.clone());
            if queue.len() > 100 {
                let excess = queue.len() - 100;
                queue.drain(0..excess);
            }
        }

        // Forward to frontend
        self.forward_to_frontend(event).await
    }

    /// Forward event to frontend via Tauri event system
    async fn forward_to_frontend(&self, event: BackendEvent) -> Result<()> {
        let window = self.window.lock().await;
        
        if let Some(win) = window.as_ref() {
            match event {
                BackendEvent::AudioStarted => {
                    win.emit("audio-started", ())
                        .map_err(|e| anyhow::anyhow!("Failed to emit audio-started event: {}", e))?;
                }
                BackendEvent::AudioStopped => {
                    win.emit("audio-stopped", ())
                        .map_err(|e| anyhow::anyhow!("Failed to emit audio-stopped event: {}", e))?;
                }
                BackendEvent::TranscriptionComplete(data) => {
                    win.emit(event_names::TRANSCRIPT_UPDATED, data)
                        .map_err(|e| anyhow::anyhow!("Failed to emit transcript-updated event: {}", e))?;
                }
                BackendEvent::ResponseReady(data) => {
                    win.emit(event_names::RESPONSE_GENERATED, data)
                        .map_err(|e| anyhow::anyhow!("Failed to emit response-generated event: {}", e))?;
                }
                BackendEvent::StatusChanged(status) => {
                    win.emit(event_names::STATUS_CHANGED, status)
                        .map_err(|e| anyhow::anyhow!("Failed to emit status-changed event: {}", e))?;
                }
                BackendEvent::ConfigUpdated(config) => {
                    win.emit(event_names::CONFIG_UPDATED, config)
                        .map_err(|e| anyhow::anyhow!("Failed to emit config-updated event: {}", e))?;
                }
                BackendEvent::Error(error) => {
                    win.emit(event_names::ERROR_OCCURRED, error)
                        .map_err(|e| anyhow::anyhow!("Failed to emit error-occurred event: {}", e))?;
                }
            }
        }

        Ok(())
    }

    /// Emit a transcript updated event
    pub async fn emit_transcript_updated(&self, data: TranscriptData) -> Result<()> {
        self.handle_event(BackendEvent::TranscriptionComplete(data)).await
    }

    /// Emit a response generated event
    pub async fn emit_response_generated(&self, data: ResponseData) -> Result<()> {
        self.handle_event(BackendEvent::ResponseReady(data)).await
    }

    /// Emit a status changed event
    pub async fn emit_status_changed(&self, status: SystemStatus) -> Result<()> {
        self.handle_event(BackendEvent::StatusChanged(status)).await
    }

    /// Emit an error occurred event
    pub async fn emit_error(&self, error: ErrorInfo) -> Result<()> {
        self.handle_event(BackendEvent::Error(error)).await
    }

    /// Emit a config updated event
    pub async fn emit_config_updated(&self, config: ConfigData) -> Result<()> {
        self.handle_event(BackendEvent::ConfigUpdated(config)).await
    }

    /// Get the event queue size
    pub async fn queue_size(&self) -> usize {
        let queue = self.event_queue.lock().await;
        queue.len()
    }

    /// Clear the event queue
    pub async fn clear_queue(&self) {
        let mut queue = self.event_queue.lock().await;
        queue.clear();
    }

    /// Get all events from the queue
    pub async fn get_events(&self) -> Vec<BackendEvent> {
        let queue = self.event_queue.lock().await;
        queue.clone()
    }
}

impl Default for EventHandler {
    fn default() -> Self {
        Self::new()
    }
}

/// Global event handler state
pub struct EventHandlerState {
    handler: Arc<Mutex<EventHandler>>,
}

impl EventHandlerState {
    pub fn new() -> Self {
        Self {
            handler: Arc::new(Mutex::new(EventHandler::new())),
        }
    }

    pub async fn get_handler(&self) -> Arc<Mutex<EventHandler>> {
        self.handler.clone()
    }
}

impl Default for EventHandlerState {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn test_event_handler_creation() {
        let handler = EventHandler::new();
        assert_eq!(handler.queue_size().await, 0);
    }

    #[tokio::test]
    async fn test_event_queue() {
        let handler = EventHandler::new();
        
        let event = BackendEvent::AudioStarted;
        // Note: This will fail to forward without a window, but should still queue
        let _ = handler.handle_event(event).await;
        
        assert_eq!(handler.queue_size().await, 1);
    }

    #[tokio::test]
    async fn test_clear_queue() {
        let handler = EventHandler::new();
        
        let event = BackendEvent::AudioStarted;
        let _ = handler.handle_event(event).await;
        
        assert_eq!(handler.queue_size().await, 1);
        
        handler.clear_queue().await;
        assert_eq!(handler.queue_size().await, 0);
    }

    #[tokio::test]
    async fn test_get_events() {
        let handler = EventHandler::new();
        
        let event1 = BackendEvent::AudioStarted;
        let event2 = BackendEvent::AudioStopped;
        
        let _ = handler.handle_event(event1).await;
        let _ = handler.handle_event(event2).await;
        
        let events = handler.get_events().await;
        assert_eq!(events.len(), 2);
    }

    #[test]
    fn test_backend_event_mapping() {
        let event = backend_event_from(
            "transcript-updated",
            &serde_json::json!({
                "id": "You_1",
                "timestamp": "2026-11-17T20:30:00.5",
                "source": "microphone",
                "text": "你好",
                "confidence": 1.0
            }),
        )
        .expect("transcript event should map");
        match event {
            BackendEvent::TranscriptionComplete(transcript) => {
                assert_eq!(transcript.text, "你好");
                assert_eq!(transcript.source, "microphone");
                assert!(transcript.timestamp > 1_700_000_000_000);
            }
            other => panic!("unexpected event: {other:?}"),
        }

        assert!(matches!(
            backend_event_from("audio-started", &serde_json::json!({})),
            Some(BackendEvent::AudioStarted)
        ));

        match backend_event_from(
            "response-generated",
            &serde_json::json!({
                "id": "response_1",
                "timestamp": "2026-11-17T20:30:00",
                "provider": "openai",
                "text": "hi",
                "context": "ctx"
            }),
        ) {
            Some(BackendEvent::ResponseReady(response)) => {
                assert_eq!(response.provider, "openai");
                assert_eq!(response.text, "hi");
                assert_eq!(response.context, "ctx");
            }
            other => panic!("unexpected event: {other:?}"),
        }

        match backend_event_from(
            "error-occurred",
            &serde_json::json!({ "error": "boom", "component": "ai_adapter" }),
        ) {
            Some(BackendEvent::Error(error)) => {
                assert_eq!(error.code, "ai_adapter");
                assert_eq!(error.message, "boom");
            }
            other => panic!("unexpected event: {other:?}"),
        }

        assert!(backend_event_from("unknown-event", &serde_json::json!({})).is_none());
    }

    #[test]
    fn test_timestamp_ms_parsing() {
        let iso = serde_json::json!("2026-11-17T12:00:00.000000");
        let expected = chrono::NaiveDate::from_ymd_opt(2026, 11, 17)
            .unwrap()
            .and_hms_opt(12, 0, 0)
            .unwrap()
            .and_utc()
            .timestamp_millis() as u64;
        assert_eq!(timestamp_ms(Some(&iso)), expected);
        assert_eq!(
            timestamp_ms(Some(&serde_json::json!(1_700_000_000_000u64))),
            1_700_000_000_000
        );
    }
}
