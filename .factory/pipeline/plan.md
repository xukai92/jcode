## Pipeline: Add Vertex AI Provider Support

### Goal
Add Google Cloud Vertex AI as a new LLM provider in jcode, enabling users to access Claude models (and potentially Gemini) through Vertex AI endpoints. This requires understanding the existing provider architecture, implementing the Vertex AI provider, and ensuring it integrates cleanly.

### Steps

| Step | Role | Task Summary | Depends On |
|------|------|-------------|-----------|
| S1 | researcher | Deep-dive into existing provider architecture — trait, registration, config, auth patterns | - |
| S2 | researcher | Research Vertex AI API for Claude models — endpoints, auth, request/response format differences from direct Anthropic API | - |
| S3 | strategist | Synthesize S1+S2 findings into an implementation strategy — what files to create/modify, reuse opportunities, config schema | S1, S2 |
| S4 | builder | Implement the Vertex AI provider based on S3 strategy | S3 |
| S5 | reviewer | Review the implementation for correctness, consistency with existing patterns, and edge cases | S4 |
| S6 | archivist | Archive the full pipeline findings and decisions | S5 |

### Gate Rules
- After S1+S2: PROCEED if both return actionable findings; REDIRECT if either is too shallow
- After S3: PROCEED if strategy is concrete with file paths and code patterns; REDIRECT if vague
- After S4: PROCEED if code compiles; REDIRECT with compiler errors (max 2 retries)
- After S5: PROCEED if reviewer approves; REDIRECT builder with fixes if issues found
