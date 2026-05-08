use super::{EventStream, Provider};
use crate::message::{ContentBlock, Message, Role, StreamEvent, ToolDefinition};
use anyhow::{Context, Result};
use async_trait::async_trait;
use futures::StreamExt;
use serde::Deserialize;
use std::pin::Pin;
use std::sync::{Arc, RwLock};
use tokio::sync::mpsc;
use tokio_stream::wrappers::ReceiverStream;

/// Default model
const DEFAULT_MODEL: &str = "claude-sonnet-4-6";

/// Default region
const DEFAULT_REGION: &str = "us-central1";

/// Anthropic version header for Vertex AI
const ANTHROPIC_VERSION: &str = "vertex-2023-10-16";

/// Vertex AI provider for accessing Claude models through Google Cloud
pub struct VertexAIProvider {
    model: Arc<RwLock<String>>,
    project_id: String,
    region: String,
}

impl VertexAIProvider {
    pub fn new() -> Result<Self> {
        let project_id = std::env::var("JCODE_VERTEX_PROJECT")
            .context("JCODE_VERTEX_PROJECT environment variable is required")?;

        let region = std::env::var("JCODE_VERTEX_REGION")
            .unwrap_or_else(|_| DEFAULT_REGION.to_string());

        let model = std::env::var("JCODE_VERTEX_MODEL")
            .unwrap_or_else(|_| DEFAULT_MODEL.to_string());

        Ok(Self {
            model: Arc::new(RwLock::new(model)),
            project_id,
            region,
        })
    }

    pub fn has_credentials() -> bool {
        // Check for JCODE_VERTEX_PROJECT and GCP credentials
        if std::env::var("JCODE_VERTEX_PROJECT").is_err() {
            return false;
        }

        // Check for standard GCP credential methods (ADC handles file discovery automatically)
        std::env::var("GOOGLE_APPLICATION_CREDENTIALS").is_ok()
            || std::env::var("GCLOUD_SERVICE_KEY").is_ok()
            || std::env::var("GOOGLE_CREDENTIALS").is_ok()
            || dirs::home_dir()
                .map(|h| h.join(".config/gcloud/application_default_credentials.json").exists())
                .unwrap_or(false)
    }

    async fn get_access_token(&self) -> Result<String> {
        let provider = gcp_auth::provider()
            .await
            .context("Failed to initialize GCP authentication")?;

        let scopes = &["https://www.googleapis.com/auth/cloud-platform"];
        let token = provider
            .token(scopes)
            .await
            .context("Failed to get GCP access token")?;

        Ok(token.as_str().to_string())
    }

    fn build_vertex_url(&self, model: &str) -> String {
        format!(
            "https://{}-aiplatform.googleapis.com/v1/projects/{}/locations/{}/publishers/anthropic/models/{}:streamRawPredict",
            self.region, self.project_id, self.region, model
        )
    }

    /// Parse SSE event from the buffer - similar to anthropic.rs
    fn parse_sse_event(buffer: &mut String) -> Option<SseEvent> {
        // Look for complete event (ends with double newline)
        let event_end = buffer.find("\n\n")?;
        let event_str = buffer[..event_end].to_string();
        buffer.drain(..event_end + 2);

        let mut event_type = String::new();
        let mut data = String::new();

        for line in event_str.lines() {
            if let Some(rest) = line.strip_prefix("event: ") {
                event_type = rest.to_string();
            } else if let Some(rest) = crate::util::sse_data_line(line) {
                data = rest.to_string();
            }
        }

        if event_type.is_empty() && data.is_empty() {
            return None;
        }

        Some(SseEvent { event_type, data })
    }

    /// Process SSE event and return StreamEvents - similar to anthropic.rs
    fn process_sse_event(
        event: &SseEvent,
        current_tool_use: &mut Option<ToolUseAccumulator>,
        input_tokens: &mut Option<u64>,
        output_tokens: &mut Option<u64>,
        cache_read_input_tokens: &mut Option<u64>,
        cache_creation_input_tokens: &mut Option<u64>,
    ) -> Vec<StreamEvent> {
        let mut events = Vec::new();

        match event.event_type.as_str() {
            "message_start" => {
                // Extract usage from message_start (includes cache info)
                if let Ok(parsed) = serde_json::from_str::<MessageStartEvent>(&event.data)
                    && let Some(usage) = parsed.message.usage
                {
                    *input_tokens = usage.input_tokens.map(|t| t as u64);
                    *cache_read_input_tokens = usage.cache_read_input_tokens.map(|t| t as u64);
                    *cache_creation_input_tokens =
                        usage.cache_creation_input_tokens.map(|t| t as u64);
                }
            }
            "content_block_start" => {
                if let Ok(parsed) = serde_json::from_str::<ContentBlockStartEvent>(&event.data) {
                    match parsed.content_block {
                        ApiContentBlockStart::Text { .. } => {
                            // Text block starting
                        }
                        ApiContentBlockStart::ToolUse { id, name } => {
                            *current_tool_use = Some(ToolUseAccumulator {
                                input_json: String::new(),
                            });
                            events.push(StreamEvent::ToolUseStart { id, name });
                        }
                    }
                }
            }
            "content_block_delta" => {
                if let Ok(parsed) = serde_json::from_str::<ContentBlockDeltaEvent>(&event.data) {
                    match parsed.delta {
                        ApiDelta::TextDelta { text } => {
                            events.push(StreamEvent::TextDelta(text));
                        }
                        ApiDelta::InputJsonDelta { partial_json } => {
                            if let Some(tool) = current_tool_use {
                                tool.input_json.push_str(&partial_json);
                            }
                            events.push(StreamEvent::ToolInputDelta(partial_json));
                        }
                    }
                }
            }
            "content_block_stop" => {
                if current_tool_use.take().is_some() {
                    events.push(StreamEvent::ToolUseEnd);
                }
            }
            "message_delta" => {
                if let Ok(parsed) = serde_json::from_str::<MessageDeltaEvent>(&event.data) {
                    if let Some(usage) = parsed.usage {
                        *output_tokens = usage.output_tokens.map(|t| t as u64);
                    }
                    if let Some(stop_reason) = parsed.delta.stop_reason {
                        events.push(StreamEvent::MessageEnd {
                            stop_reason: Some(stop_reason),
                        });
                    }
                }
            }
            "message_stop" => {
                // Final message stop
            }
            "ping" => {
                // Keepalive, ignore
            }
            "error" => {
                crate::logging::error(&format!("Vertex AI stream error: {}", event.data));
                events.push(StreamEvent::Error {
                    message: event.data.clone(),
                    retry_after_secs: None,
                });
            }
            _ => {
                // Unknown event type, ignore
            }
        }

        events
    }

    fn build_request_body(
        &self,
        messages: &[Message],
        tools: &[ToolDefinition],
        system: &str,
    ) -> Result<serde_json::Value> {
        // Convert messages to Anthropic API format (similar to anthropic.rs)
        let api_messages: Vec<serde_json::Value> = messages
            .iter()
            .map(|msg| {
                let role = match msg.role {
                    Role::User => "user",
                    Role::Assistant => "assistant",
                };

                let content: Vec<serde_json::Value> = msg.content
                    .iter()
                    .filter_map(|block| match block {
                        ContentBlock::Text { text, .. } => {
                            Some(serde_json::json!({
                                "type": "text",
                                "text": text
                            }))
                        }
                        ContentBlock::ToolUse { id, name, input } => {
                            Some(serde_json::json!({
                                "type": "tool_use",
                                "id": id,
                                "name": name,
                                "input": input
                            }))
                        }
                        ContentBlock::ToolResult { tool_use_id, content, is_error } => {
                            Some(serde_json::json!({
                                "type": "tool_result",
                                "tool_use_id": tool_use_id,
                                "content": content,
                                "is_error": is_error.unwrap_or(false)
                            }))
                        }
                        _ => None,
                    })
                    .collect();

                serde_json::json!({
                    "role": role,
                    "content": content
                })
            })
            .collect();

        // Build tools array
        let api_tools: Vec<serde_json::Value> = tools
            .iter()
            .map(|tool| {
                serde_json::json!({
                    "name": tool.name,
                    "description": tool.description,
                    "input_schema": tool.input_schema
                })
            })
            .collect();

        // Build request body (Anthropic format minus model field, plus anthropic_version)
        let mut request = serde_json::json!({
            "anthropic_version": ANTHROPIC_VERSION,
            "max_tokens": 32768,
            "messages": api_messages,
            "stream": true
        });

        if !system.trim().is_empty() {
            request["system"] = serde_json::Value::String(system.to_string());
        }

        if !api_tools.is_empty() {
            request["tools"] = serde_json::Value::Array(api_tools);
        }

        Ok(request)
    }
}

#[async_trait]
impl Provider for VertexAIProvider {
    async fn complete(
        &self,
        messages: &[Message],
        tools: &[ToolDefinition],
        system: &str,
        _resume_session_id: Option<&str>,
    ) -> Result<EventStream> {
        let model = self.model();
        let access_token = self.get_access_token().await?;
        let url = self.build_vertex_url(&model);
        let request_body = self.build_request_body(messages, tools, system)?;

        let (tx, rx) = mpsc::channel::<Result<StreamEvent>>(64);

        // Spawn async task to handle the request
        let tx_clone = tx.clone();
        tokio::spawn(async move {
            let client = reqwest::Client::new();

            let response = client
                .post(&url)
                .header("Authorization", format!("Bearer {}", access_token))
                .header("Content-Type", "application/json")
                .json(&request_body)
                .send()
                .await;

            match response {
                Ok(resp) if resp.status().is_success() => {
                    let mut stream = resp.bytes_stream();
                    let mut buffer = String::new();
                    let mut current_tool_use: Option<ToolUseAccumulator> = None;
                    let mut input_tokens: Option<u64> = None;
                    let mut output_tokens: Option<u64> = None;
                    let mut cache_read_input_tokens: Option<u64> = None;
                    let mut cache_creation_input_tokens: Option<u64> = None;

                    while let Some(chunk_result) = stream.next().await {
                        match chunk_result {
                            Ok(chunk) => {
                                let chunk_str = String::from_utf8_lossy(&chunk);
                                buffer.push_str(&chunk_str);

                                // Process complete SSE events
                                while let Some(event) = Self::parse_sse_event(&mut buffer) {
                                    let events = Self::process_sse_event(
                                        &event,
                                        &mut current_tool_use,
                                        &mut input_tokens,
                                        &mut output_tokens,
                                        &mut cache_read_input_tokens,
                                        &mut cache_creation_input_tokens,
                                    );
                                    for stream_event in events {
                                        if tx_clone.send(Ok(stream_event)).await.is_err() {
                                            return;
                                        }
                                    }
                                }
                            }
                            Err(e) => {
                                let _ = tx_clone
                                    .send(Err(anyhow::anyhow!("Stream error: {}", e)))
                                    .await;
                                return;
                            }
                        }
                    }

                    // Send final token usage if available
                    if input_tokens.is_some() || output_tokens.is_some() {
                        if cache_read_input_tokens.is_some()
                            || cache_creation_input_tokens.is_some()
                        {
                            crate::logging::info(&format!(
                                "Prompt cache: read={:?} created={:?}",
                                cache_read_input_tokens, cache_creation_input_tokens
                            ));
                        }
                        let _ = tx_clone
                            .send(Ok(StreamEvent::TokenUsage {
                                input_tokens,
                                output_tokens,
                                cache_read_input_tokens,
                                cache_creation_input_tokens,
                            }))
                            .await;
                    }
                }
                Ok(resp) => {
                    let status = resp.status();
                    let body = resp.text().await.unwrap_or_default();
                    let _ = tx_clone
                        .send(Err(anyhow::anyhow!(
                            "Vertex AI API error ({}): {}",
                            status,
                            body
                        )))
                        .await;
                }
                Err(e) => {
                    let _ = tx_clone
                        .send(Err(anyhow::anyhow!("Request failed: {}", e)))
                        .await;
                }
            }
        });

        Ok(Box::pin(ReceiverStream::new(rx))
            as Pin<Box<dyn futures::Stream<Item = Result<StreamEvent>> + Send>>)
    }

    fn name(&self) -> &str {
        "vertex-ai"
    }

    fn model(&self) -> String {
        self.model.read().unwrap_or_else(|p| p.into_inner()).clone()
    }

    fn supports_image_input(&self) -> bool {
        // Claude models on Vertex AI support images
        true
    }

    fn set_model(&self, model: &str) -> Result<()> {
        *self.model.write().unwrap_or_else(|p| p.into_inner()) = model.to_string();
        Ok(())
    }

    fn available_models(&self) -> Vec<&'static str> {
        vec![
            "claude-sonnet-4-6",
            "claude-opus-4-6",
            "claude-haiku-4-5",
            "claude-3-5-sonnet-20241022",
            "claude-3-5-haiku-20241022",
        ]
    }

    fn available_models_display(&self) -> Vec<String> {
        self.available_models()
            .into_iter()
            .map(str::to_string)
            .collect()
    }

    fn context_window(&self) -> usize {
        // Most Claude models have 200k context
        200_000
    }

    fn fork(&self) -> Arc<dyn Provider> {
        Arc::new(Self {
            model: Arc::new(RwLock::new(self.model())),
            project_id: self.project_id.clone(),
            region: self.region.clone(),
        })
    }
}

// ============================================================================
// SSE Response Types
// ============================================================================

/// SSE event from the stream
struct SseEvent {
    event_type: String,
    data: String,
}

/// Accumulator for tool_use blocks (input comes in chunks)
struct ToolUseAccumulator {
    input_json: String,
}

// Response types for SSE parsing (same as in anthropic.rs)

#[derive(Deserialize)]
struct MessageStartEvent {
    message: MessageStartMessage,
}

#[derive(Deserialize)]
struct MessageStartMessage {
    usage: Option<UsageInfo>,
}

#[derive(Deserialize)]
struct ContentBlockStartEvent {
    #[serde(rename = "index")]
    _index: u32,
    content_block: ApiContentBlockStart,
}

#[derive(Deserialize)]
#[serde(tag = "type")]
enum ApiContentBlockStart {
    #[serde(rename = "text")]
    Text {
        #[serde(rename = "text")]
        _text: String,
    },
    #[serde(rename = "tool_use")]
    ToolUse { id: String, name: String },
}

#[derive(Deserialize)]
struct ContentBlockDeltaEvent {
    #[serde(rename = "index")]
    _index: u32,
    delta: ApiDelta,
}

#[derive(Deserialize)]
#[serde(tag = "type")]
enum ApiDelta {
    #[serde(rename = "text_delta")]
    TextDelta { text: String },
    #[serde(rename = "input_json_delta")]
    InputJsonDelta { partial_json: String },
}

#[derive(Deserialize)]
struct MessageDeltaEvent {
    delta: MessageDeltaDelta,
    usage: Option<UsageInfo>,
}

#[derive(Deserialize)]
struct MessageDeltaDelta {
    stop_reason: Option<String>,
}

#[derive(Deserialize)]
struct UsageInfo {
    input_tokens: Option<u32>,
    output_tokens: Option<u32>,
    cache_read_input_tokens: Option<u32>,
    cache_creation_input_tokens: Option<u32>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_credentials() {
        // Test would need to mock environment variables
        // For now, just test that the function exists
        let _has_creds = VertexAIProvider::has_credentials();
    }

    #[test]
    fn builds_correct_url() {
        let provider = VertexAIProvider {
            model: Arc::new(RwLock::new("test-model".to_string())),
            project_id: "test-project".to_string(),
            region: "us-west1".to_string(),
        };

        let url = provider.build_vertex_url("claude-sonnet-4");
        let expected = "https://us-west1-aiplatform.googleapis.com/v1/projects/test-project/locations/us-west1/publishers/anthropic/models/claude-sonnet-4:streamRawPredict";
        assert_eq!(url, expected);
    }

    #[test]
    fn can_set_model() {
        let provider = VertexAIProvider {
            model: Arc::new(RwLock::new("initial-model".to_string())),
            project_id: "test-project".to_string(),
            region: "us-west1".to_string(),
        };

        assert_eq!(provider.model(), "initial-model");
        provider.set_model("new-model").unwrap();
        assert_eq!(provider.model(), "new-model");
    }
}