"""
Unit tests for error handling and reliability improvements.

Tests retry/backoff, circuit breaking, error tracking, and AI provider
network failure handling.
"""

import unittest
import time
from unittest.mock import patch, Mock

import requests

from backend.utils.retry import (
    RetryConfig, retry_with_backoff, RetryState, CircuitBreaker, circuit_breaker
)
from backend.utils.error_recovery import ErrorTracker
from backend.utils.exceptions import (
    DeepEchoError, AIProviderError, AIProviderConnectionError, AIProviderTimeoutError
)


class TestRetryMechanisms(unittest.TestCase):
    """Test cases for retry mechanisms and exponential backoff."""
    
    def test_retry_config_delay_calculation(self):
        """Test retry configuration delay calculation."""
        config = RetryConfig(
            max_attempts=5,
            base_delay=1.0,
            max_delay=10.0,
            backoff_factor=2.0,
            jitter=False
        )
        
        # Test exponential backoff
        self.assertEqual(config.calculate_delay(0), 1.0)  # 1.0 * 2^0
        self.assertEqual(config.calculate_delay(1), 2.0)  # 1.0 * 2^1
        self.assertEqual(config.calculate_delay(2), 4.0)  # 1.0 * 2^2
        self.assertEqual(config.calculate_delay(3), 8.0)  # 1.0 * 2^3
        
        # Test max delay cap
        self.assertEqual(config.calculate_delay(10), 10.0)  # Capped at max_delay
    
    def test_retry_config_with_jitter(self):
        """Test retry configuration with jitter enabled."""
        config = RetryConfig(
            base_delay=1.0,
            jitter=True,
            jitter_range=0.1
        )
        
        # With jitter, delay should vary around base value
        delay1 = config.calculate_delay(0)
        delay2 = config.calculate_delay(0)
        
        # Both should be close to 1.0 but potentially different
        self.assertGreaterEqual(delay1, 0.9)
        self.assertLessEqual(delay1, 1.1)
        self.assertGreaterEqual(delay2, 0.9)
        self.assertLessEqual(delay2, 1.1)
    
    def test_retry_state_tracking(self):
        """Test retry state tracking functionality."""
        config = RetryConfig(max_attempts=3)
        state = RetryState(config)
        
        # Initial state
        self.assertEqual(state.attempt, 0)
        self.assertTrue(state.should_retry())
        self.assertIsNone(state.last_exception)
        
        # Record attempts
        error1 = Exception("First error")
        state.record_attempt(error1)
        self.assertEqual(state.attempt, 1)
        self.assertTrue(state.should_retry())
        self.assertEqual(state.last_exception, error1)
        
        error2 = Exception("Second error")
        state.record_attempt(error2)
        self.assertEqual(state.attempt, 2)
        self.assertTrue(state.should_retry())
        
        error3 = Exception("Third error")
        state.record_attempt(error3)
        self.assertEqual(state.attempt, 3)
        self.assertFalse(state.should_retry())  # Max attempts reached
    
    @patch('time.sleep')
    def test_retry_decorator_success_after_failures(self, mock_sleep):
        """Test retry decorator with success after initial failures."""
        call_count = 0
        
        @retry_with_backoff(
            exceptions=ValueError,
            config=RetryConfig(max_attempts=3, base_delay=0.1)
        )
        def failing_function():
            nonlocal call_count
            call_count += 1
            if call_count < 3:
                raise ValueError(f"Attempt {call_count} failed")
            return "success"
        
        result = failing_function()
        
        self.assertEqual(result, "success")
        self.assertEqual(call_count, 3)
        self.assertEqual(mock_sleep.call_count, 2)  # 2 retries
    
    @patch('time.sleep')
    def test_retry_decorator_all_attempts_fail(self, mock_sleep):
        """Test retry decorator when all attempts fail."""
        call_count = 0
        
        @retry_with_backoff(
            exceptions=ValueError,
            config=RetryConfig(max_attempts=3, base_delay=0.1)
        )
        def always_failing_function():
            nonlocal call_count
            call_count += 1
            raise ValueError(f"Attempt {call_count} failed")
        
        with self.assertRaises(ValueError) as context:
            always_failing_function()
        
        self.assertIn("Attempt 3 failed", str(context.exception))
        self.assertEqual(call_count, 3)
        self.assertEqual(mock_sleep.call_count, 2)
    
    def test_retry_decorator_non_retryable_exception(self):
        """Test retry decorator with non-retryable exception."""
        call_count = 0
        
        @retry_with_backoff(
            exceptions=ValueError,  # Only retry on ValueError
            config=RetryConfig(max_attempts=3)
        )
        def function_with_different_error():
            nonlocal call_count
            call_count += 1
            raise TypeError("This should not be retried")
        
        with self.assertRaises(TypeError):
            function_with_different_error()
        
        self.assertEqual(call_count, 1)  # Should not retry
    
    def test_retry_callbacks(self):
        """Test retry decorator with callback functions."""
        retry_calls = []
        failure_calls = []
        
        def on_retry(state):
            retry_calls.append(state.attempt)
        
        def on_failure(state):
            failure_calls.append(state.attempt)
        
        @retry_with_backoff(
            exceptions=ValueError,
            config=RetryConfig(max_attempts=2, base_delay=0.01),
            on_retry=on_retry,
            on_failure=on_failure
        )
        def failing_function():
            raise ValueError("Always fails")
        
        with self.assertRaises(ValueError):
            failing_function()
        
        self.assertEqual(retry_calls, [1])  # Called once before second attempt
        self.assertEqual(failure_calls, [2])  # Called once after all attempts fail


class TestCircuitBreaker(unittest.TestCase):
    """Test cases for circuit breaker pattern."""
    
    def test_circuit_breaker_closed_state(self):
        """Test circuit breaker in closed state."""
        breaker = CircuitBreaker(failure_threshold=3, recovery_timeout=1.0)
        
        # Should start in closed state
        self.assertEqual(breaker.state, "closed")
        
        # Successful calls should work normally
        result = breaker.call(lambda: "success")
        self.assertEqual(result, "success")
        self.assertEqual(breaker.failure_count, 0)
    
    def test_circuit_breaker_opens_after_failures(self):
        """Test circuit breaker opens after threshold failures."""
        breaker = CircuitBreaker(failure_threshold=2, recovery_timeout=1.0)
        
        # First failure
        with self.assertRaises(ValueError):
            breaker.call(lambda: exec('raise ValueError("fail")'))
        self.assertEqual(breaker.state, "closed")
        self.assertEqual(breaker.failure_count, 1)
        
        # Second failure - should open circuit
        with self.assertRaises(ValueError):
            breaker.call(lambda: exec('raise ValueError("fail")'))
        self.assertEqual(breaker.state, "open")
        self.assertEqual(breaker.failure_count, 2)
        
        # Subsequent calls should fail immediately
        with self.assertRaises(DeepEchoError) as context:
            breaker.call(lambda: "should not execute")
        self.assertIn("Circuit breaker is open", str(context.exception))
    
    def test_circuit_breaker_recovery(self):
        """Test circuit breaker recovery after timeout."""
        breaker = CircuitBreaker(failure_threshold=1, recovery_timeout=0.1)
        
        # Cause failure to open circuit
        with self.assertRaises(ValueError):
            breaker.call(lambda: exec('raise ValueError("fail")'))
        self.assertEqual(breaker.state, "open")
        
        # Wait for recovery timeout
        time.sleep(0.2)
        
        # Next call should transition to half-open
        result = breaker.call(lambda: "success")
        self.assertEqual(result, "success")
        self.assertEqual(breaker.state, "closed")  # Success resets to closed
        self.assertEqual(breaker.failure_count, 0)
    
    def test_circuit_breaker_decorator(self):
        """Test circuit breaker decorator."""
        @circuit_breaker(failure_threshold=2, recovery_timeout=0.1)
        def test_function(should_fail=False):
            if should_fail:
                raise ValueError("Intentional failure")
            return "success"
        
        # Successful calls
        self.assertEqual(test_function(), "success")
        
        # Cause failures to open circuit
        with self.assertRaises(ValueError):
            test_function(should_fail=True)
        with self.assertRaises(ValueError):
            test_function(should_fail=True)
        
        # Circuit should be open now
        with self.assertRaises(DeepEchoError):
            test_function()
        
        # Access circuit breaker instance
        self.assertEqual(test_function.circuit_breaker.state, "open")




class TestErrorTracker(unittest.TestCase):
    """Test cases for error tracking and analysis."""
    
    def setUp(self):
        """Set up test fixtures."""
        self.tracker = ErrorTracker(max_events=100)
    
    def test_record_error_basic(self):
        """Test basic error recording."""
        error = ValueError("Test error")
        event = self.tracker.record_error(error, "test_component")
        
        self.assertEqual(event.error_type, "ValueError")
        self.assertEqual(event.error_message, "Test error")
        self.assertEqual(event.component, "test_component")
        self.assertEqual(event.severity, "error")
        
        # Check tracking data
        self.assertEqual(len(self.tracker.error_events), 1)
        self.assertEqual(self.tracker.error_counts["ValueError"], 1)
    
    def test_record_multiple_errors(self):
        """Test recording multiple errors."""
        errors = [
            (ValueError("Error 1"), "component_a"),
            (TypeError("Error 2"), "component_b"),
            (ValueError("Error 3"), "component_a"),
        ]
        
        for error, component in errors:
            self.tracker.record_error(error, component)
        
        # Check counts
        self.assertEqual(self.tracker.error_counts["ValueError"], 2)
        self.assertEqual(self.tracker.error_counts["TypeError"], 1)
        
        self.assertEqual(len(self.tracker.error_events), 3)


class TestNetworkFailureScenarios(unittest.TestCase):
    """Test cases for network failure scenarios."""
    
    @patch('requests.post')
    def test_ai_provider_connection_timeout(self, mock_post):
        """Test AI provider handling of connection timeouts."""
        from backend.ai.providers.deepseek_provider import DeepSeekProvider
        
        # Mock timeout exception
        mock_post.side_effect = requests.exceptions.Timeout("Connection timed out")
        
        provider = DeepSeekProvider("test-key")
        
        with self.assertRaises(AIProviderTimeoutError):
            provider.generate_response("test prompt")
        
        # Should have attempted retries
        self.assertGreater(mock_post.call_count, 1)
    
    @patch('requests.post')
    def test_ai_provider_connection_error(self, mock_post):
        """Test AI provider handling of connection errors."""
        from backend.ai.providers.deepseek_provider import DeepSeekProvider
        
        # Mock connection error
        mock_post.side_effect = requests.exceptions.ConnectionError("Network unreachable")
        
        provider = DeepSeekProvider("test-key")
        
        with self.assertRaises(AIProviderConnectionError):
            provider.generate_response("test prompt")
        
        # Should have attempted retries
        self.assertGreater(mock_post.call_count, 1)
    
    @patch('requests.post')
    def test_ai_provider_rate_limiting(self, mock_post):
        """Test AI provider handling of rate limiting."""
        from backend.ai.providers.deepseek_provider import DeepSeekProvider
        
        # Mock rate limit response
        mock_response = Mock()
        mock_response.status_code = 429
        mock_response.text = "Rate limit exceeded"
        mock_post.return_value = mock_response
        
        provider = DeepSeekProvider("test-key")
        
        with self.assertRaises(AIProviderError):
            provider.generate_response("test prompt")
    
    @patch('requests.post')
    def test_ai_provider_server_error_recovery(self, mock_post):
        """Test AI provider recovery from server errors."""
        from backend.ai.providers.deepseek_provider import DeepSeekProvider
        
        # Mock server error followed by success
        error_response = Mock()
        error_response.status_code = 500
        error_response.text = "Internal server error"
        
        success_response = Mock()
        success_response.status_code = 200
        success_response.json.return_value = {
            "choices": [{"message": {"content": "Success after retry"}}]
        }
        
        mock_post.side_effect = [error_response, success_response]
        
        provider = DeepSeekProvider("test-key")
        result = provider.generate_response("test prompt")
        
        self.assertEqual(result, "Success after retry")
        self.assertEqual(mock_post.call_count, 2)


if __name__ == '__main__':
    unittest.main()
