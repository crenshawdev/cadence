# Provider API wire reference

The exact request/response shapes `bin/review-provider.mjs` depends on, verified
against the live provider docs (2026-07-10). This is the maintained artifact: if
a provider changes its API, update the adapter in the script AND this file
together. The script isolates every provider-specific byte in its `ADAPTERS`
object so a change touches one place.

Model ID strings are deliberately NOT pinned here - they are discovered live via
`detect-models` (see `model-hints.json` for soft tier classification). Anything a
provider ships is selectable even if Cadence has never heard of it.

## OpenAI (Responses API)

- Host `https://api.openai.com`. Auth `Authorization: Bearer $OPENAI_API_KEY`.
- **Review:** `POST /v1/responses`.
  - `input`: array of `{role, content}` messages (system instruction + user artifact).
  - Structured output: `text.format = {type:"json_schema", name, strict:true, schema}`.
    NOTE: no nested `json_schema` object (that is the older Chat Completions shape).
    strict mode requires every object to carry `additionalProperties:false` and
    list all properties in `required`.
  - Effort: `reasoning.effort` in `none|minimal|low|medium|high|xhigh` (newest
    models also accept `max`; the supported set is model-dependent). Cadence's
    config enums cap at `high` - the levels above it are documented for
    completeness, not configurable.
  - Output text: `output_text`, or the `output[]` message item's
    `content[].text` where `type == "output_text"`. The adapter reads both.
  - Usage (checked 2026-09-01): `usage.input_tokens`, `usage.output_tokens`,
    `usage.total_tokens`, with `usage.input_tokens_details.cached_tokens` and
    `usage.output_tokens_details.reasoning_tokens` as BREAKDOWNS - `output_tokens`
    already includes the reasoning tokens. `extractUsage` reads `input_tokens`
    and `output_tokens`.
- **Detect:** `GET /v1/models` -> `{data:[{id, ...}]}`. IDs live in `data[].id`.

## Gemini (Generative Language API, generateContent)

- Host `https://generativelanguage.googleapis.com`. Auth header
  `x-goog-api-key: $GEMINI_API_KEY` (preferred over the `?key=` query param so the
  key stays out of URLs/logs).
- **Review:** `POST /v1beta/models/{model}:generateContent` (model id is in the path).
  - `systemInstruction.parts[].text` + `contents[].parts[].text`.
  - Structured output: `generationConfig.responseMimeType = "application/json"` +
    `generationConfig.responseSchema` (an OpenAPI-3.0 subset - it REJECTS
    `additionalProperties`, which the script strips for Gemini only).
  - Effort (Gemini 3.x): `generationConfig.thinkingConfig.thinkingLevel` in
    `minimal|low|medium|high`; the config's `xhigh` is sent as `high`. (Gemini 2.5 uses a numeric `thinkingBudget` instead;
    the effort dial targets current 3.x reviewers.)
  - Output text: `candidates[0].content.parts[].text`.
  - Usage (checked 2026-09-01): `usageMetadata`, NOT `usage` - fields
    `promptTokenCount`, `candidatesTokenCount`, `thoughtsTokenCount`,
    `totalTokenCount`, `cachedContentTokenCount`. `candidatesTokenCount`
    EXCLUDES thinking tokens where OpenAI and DeepSeek fold theirs in, so
    `extractUsage` reads `promptTokenCount` and
    `candidatesTokenCount + thoughtsTokenCount` to keep the pair comparable.
- **Detect:** `GET /v1beta/models` -> `{models:[{name:"models/<id>", supportedGenerationMethods:[...]}]}`.
  The adapter keeps entries whose `supportedGenerationMethods` include
  `generateContent` OR that omit the field entirely (absence is not evidence
  of inability), and strips the `models/` prefix.

## DeepSeek (Chat Completions API)

- Host `https://api.deepseek.com`. Auth `Authorization: Bearer $DEEPSEEK_API_KEY`.
- OpenAI-compatible, but the **Chat Completions** shape (`choices[].message`), NOT
  the Responses API the openai adapter uses - so it is its own adapter, not a
  base-URL swap.
- **Review:** `POST /chat/completions`.
  - `messages`: array of `{role, content}` (system instruction + user artifact).
  - Structured output: `response_format = {type:"json_object"}` (JSON mode).
    DeepSeek has NO server-side `json_schema` enforcement, so the adapter injects
    the BARE finding schema (the object to produce, not a `{name, schema}`
    wrapper) into the system prompt, and the shape is asserted on return by
    `validateFindings`/`validateConsult` (the same guard every adapter passes).
    json_object mode also requires the word "json" in the prompt, which the
    injected schema instruction supplies.
  - Effort: `reasoning_effort` (`low|medium|high`) - a first-class Chat
    Completions param, honored by thinking models (`deepseek-v4-pro`, the
    `deepseek-v4-flash` thinking mode) and ignored by non-thinking ones. The
    shared config effort enum also allows `minimal` and `xhigh`, which DeepSeek
    rejects, so the adapter clamps `minimal` up to `low` and `xhigh` down to
    `high`.
  - Output text: `choices[0].message.content`.
  - Usage (checked 2026-09-01): `usage.prompt_tokens`, `usage.completion_tokens`,
    `usage.total_tokens`, plus `prompt_cache_hit_tokens`,
    `prompt_cache_miss_tokens` and `completion_tokens_details.reasoning_tokens`;
    `completion_tokens` already includes the reasoning tokens. `extractUsage`
    reads `prompt_tokens` and `completion_tokens`.
- **Detect:** `GET /models` -> `{data:[{id, ...}]}`. IDs live in `data[].id`.
- Model ids as of 2026-07: `deepseek-v4-pro`, `deepseek-v4-flash` (the legacy
  `deepseek-chat`/`deepseek-reasoner` names retire 2026-07-24). Discovered live
  via `detect-models`; `model-hints.json` soft-classifies them.

## DeepInfra (Chat Completions API)

- Host `https://api.deepinfra.com/v1/openai`. Auth `Authorization: Bearer $DEEPINFRA_API_KEY`.
- The same Chat Completions shape as DeepSeek, under the `/v1/openai` prefix, so
  it shares DeepSeek's request builder (`chatJsonRequest`) and is its own adapter
  only for the host, the key variable and the model list. Docs read 2026-12-04:
  <https://docs.deepinfra.com/chat/overview>,
  <https://docs.deepinfra.com/chat/structured-outputs>,
  <https://docs.deepinfra.com/chat/reasoning>.
- **Review:** `POST /chat/completions`.
  - `messages`: array of `{role, content}` (system instruction + user artifact).
  - Structured output: `response_format = {type:"json_object"}`, which DeepInfra
    documents as "any valid JSON object, schema-free". The adapter injects the
    BARE finding schema into the system prompt, and the shape is asserted on
    return by `validateFindings`/`validateConsult`, exactly as for DeepSeek.
  - Effort: `reasoning_effort` (`none|low|medium|high`), honored by DeepInfra's
    reasoning models (its docs list `zai-org/GLM-5.2`, `moonshotai/Kimi-K3` and
    DeepSeek V4 builds) and `none` turns reasoning off. The shared config effort
    enum also allows `minimal` and `xhigh`, which DeepInfra does not document, so
    the adapter clamps `minimal` up to `low` and `xhigh` down to `high` and sends
    `none` as is.
  - Output text: `choices[0].message.content`.
  - Usage: `usage.prompt_tokens` and `usage.completion_tokens` (the two fields
    DeepInfra's chat overview reads); `extractUsage` reads exactly those. Whether
    `completion_tokens` includes reasoning tokens is not stated there, so it is
    taken as reported.
- **Detect:** `GET /v1/openai/models` (public) -> `{data:[{id, ...}]}`. IDs live
  in `data[].id` and are `org/name` (`zai-org/GLM-5.3`), which is why the shared
  model-id rule allows one `/`. Checked live 2026-12-04: `zai-org/GLM-5.3`,
  `zai-org/GLM-5.3-Flash`, `zai-org/GLM-5.2`, `moonshotai/Kimi-K3`,
  `deepseek-ai/DeepSeek-V4-Pro`, `deepseek-ai/DeepSeek-V4-Flash`.
  `model-hints.json` soft-classifies only the GLM-5.3 pair.

## Notes on record

- Both providers now promote newer wrapper APIs (OpenAI has always-Responses;
  Gemini tags generateContent "Legacy" and promotes an Interactions API). The
  paths above are current and fully supported; revisit if a provider deprecates them.
- The finding schema (`file, line, severity, claim, failure_scenario`) is defined
  once in the script (`FINDING_SCHEMA`) and sent to every provider in its own
  dialect - OpenAI strict `json_schema`, Gemini `responseSchema`, DeepSeek and DeepInfra as an
  in-prompt schema under json_object mode. Keep the shape we assert on return in
  sync with the shape we send.
- **Constraint keywords that ride the wire** (checked 2026-08-17). The schema
  carries `minimum`, `minLength`, `maxLength` and `maxItems`. OpenAI,
  DeepSeek and DeepInfra are sent all four unchanged; Gemini is sent three.
  - OpenAI structured outputs: supported on BASE models, which are the only
    models Cadence dispatches (fine-tuned models carry extra restrictions). The
    UNSUPPORTED set is the composition keywords plus, for objects,
    `unevaluatedProperties` / `propertyNames` / `minProperties` /
    `maxProperties`, and for arrays `unevaluatedItems` / `contains` /
    `minContains` / `maxContains` / `uniqueItems`. Do not add one of those to
    `FINDING_SCHEMA` - strict mode 400s on it.
  - Gemini `responseSchema` documents `maxItems`, yet refuses the findings
    array's 100 with a bare 400 (measured 2026-10-23). The adapter strips
    `maxItems` and `additionalProperties`, and only for Gemini.
  - DeepSeek and DeepInfra enforce NOTHING server-side (json_object mode has no schema), so
    the keywords are advisory prose in the system prompt there. That is what
    makes LOCAL validation the guarantee everywhere regardless: `validateFindings`
    mirrors every constraint in this schema, and a test runs both sides against
    the same fixtures.
