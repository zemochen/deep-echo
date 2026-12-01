"""
Audio device factory

Returns the platform-specific audio interface used by the recorder.
"""

import platform


def get_audio_device():
    """
    Get the appropriate audio interface for the current platform.
    
    Raises:
        NotImplementedError: If the current platform is not supported
    """
    system = platform.system()
    if system == "Windows":
        from backend.audio_system.windows_audio import WindowsAudio
        return WindowsAudio()
    elif system == "Darwin":  # macOS
        from backend.audio_system.macos_audio import MacOSAudio
        return MacOSAudio()
    else:
        raise NotImplementedError(f"Unsupported system: {system}")
