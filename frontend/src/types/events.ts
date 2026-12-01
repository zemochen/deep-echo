/**
 * Tauri event type definitions
 * These types define all events that can be emitted from backend to frontend
 */

import type {
  TranscriptData,
  ResponseData,
  SystemStatus,
  ConfigData,
  ErrorInfo,
} from './api';

// ============================================================================
// Event Names
// ============================================================================

/**
 * All available Tauri event names
 */
export const TAURI_EVENTS = {
  TRANSCRIPT_UPDATED: 'transcript-updated',
  RESPONSE_GENERATED: 'response-generated',
  STATUS_CHANGED: 'status-changed',
  ERROR_OCCURRED: 'error-occurred',
  CONFIG_UPDATED: 'config-updated',
} as const;

/**
 * Type for event names
 */
export type TauriEventName = (typeof TAURI_EVENTS)[keyof typeof TAURI_EVENTS];

// ============================================================================
// Event Payload Types
// ============================================================================

/**
 * Map of event names to their payload types
 */
export interface TauriEventPayloads {
  [TAURI_EVENTS.TRANSCRIPT_UPDATED]: TranscriptData;
  [TAURI_EVENTS.RESPONSE_GENERATED]: ResponseData;
  [TAURI_EVENTS.STATUS_CHANGED]: SystemStatus;
  [TAURI_EVENTS.ERROR_OCCURRED]: ErrorInfo;
  [TAURI_EVENTS.CONFIG_UPDATED]: ConfigData;
}

// ============================================================================
// Event Handler Types
// ============================================================================

/**
 * Generic event handler type
 */
export type EventHandler<T> = (payload: T) => void | Promise<void>;

// ============================================================================
// Event Listener Types
// ============================================================================

/**
 * Unlisten function returned by event listeners
 */
export type UnlistenFn = () => void;

/**
 * Event listener options
 */
export interface EventListenerOptions {
  /**
   * Whether to log events to console (for debugging)
   * @default false
   */
  debug?: boolean;
}
