"""Restarting the background listener must not re-enter the same audio source.

stop_recording() is non-blocking, so the listener thread can still be inside
``with source`` for up to RECORD_TIMEOUT seconds afterwards. Starting again in
that window used to trip ``AssertionError: This audio source is already inside
a context manager`` and the whole session silently recorded nothing.
"""

import queue

from backend.audio.recorder import BaseRecorder


class FakeStopper:
    def __init__(self):
        self.calls = []

    def __call__(self, wait_for_stop=False):
        self.calls.append(wait_for_stop)


class FakeRecognizer:
    def __init__(self):
        self.stoppers = []

    def listen_in_background(self, source, callback, phrase_time_limit=None):
        stopper = FakeStopper()
        self.stoppers.append(stopper)
        return stopper


def test_restart_waits_for_previous_listener_to_exit_source():
    recorder = BaseRecorder(source=object())
    fake = FakeRecognizer()
    recorder.recorder = fake
    audio_queue = queue.Queue()

    recorder.record_into_queue(audio_queue)
    recorder.stop_recording()
    assert fake.stoppers[0].calls == [False], "stop must stay non-blocking"

    recorder.record_into_queue(audio_queue)
    assert fake.stoppers[0].calls == [False, True], (
        "restart must join the previous listener before re-opening the source"
    )
    assert recorder._stop_listening is fake.stoppers[1]
