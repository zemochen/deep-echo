/**
 * Event Service
 * Provides event listening and subscription mechanism for Tauri events
 * Requirements: 7.1-7.6
 */

import { listen, type UnlistenFn as TauriUnlistenFn } from '@tauri-apps/api/event';
import {
  TAURI_EVENTS,
  type TauriEventName,
  type TauriEventPayloads,
  type EventHandler,
  type UnlistenFn,
  type EventListenerOptions,
} from '../types/events';
import type { TranscriptData, ResponseData } from '../types/api';

// ============================================================================
// Error Handling
// ============================================================================

/**
 * Custom error class for event service errors
 */
export class EventServiceError extends Error {
  public code: string;
  public originalError?: unknown;

  constructor(
    code: string,
    message: string,
    originalError?: unknown
  ) {
    super(message);
    this.name = 'EventServiceError';
    this.code = code;
    this.originalError = originalError;
  }
}

// ============================================================================
// Event Service Class
// ============================================================================

/**
 * Event service for managing Tauri event subscriptions
 */
export class EventService {
  private listeners: Map<string, TauriUnlistenFn[]> = new Map();

  /**
   * Listen to a Tauri event
   * @param eventName - Name of the event to listen to
   * @param handler - Handler function to call when event is received
   * @param options - Optional listener options
   * @returns Function to unlisten from the event
   */
  public async listen<K extends TauriEventName>(
    eventName: K,
    handler: EventHandler<TauriEventPayloads[K]>,
    options: EventListenerOptions = {}
  ): Promise<UnlistenFn> {
    const { debug = false } = options;

    try {
      const unlisten = await listen<TauriEventPayloads[K]>(
        eventName,
        (event) => {
          if (debug) {
            console.log(`[EventService] Event received: ${eventName}`, event.payload);
          }

          try {
            handler(event.payload);
          } catch (error) {
            console.error(
              `[EventService] Error in handler for event '${eventName}':`,
              error
            );
          }
        }
      );

      // Store the unlisten function
      if (!this.listeners.has(eventName)) {
        this.listeners.set(eventName, []);
      }
      this.listeners.get(eventName)!.push(unlisten);

      // Return wrapped unlisten function
      return () => {
        unlisten();
        this.removeListener(eventName, unlisten);
      };
    } catch (error) {
      console.error(`[EventService] Failed to listen to event '${eventName}':`, error);
      throw new EventServiceError(
        'LISTEN_FAILED',
        `Failed to listen to event '${eventName}'`,
        error
      );
    }
  }

  /**
   * Remove a listener from the internal tracking
   */
  private removeListener(eventName: string, unlisten: TauriUnlistenFn): void {
    const listeners = this.listeners.get(eventName);
    if (listeners) {
      const index = listeners.indexOf(unlisten);
      if (index !== -1) {
        listeners.splice(index, 1);
      }
      if (listeners.length === 0) {
        this.listeners.delete(eventName);
      }
    }
  }

  /**
   * Listen to transcript-updated event
   */
  public async onTranscriptUpdated(
    handler: EventHandler<TranscriptData>,
    options?: EventListenerOptions
  ): Promise<UnlistenFn> {
    return this.listen(TAURI_EVENTS.TRANSCRIPT_UPDATED, handler, options);
  }

  /**
   * Listen to response-generated event
   */
  public async onResponseGenerated(
    handler: EventHandler<ResponseData>,
    options?: EventListenerOptions
  ): Promise<UnlistenFn> {
    return this.listen(TAURI_EVENTS.RESPONSE_GENERATED, handler, options);
  }
}

// ============================================================================
// Singleton Instance
// ============================================================================

/**
 * Singleton instance of EventService
 */
let eventServiceInstance: EventService | null = null;

/**
 * Get the singleton EventService instance
 */
export function getEventService(): EventService {
  if (!eventServiceInstance) {
    eventServiceInstance = new EventService();
  }
  return eventServiceInstance;
}
