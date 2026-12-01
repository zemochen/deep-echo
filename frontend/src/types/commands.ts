/**
 * Tauri command name constants
 * These names define the contract between frontend and Tauri middleware
 */

/**
 * All available Tauri command names
 */
export const TAURI_COMMANDS = {
  // Audio
  START_RECORDING: 'start_recording',
  STOP_RECORDING: 'stop_recording',
  GET_AUDIO_DEVICES: 'get_audio_devices',
  SET_AUDIO_DEVICE: 'set_audio_device',

  // Transcription
  GET_TRANSCRIPT: 'get_transcript',

  // AI
  GENERATE_RESPONSE: 'generate_response',
  SWITCH_PROVIDER: 'switch_provider',

  // Configuration
  GET_CONFIG: 'get_config',
  UPDATE_CONFIG: 'update_config',

  // System
  GET_SYSTEM_INFO: 'get_system_info',
} as const;
