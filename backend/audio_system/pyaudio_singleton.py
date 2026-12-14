"""
Process-wide PyAudio instance.

Each ``PyAudio()`` / ``terminate()`` pair calls ``Pa_Initialize`` / ``Pa_Terminate``,
and PortAudio's init/terminate is not thread-safe. With several threads creating
instances at the same time (recording threads, device polling) the process
segfaults inside ``Pa_OpenStream`` — reproduced 2026-12-14 with two threads doing
``PyAudio()`` + ``get_device_count()``.

So: one instance for the whole process, and it is never terminated (process exit
cleans it up).
"""

import threading

import pyaudio

_lock = threading.Lock()
_instance = None


def get_pyaudio_instance():
    """Return the shared PyAudio instance, creating it on first use."""
    global _instance
    with _lock:
        if _instance is None:
            _instance = pyaudio.PyAudio()
        return _instance
