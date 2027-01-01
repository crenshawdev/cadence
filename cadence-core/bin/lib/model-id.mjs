// @ts-check
// model-id.mjs - the one answer to "is this string a model id". Pure and total: no imports, no I/O, never throws.
// One predicate on purpose: review-provider's `--model` and its detect-models listing both enforce it, and a second
// spelling is how a rule ends up enforced at two strengths. `ModelId` in database/src/settings.rs holds the same rule.
// Shape: one part, or two parts around a single `/` (`org/name`, DeepInfra's form). A part starts alphanumeric, then
// letters, digits and `.` `_` `:` `-`; 128 at most over the whole id; `:` is for OpenAI fine-tune ids.
// A `/` is safe because the id rides a JSON request body for openai, deepseek and deepinfra, and Gemini's adapter
// percent-encodes the one URL segment it goes in. A leading, trailing or doubled `/`, a `..` segment and a third
// part stay refused (each part must open alphanumeric). Quotes, whitespace, `?`, `#`, `$` and the backtick break a
// single-quoted shell word or a URL, and a leading `-` would read as a flag.
const MODEL_ID = /^(?=.{1,128}$)[A-Za-z0-9][A-Za-z0-9._:-]*(?:\/[A-Za-z0-9][A-Za-z0-9._:-]*)?$/;

/** @param {unknown} v @returns {boolean} */
export function isModelId(v) {
  return typeof v === 'string' && MODEL_ID.test(v);
}
