"""
Error tracking for backend components.

Records recent failures so they can be inspected while debugging. The device
recovery, cleanup and health-monitoring managers that used to live here were
never started by the running service and have been removed.
"""

import threading
from dataclasses import dataclass
from datetime import datetime
from typing import Dict, List

from .logger import get_logger

logger = get_logger(__name__)


@dataclass
class ErrorEvent:
    """One recorded failure."""
    timestamp: datetime
    error_type: str
    error_message: str
    component: str
    severity: str


class ErrorTracker:
    """Bounded in-memory log of recent errors."""
    
    def __init__(self, max_events: int = 1000):
        self.max_events = max_events
        self.error_events: List[ErrorEvent] = []
        self.error_counts: Dict[str, int] = {}
        self._lock = threading.RLock()
        
        logger.info("Error tracker initialized")
    
    def record_error(
        self,
        error: Exception,
        component: str,
        severity: str = "error"
    ) -> ErrorEvent:
        """Record one error event."""
        with self._lock:
            event = ErrorEvent(
                timestamp=datetime.now(),
                error_type=type(error).__name__,
                error_message=str(error),
                component=component,
                severity=severity
            )
            
            self.error_events.append(event)
            if len(self.error_events) > self.max_events:
                self.error_events.pop(0)
            self.error_counts[event.error_type] = self.error_counts.get(event.error_type, 0) + 1
            
            logger.debug(f"Recorded error: {event.error_type} in {component}")
            return event


error_tracker = ErrorTracker()
