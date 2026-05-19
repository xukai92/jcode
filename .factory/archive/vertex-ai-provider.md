---
tags:
  - factory
  - pipeline
  - vertex-ai
  - llm-provider
project: jcode
date: 2026-05-07
source: factory-archivist
---

# Pipeline: Add Vertex AI Provider Support

## Goal
Add Google Cloud Vertex AI as a new LLM provider for accessing Claude models.

## Steps Executed

### S1 (Researcher) — Provider Architecture Analysis
Deep-dived into existing provider architecture:
- Provider trait implementation pattern
- Registration via ActiveProvider enum
- MultiProvider struct for unified interface
- Startup detection and initialization flow
- Bedrock provider as reference template

### S2 (Researcher) — Vertex AI API Research
Researched Vertex AI API specifications:
- Endpoint format: `{region}-aiplatform.googleapis.com`
- OAuth2 authentication via Application Default Credentials (ADC)
- Request format identical to Anthropic API minus model field, plus `anthropic_version: "vertex-2023-10-16"`
- Identical Server-Sent Events (SSE) streaming format

### S3 (Strategist) — Implementation Strategy
Synthesized implementation approach:
- Identified 7 files requiring modification
- Recommended `gcp_auth` crate for OAuth2 handling
- Defined environment variable schema
- Planned integration points with existing provider system

### S4 (Builder) — Implementation
Implemented the complete provider:
- Created `vertex_ai.rs` (560 lines) with full Provider trait implementation
- Modified 6 existing files for integration
- Added Cargo.toml dependency

### S5 (Reviewer) — Code Review
Verdict: FIX — identified critical issues:
- SSE parsing bug (not using `sse_data_line` utility)
- Missing cache token tracking fields
- Credential detection using `~` paths instead of proper home directory detection
- Wrong `gcp_auth` version (0.13 doesn't exist)

### Manual Fixes Applied
- Fixed SSE parsing to use `crate::util::sse_data_line()` for robustness
- Added cache token support for prompt caching observability
- Fixed credential detection with `dirs::home_dir()` 
- Updated to correct `gcp_auth = "0.12"` version
- Replaced `AuthenticationManager` with `gcp_auth::provider()` async API
- Cleaned up unused `token_provider` field and `Serialize` import

## Files Changed

### New Files
- `src/provider/vertex_ai.rs` — Complete Vertex AI provider implementation (~530 lines)

### Modified Files
- `Cargo.toml` — Added `gcp_auth = "0.12"` dependency
- `crates/jcode-provider-core/src/selection.rs` — Added VertexAI to ActiveProvider enum, availability checks, provider hints, fallback logic
- `src/provider/mod.rs` — Registered vertex_ai module, added to MultiProvider struct
- `src/provider/startup.rs` — Added credential detection and initialization logic
- `src/provider/dispatch.rs` — Added completion dispatch for unified and split modes
- `src/provider/accessors.rs` — Added VertexAI accessor method

## Key Technical Decisions

### Authentication Strategy
- Used `gcp_auth` crate for native async OAuth2 instead of shelling out to `gcloud`
- Provider calls `gcp_auth::provider().await` per-request (handles token caching internally)
- Supports both service account key files and `gcloud auth application-default login`

### Integration Approach
- SSE parsing reuses existing `crate::util::sse_data_line()` utility for consistency
- Cache token tracking included for prompt caching observability
- Follows existing provider pattern for seamless integration

### Default Configuration
- Default region: `us-central1`
- Default model: `claude-sonnet-4-6`
- Graceful fallback when credentials unavailable

## Configuration

### Required Environment Variables
```bash
export JCODE_VERTEX_PROJECT="your-gcp-project"    # Required: GCP project ID
```

### Optional Environment Variables
```bash
export JCODE_VERTEX_REGION="us-central1"           # Optional: GCP region (default: us-central1)
export JCODE_VERTEX_MODEL="claude-sonnet-4-6"      # Optional: model name (default: claude-sonnet-4-6)
```

### Authentication Setup
One of the following:
1. **Service Account Key**: `export GOOGLE_APPLICATION_CREDENTIALS="/path/to/service-account.json"`
2. **Application Default Credentials**: `gcloud auth application-default login`

## Implementation Status
- **Complete**: All provider functionality implemented
- **Reviewed**: Critical issues identified and addressed
- **Pending**: Final `cargo check` verification (Rust toolchain not available in pipeline environment)

## Architecture Notes
The Vertex AI provider integrates seamlessly with jcode's existing provider system:
- Implements the standard Provider trait
- Uses unified MultiProvider dispatch mechanism  
- Supports both streaming and non-streaming completions
- Includes proper error handling and credential validation
- Maintains compatibility with existing provider selection logic

## Next Steps
1. Verify compilation with `cargo check`
2. Integration testing with actual Vertex AI credentials
3. Performance benchmarking against other providers
4. Documentation updates for end users