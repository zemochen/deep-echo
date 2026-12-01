"""
Configuration Validator for DeepEcho Real-time Voice AI Assistant.

This module provides validation functionality for AI provider configurations,
API keys, and system settings.
"""

import re
from typing import List, Tuple
from backend.utils.logger import get_logger

logger = get_logger(__name__)


class ConfigValidator:
    """
    Configuration validator for AI providers and system settings.
    
    This class provides validation methods for API keys, provider configurations,
    and system settings with detailed feedback messages.
    """
    
    def __init__(self):
        """Initialize the configuration validator."""
        self.provider_patterns = {
            "openai": r"^sk-[a-zA-Z0-9]{48}$",
            "deepseek": r"^sk-[a-zA-Z0-9]{48}$",
            "grok": r"^xai-[a-zA-Z0-9]{48}$",
            "claude": r"^sk-ant-[a-zA-Z0-9]{48}$",
            "volcano": r"^[a-zA-Z0-9]{32}$",
            "glm": r"^[a-zA-Z0-9]{32}\.[a-zA-Z0-9]{32}$"
        }
        
        self.provider_models = {
            "deepseek": ["deepseek-chat", "deepseek-coder"],
            "openai": ["gpt-3.5-turbo", "gpt-4", "gpt-4-turbo", "gpt-4o"],
            "grok": ["grok-beta", "grok-2"],
            "claude": ["claude-3-haiku", "claude-3-sonnet", "claude-3-opus"],
            "volcano": ["doubao-pro", "doubao-lite"],
            "glm": ["glm-4", "glm-3-turbo"]
        }
    
    def validate_api_key(self, provider: str, api_key: str) -> Tuple[bool, str]:
        """
        Validate an API key for a specific provider.
        
        Args:
            provider: AI provider name
            api_key: API key to validate
            
        Returns:
            Tuple of (is_valid, message)
        """
        if not provider or not api_key:
            return False, "Provider and API key are required"
        
        provider = provider.lower()
        
        if provider not in self.provider_patterns:
            return False, f"Unknown provider: {provider}"
        
        pattern = self.provider_patterns[provider]
        
        if not re.match(pattern, api_key):
            return False, f"Invalid API key format for {provider}"
        
        return True, f"API key format is valid for {provider}"
    
    def validate_model(self, provider: str, model: str) -> Tuple[bool, str]:
        """
        Validate a model for a specific provider.
        
        Args:
            provider: AI provider name
            model: Model name to validate
            
        Returns:
            Tuple of (is_valid, message)
        """
        if not provider or not model:
            return False, "Provider and model are required"
        
        provider = provider.lower()
        
        if provider not in self.provider_models:
            return False, f"Unknown provider: {provider}"
        
        available_models = self.provider_models[provider]
        
        if model not in available_models:
            return False, f"Model '{model}' not available for {provider}. Available: {', '.join(available_models)}"
        
        return True, f"Model '{model}' is valid for {provider}"
    
    def validate_provider_config(self, provider: str, api_key: str, model: str) -> Tuple[bool, List[str]]:
        """
        Validate a complete provider configuration.
        
        Args:
            provider: AI provider name
            api_key: API key
            model: Model name
            
        Returns:
            Tuple of (is_valid, list_of_messages)
        """
        messages = []
        is_valid = True
        
        # Validate API key
        key_valid, key_msg = self.validate_api_key(provider, api_key)
        messages.append(key_msg)
        if not key_valid:
            is_valid = False
        
        # Validate model
        model_valid, model_msg = self.validate_model(provider, model)
        messages.append(model_msg)
        if not model_valid:
            is_valid = False
        
        return is_valid, messages
    
    def get_available_models(self, provider: str) -> List[str]:
        """
        Get available models for a provider.
        
        Args:
            provider: AI provider name
            
        Returns:
            List of available model names
        """
        provider = provider.lower()
        return self.provider_models.get(provider, [])
    
    def validate_update_interval(self, interval: int) -> Tuple[bool, str]:
        """
        Validate update interval setting.
        
        Args:
            interval: Update interval in seconds
            
        Returns:
            Tuple of (is_valid, message)
        """
        if not isinstance(interval, int):
            return False, "Update interval must be an integer"
        
        if interval < 1:
            return False, "Update interval must be at least 1 second"
        
        if interval > 60:
            return False, "Update interval should not exceed 60 seconds"
        
        return True, f"Update interval {interval} seconds is valid"
