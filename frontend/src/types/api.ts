/**
 * API type definitions for Tauri commands and responses
 * These types must match the Rust models in src-tauri/src/models/
 */

// ============================================================================
// Data Models
// ============================================================================

/**
 * Transcript data from audio transcription
 */
export interface TranscriptData {
  id: string;
  timestamp: number;
  source: 'microphone' | 'speaker';
  text: string;
  confidence: number;
}

/**
 * AI-generated response data
 */
export interface ResponseData {
  id: string;
  timestamp: number;
  provider: string;
  text: string;
  context: string;
}

/**
 * System status information
 */
export interface SystemStatus {
  state: 'idle' | 'recording' | 'processing' | 'error';
  message: string;
  details?: Record<string, any>;
}

/**
 * Application configuration
 */
export interface ConfigData {
  audio: AudioConfig;
  ai: AIConfig;
  ui: UIConfig;
}

export interface AudioConfig {
  recordTimeout: number;
  energyThreshold: number;
  device?: string;
}

export interface AIConfig {
  provider: string;
  model: string;
  apiKey: string;
}

export interface UIConfig {
  updateInterval: number;
  theme: 'light' | 'dark';
}

/**
 * Audio device information
 */
export interface AudioDevice {
  id: string;
  name: string;
  deviceType: string; // "microphone" or "speaker"
}

/**
 * Error information
 */
export interface ErrorInfo {
  code: string;
  message: string;
  details?: any;
}
