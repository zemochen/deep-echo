"""
Managed threading utilities for DeepEcho.

Wraps ``threading.Thread`` with a stop event, lifecycle state and counters so
the transcriber/responder loops can be started and stopped deterministically.
"""

import threading
import time
from enum import Enum
from typing import Callable, Dict, Optional

from .logger import get_logger

logger = get_logger(__name__)


class ThreadState(Enum):
    """Thread lifecycle state."""
    CREATED = "created"
    STARTING = "starting"
    RUNNING = "running"
    STOPPING = "stopping"
    STOPPED = "stopped"
    ERROR = "error"


class ThreadPriority(Enum):
    """Thread priority levels (informational; the OS scheduler decides)."""
    LOW = 1
    NORMAL = 2
    HIGH = 3
    CRITICAL = 4


class ThreadSafeCounter:
    """Integer counter that must be updated from multiple threads."""
    
    def __init__(self, initial_value: int = 0):
        self._value = initial_value
        self._lock = threading.RLock()
    
    def increment(self, amount: int = 1) -> int:
        with self._lock:
            self._value += amount
            return self._value
    
    def get(self) -> int:
        with self._lock:
            return self._value


class ManagedThread:
    """Thread wrapper with a stop event and processed/error counters."""
    
    def __init__(
        self,
        target: Callable,
        name: str,
        args: tuple = (),
        kwargs: Optional[Dict] = None,
        daemon: bool = True,
        priority: ThreadPriority = ThreadPriority.NORMAL
    ):
        self.target = target
        self.name = name
        self.args = args
        self.kwargs = kwargs or {}
        self.daemon = daemon
        self.priority = priority
        
        self._thread: Optional[threading.Thread] = None
        self._state = ThreadState.CREATED
        self._stop_event = threading.Event()
        self._processed_items = ThreadSafeCounter()
        self._error_count = ThreadSafeCounter()
        
        logger.debug(f"Created managed thread: {name}")
    
    def start(self) -> bool:
        """Start the thread and wait until it reaches the RUNNING state."""
        if self._state != ThreadState.CREATED:
            logger.warning(f"Thread {self.name} cannot be started from state {self._state}")
            return False
        
        try:
            self._state = ThreadState.STARTING
            self._thread = threading.Thread(
                target=self._run_wrapper,
                name=self.name,
                daemon=self.daemon
            )
            self._thread.start()
            
            start_timeout = 5.0
            start_time = time.time()
            while self._state == ThreadState.STARTING and (time.time() - start_time) < start_timeout:
                time.sleep(0.1)
            
            if self._state == ThreadState.RUNNING:
                logger.info(f"Thread {self.name} started successfully")
                return True
            logger.error(f"Thread {self.name} failed to start within timeout")
            return False
        
        except Exception as e:
            self._state = ThreadState.ERROR
            logger.error(f"Failed to start thread {self.name}: {e}")
            return False
    
    def stop(self, timeout: float = 5.0) -> bool:
        """Ask the thread to stop and join it for up to ``timeout`` seconds."""
        if self._state not in [ThreadState.RUNNING, ThreadState.STARTING]:
            logger.debug(f"Thread {self.name} already stopped or stopping")
            return True
        
        try:
            self._state = ThreadState.STOPPING
            self._stop_event.set()
            
            if self._thread and self._thread.is_alive():
                self._thread.join(timeout=timeout)
                if self._thread.is_alive():
                    logger.warning(f"Thread {self.name} did not stop within timeout")
                    return False
            
            self._state = ThreadState.STOPPED
            logger.info(f"Thread {self.name} stopped successfully")
            return True
        
        except Exception as e:
            self._state = ThreadState.ERROR
            logger.error(f"Error stopping thread {self.name}: {e}")
            return False
    
    def _run_wrapper(self) -> None:
        try:
            self._state = ThreadState.RUNNING
            logger.debug(f"Thread {self.name} entering run loop")
            self.target(*self.args, **self.kwargs)
        except Exception as e:
            self._error_count.increment()
            self._state = ThreadState.ERROR
            logger.error(f"Thread {self.name} encountered error: {e}")
        finally:
            if self._state != ThreadState.STOPPING:
                self._state = ThreadState.STOPPED
            logger.debug(f"Thread {self.name} exiting")
    
    def is_alive(self) -> bool:
        return self._thread is not None and self._thread.is_alive()
    
    def should_stop(self) -> bool:
        return self._stop_event.is_set()
    
    def increment_processed_items(self, count: int = 1) -> None:
        self._processed_items.increment(count)
    
    def increment_error_count(self, count: int = 1) -> None:
        self._error_count.increment(count)


class ThreadManager:
    """Registry that creates, tracks and removes managed threads by name."""
    
    def __init__(self, max_threads: int = 20):
        self.max_threads = max_threads
        self._threads: Dict[str, ManagedThread] = {}
        self._lock = threading.RLock()
        logger.info(f"Thread manager initialized with max_threads={max_threads}")
    
    def create_thread(
        self,
        name: str,
        target: Callable,
        args: tuple = (),
        kwargs: Optional[Dict] = None,
        daemon: bool = True,
        priority: ThreadPriority = ThreadPriority.NORMAL,
        auto_start: bool = True
    ) -> Optional[ManagedThread]:
        """Create (and optionally start) a thread, or return None on failure."""
        with self._lock:
            if name in self._threads:
                logger.error(f"Thread with name '{name}' already exists")
                return None
            
            if len(self._threads) >= self.max_threads:
                logger.error(f"Maximum thread limit ({self.max_threads}) reached")
                return None
            
            try:
                thread = ManagedThread(
                    target=target,
                    name=name,
                    args=args,
                    kwargs=kwargs,
                    daemon=daemon,
                    priority=priority
                )
                self._threads[name] = thread
                
                if auto_start and not thread.start():
                    del self._threads[name]
                    return None
                
                logger.info(f"Created thread: {name}")
                return thread
            
            except Exception as e:
                logger.error(f"Failed to create thread {name}: {e}")
                return None
    
    def remove_thread(self, name: str) -> bool:
        """Stop (if running) and forget a thread by name."""
        with self._lock:
            thread = self._threads.get(name)
            if not thread:
                logger.error(f"Thread '{name}' not found")
                return False
            
            if thread.is_alive():
                thread.stop()
            
            del self._threads[name]
            logger.info(f"Removed thread: {name}")
            return True


# Global thread manager instance
thread_manager = ThreadManager()


def get_thread_manager() -> ThreadManager:
    return thread_manager
