use crate::services::ipc_client::IpcClientState;
use serde_json::json;
use std::sync::Mutex;
use std::time::Duration;
use tauri::State;

/// Shared state for audio recording
pub struct AudioState {
    pub is_recording: Mutex<bool>,
    pub current_device: Mutex<Option<String>>,
}

impl Default for AudioState {
    fn default() -> Self {
        Self {
            is_recording: Mutex::new(false),
            current_device: Mutex::new(None),
        }
    }
}

/// Loading the Whisper model on the Python side can take tens of seconds.
const START_TIMEOUT: Duration = Duration::from_secs(120);
const STOP_TIMEOUT: Duration = Duration::from_secs(30);

/// Start audio recording
///
/// # Arguments
/// * `device_type` - Type of device to record from ("microphone" or "speaker")
///
/// # Returns
/// * `Result<String, String>` - Success message or error
#[tauri::command]
pub async fn start_recording(
    device_type: String,
    state: State<'_, AudioState>,
    ipc: State<'_, IpcClientState>,
) -> Result<String, String> {
    // Validate device type
    if device_type != "microphone" && device_type != "speaker" {
        return Err(format!(
            "Invalid device type: {}. Must be 'microphone' or 'speaker'",
            device_type
        ));
    }

    // Check if already recording (release lock before await)
    {
        let is_recording = state.is_recording.lock().map_err(|e| e.to_string())?;
        if *is_recording {
            return Err("Recording is already in progress".to_string());
        }
    }

    let response = ipc
        .0
        .command(
            "start_recording",
            json!({ "device_type": device_type }),
            START_TIMEOUT,
        )
        .await
        .map_err(|e| format!("Failed to start recording: {e}"))?;
    println!("Python backend response: {response}");

    // Update state after successful backend call
    {
        let mut is_recording = state.is_recording.lock().map_err(|e| e.to_string())?;
        *is_recording = true;
        let mut current_device = state.current_device.lock().map_err(|e| e.to_string())?;
        *current_device = Some(device_type.clone());
    }

    Ok(format!("Recording started from {}", device_type))
}

/// Stop audio recording
///
/// # Returns
/// * `Result<String, String>` - Success message or error
#[tauri::command]
pub async fn stop_recording(
    state: State<'_, AudioState>,
    ipc: State<'_, IpcClientState>,
) -> Result<String, String> {
    // Check if recording is active (release lock before await)
    {
        let is_recording = state.is_recording.lock().map_err(|e| e.to_string())?;
        if !*is_recording {
            return Err("No recording in progress".to_string());
        }
    }

    let result = ipc.0.command("stop_recording", json!({}), STOP_TIMEOUT).await;

    // Clear local state even if the backend call failed.
    {
        let mut is_recording = state.is_recording.lock().map_err(|e| e.to_string())?;
        *is_recording = false;
        let mut current_device = state.current_device.lock().map_err(|e| e.to_string())?;
        *current_device = None;
    }

    let response = result.map_err(|e| format!("Failed to stop recording: {e}"))?;
    println!("Python backend response: {response}");
    Ok("Recording stopped".to_string())
}
