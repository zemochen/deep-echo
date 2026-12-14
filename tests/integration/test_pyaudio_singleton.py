"""Regression: PyAudio must be one shared instance and never terminated.

Creating/terminating PyAudio instances from several threads at once segfaults
inside Pa_OpenStream (reproduced 2026-12-14, 2 of 3 runs). All audio code paths
must go through backend.audio_system.pyaudio_singleton.
"""

import threading
from unittest.mock import patch

import pyaudio
import pytest

from backend.audio_system.pyaudio_singleton import get_pyaudio_instance
import backend.custom_speech_recognition as sr


def test_singleton_is_shared_across_threads():
    seen = []

    def grab():
        seen.append(get_pyaudio_instance())

    threads = [threading.Thread(target=grab) for _ in range(8)]
    for t in threads:
        t.start()
    for t in threads:
        t.join()

    assert len({id(instance) for instance in seen}) == 1


def test_audio_paths_never_terminate_the_shared_instance():
    def fail(*args, **kwargs):
        raise AssertionError("PyAudio.terminate() called: use the shared instance")

    with patch.object(pyaudio.PyAudio, "terminate", side_effect=fail):
        try:
            sr.Microphone.list_microphone_names()
            source = sr.Microphone(sample_rate=16000)
        except Exception as exc:  # no audio device in this environment
            pytest.skip(f"audio device unavailable: {exc}")
        with source as opened:
            opened.stream.read(1024)
