use crate::models::response::{AudioDevice, SystemInfo};
use crate::services::ipc_client::IpcClientState;
use serde_json::json;
use std::env;
use std::time::Duration;
use tauri::State;

// Commands share one connection, so a small command can queue behind
// start_recording's model load; use the same generous ceiling.
const IPC_TIMEOUT: Duration = Duration::from_secs(120);

/// Get system information
///
/// # Returns
/// * `Result<SystemInfo, String>` - System information or error
#[tauri::command]
pub async fn get_system_info() -> Result<SystemInfo, String> {
    // Get system information
    let platform = env::consts::OS.to_string();
    let arch = env::consts::ARCH.to_string();

    // Get version from Cargo.toml or environment
    let version = env!("CARGO_PKG_VERSION").to_string();

    Ok(SystemInfo {
        platform,
        version,
        arch,
    })
}

/// Get available audio devices from Python backend
///
/// # Returns
/// * `Result<Vec<AudioDevice>, String>` - List of audio devices or error
#[tauri::command]
pub async fn get_audio_devices(ipc: State<'_, IpcClientState>) -> Result<Vec<AudioDevice>, String> {
    let response = ipc
        .0
        .command("get_audio_devices", json!({}), IPC_TIMEOUT)
        .await
        .map_err(|e| e.to_string())?;

    // Python backend returns { microphones: [...], speakers: [...] }
    // or wrapped in { data: { microphones: [...], speakers: [...] } }
    let payload = if response.get("data").is_some() {
        &response["data"]
    } else {
        &response
    };

    let mut devices = Vec::new();

    if let Some(mics) = payload["microphones"].as_array() {
        for mic in mics {
            devices.push(AudioDevice {
                id: mic["id"].as_str().unwrap_or("").to_string(),
                name: mic["name"].as_str().unwrap_or("Unknown Microphone").to_string(),
                device_type: "microphone".to_string(),
            });
        }
    }

    if let Some(speakers) = payload["speakers"].as_array() {
        for speaker in speakers {
            devices.push(AudioDevice {
                id: speaker["id"].as_str().unwrap_or("").to_string(),
                name: speaker["name"].as_str().unwrap_or("Unknown Speaker").to_string(),
                device_type: "speaker".to_string(),
            });
        }
    }

    Ok(devices)
}

/// Set audio device
///
/// # Arguments
/// * `device_type` - Type of device ("microphone" or "speaker")
/// * `device_id` - ID of the device to set
///
/// # Returns
/// * `Result<String, String>` - Success message or error
#[tauri::command]
pub async fn set_audio_device(
    device_type: String,
    device_id: String,
    ipc: State<'_, IpcClientState>,
) -> Result<String, String> {
    // Validate device type
    if device_type != "microphone" && device_type != "speaker" {
        return Err(format!(
            "Invalid device type: {}. Must be 'microphone' or 'speaker'",
            device_type
        ));
    }

    // Validate device ID
    if device_id.trim().is_empty() {
        return Err("Device ID cannot be empty".to_string());
    }

    let params = json!({
        "device_type": device_type,
        "device_id": device_id
    });

    ipc.0
        .command("set_audio_device", params, IPC_TIMEOUT)
        .await
        .map_err(|e| format!("Failed to set audio device: {e}"))?;

    Ok(format!("Set {} device to: {}", device_type, device_id))
}
