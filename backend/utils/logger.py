"""
Logging utility module

Provides centralized logging configuration for the application.
Uses the enhanced loguru-based logging system via LoggerFactory.
"""

from backend.utils.logger_factory import LoggerFactory


def get_logger(name: str) -> 'LoggerAdapter':
    """
    Get a logger instance.
    
    Args:
        name: Logger name (typically __name__ of the module)
        
    Returns:
        LoggerAdapter instance
        
    Example:
        >>> logger = get_logger(__name__)
        >>> logger.debug("Debug message")
        >>> logger.error("Error message")
    """
    # Initialize factory with default config if needed
    if not LoggerFactory.get_instance()._initialized:
        LoggerFactory.initialize()
    
    return LoggerFactory.get_logger(name)


def set_log_level(level: str) -> None:
    """
    Set global log level.
    
    Args:
        level: Log level (DEBUG, INFO, SUCCESS, WARNING, ERROR, CRITICAL)
        
    Example:
        >>> set_log_level("DEBUG")
    """
    LoggerFactory.set_level(level)


