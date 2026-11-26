use crate::handlers::event_handler::timestamp_ms;
use crate::models::response::TranscriptData;
use crate::services::ipc_client::IpcClientState;
use serde_json::{json, Value};
use std::sync::Mutex;
use std::time::Duration;
use tauri::State;

// Shares the connection with start_recording (model load can exceed 30s).
const IPC_TIMEOUT: Duration = Duration::from_secs(120);

/// Shared state for transcription data
pub struct TranscriptionState {
    pub transcripts: Mutex<Vec<TranscriptData>>,
}

impl Default for TranscriptionState {
    fn default() -> Self {
        Self {
            transcripts: Mutex::new(Vec::new()),
        }
    }
}

impl TranscriptionState {
    /// Add a new transcript to the state
    pub fn add_transcript(&self, transcript: TranscriptData) -> Result<(), String> {
        let mut transcripts = self.transcripts.lock().map_err(|e| e.to_string())?;
        transcripts.push(transcript);

        // Keep only the last 100 transcripts to prevent memory issues
        if transcripts.len() > 100 {
            let excess = transcripts.len() - 100;
            transcripts.drain(0..excess);
        }

        Ok(())
    }

    /// Clear all transcripts
    pub fn clear_transcripts(&self) -> Result<(), String> {
        let mut transcripts = self.transcripts.lock().map_err(|e| e.to_string())?;
        transcripts.clear();
        Ok(())
    }
}

/// Empty transcript with a unique id (avoids React key conflicts).
fn empty_transcript() -> TranscriptData {
    let timestamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64;

    TranscriptData {
        id: format!("empty-{timestamp}"),
        timestamp,
        source: "microphone".to_string(),
        text: String::new(),
        confidence: 0.0,
    }
}

/// Map one Python transcript entry (`{source, text, timestamp}`) to the
/// frontend shape.
fn transcript_from_entry(entry: &Value) -> TranscriptData {
    let timestamp = timestamp_ms(entry.get("timestamp"));
    let source = entry
        .get("source")
        .and_then(Value::as_str)
        .unwrap_or("microphone")
        .to_string();

    TranscriptData {
        id: format!("transcript-{timestamp}-{source}"),
        timestamp,
        source,
        text: entry
            .get("text")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string(),
        confidence: 1.0,
    }
}

/// Get the latest transcript from the Python backend.
///
/// # Returns
/// * `Result<TranscriptData, String>` - Latest transcript or error
#[tauri::command]
pub async fn get_transcript(
    state: State<'_, TranscriptionState>,
    ipc: State<'_, IpcClientState>,
) -> Result<TranscriptData, String> {
    match ipc
        .0
        .command("get_transcript", json!({}), IPC_TIMEOUT)
        .await
    {
        Ok(response) => {
            let data = response.get("data").unwrap_or(&response);
            let latest = data
                .get("entries")
                .and_then(Value::as_array)
                .and_then(|entries| entries.first())
                .map(transcript_from_entry);
            Ok(latest.unwrap_or_else(empty_transcript))
        }
        Err(error) => {
            // Fall back to transcripts mirrored from pushed events while the
            // backend is unreachable.
            eprintln!("[IPC] get_transcript failed: {error}");
            let transcripts = state.transcripts.lock().map_err(|e| e.to_string())?;
            Ok(transcripts.last().cloned().unwrap_or_else(empty_transcript))
        }
    }
}

/// Add a transcript to the state (internal helper for testing/IPC)
#[allow(dead_code)]
pub fn add_transcript(
    state: &TranscriptionState,
    transcript: TranscriptData,
) -> Result<(), String> {
    let mut transcripts = state.transcripts.lock().map_err(|e| e.to_string())?;
    transcripts.push(transcript);
    Ok(())
}
