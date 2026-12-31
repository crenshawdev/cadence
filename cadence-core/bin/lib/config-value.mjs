// @ts-check
// config-value.mjs - the one answer to "does this key accept this value".
// config.mjs runs its dispatch on import, so nothing else can import it, and self-verify's explanation check has
// to answer exactly as validate and set do. The rules live here so both read one copy.
// Pure: no fs, no emit, no process.

// A value against its spec: null if ok, else an error string. The one point set, check and validate all reach.
/** @param {{type:string, min?:number, max?:number, values?:any[]}} spec @param {any} v */
export function checkValue(spec, v) {
  switch (spec.type) {
    case 'bool':
      return typeof v === 'boolean' ? null : 'expected true or false';
    case 'int':
      if (!Number.isInteger(v)) return 'expected an integer';
      if (spec.min !== undefined && v < spec.min) return `must be >= ${spec.min}`;
      if (spec.max !== undefined && v > spec.max) return `must be <= ${spec.max}`;
      return null;
    case 'string':
      return typeof v === 'string' ? null : 'expected a string';
    case 'string_or_null':
      return v === null || typeof v === 'string' ? null : 'expected a string or null';
    case 'enum':
      // null prints as the literal: Array#join left a dangling ", " that read as a truncated message
      return spec.values.includes(v) ? null
        : `must be one of: ${spec.values.map((x) => (x === null ? 'null' : x)).join(', ')}`;
    case 'array_string':
      if (!Array.isArray(v) || !v.every((x) => typeof x === 'string')) return 'expected a list of strings';
      return null;
    default:
      return `unknown schema type ${spec.type}`;
  }
}
