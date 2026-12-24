// A generic reader for an OpenAPI 3.x document (/developers/openapi.json):
// every operation with its parameters, request body, responses and examples
// (the document's own, else made up from the schema), local $refs followed,
// and a curl line per operation (websocat for a WebSocket). The Developers
// reference pages draw what this returns as React text, never as HTML. No
// React here, so `npm test` runs it directly.

type Obj = Record<string, unknown>
const isObj = (v: unknown): v is Obj => !!v && typeof v === 'object' && !Array.isArray(v)
const str = (v: unknown): string => (typeof v === 'string' ? v : '')

export type ParamIn = 'path' | 'query' | 'header' | 'cookie'
export type Param = { name: string; in: ParamIn; required: boolean; description: string; type: string; example: string | null }
export type Body = { contentType: string; required: boolean; description: string; type: string; example: unknown }
export type Resp = { status: string; description: string; contentType: string | null; type: string; example: unknown }
/** Who may call it: anyone, anyone (a key adds something), or only with a token. */
export type Auth = 'none' | 'optional' | 'required'
/** A credential an operation takes, from the document's security schemes: how it's sent, and the variable a curl
 * line names it by ($PARTNER_KEY for a scheme called partnerKey). */
export type Credential = { scheme: string; words: string; via: 'bearer' | 'header' | 'query' | 'cookie'; name: string; variable: string }
export type Operation = {
  id: string
  method: string
  path: string
  summary: string
  description: string
  tags: string[]
  params: Param[]
  body: Body | null
  responses: Resp[]
  auth: Auth
  /** The credentials it takes (any one of them), in the document's order. */
  needs: Credential[]
  websocket: boolean
  deprecated: boolean
}
export type Spec = { title: string; version: string; description: string; server: string; tags: { name: string; description: string }[]; operations: Operation[] }

const METHODS = ['get', 'head', 'post', 'put', 'patch', 'delete', 'options'] as const

/** A JSON pointer inside the document (`#/components/schemas/Pool`). */
function pointer(doc: Obj, ref: string): unknown {
  if (!ref.startsWith('#/')) return undefined
  let cur: unknown = doc
  for (const raw of ref.slice(2).split('/')) {
    const k = raw.replace(/~1/g, '/').replace(/~0/g, '~')
    if (!isObj(cur) && !Array.isArray(cur)) return undefined
    cur = (cur as Obj)[k]
  }
  return cur
}

/** `v` with a local $ref followed (a chain of them too); a missing or looping ref gives {}. */
function deref(doc: Obj, v: unknown, seen: Set<string> = new Set()): Obj {
  if (!isObj(v)) return {}
  const ref = str(v.$ref)
  if (!ref) return v
  if (seen.has(ref) || seen.size > 20) return {}
  seen.add(ref)
  return deref(doc, pointer(doc, ref), seen)
}

/** A schema's type in a few words: "string", "integer (1 to 1000)", "one of 1m, 5m, 1h", "array of Pool". */
export function typeWords(doc: Obj, raw: unknown, depth = 0): string {
  const name = isObj(raw) && str(raw.$ref) ? str(raw.$ref).split('/').pop() ?? '' : ''
  const s = deref(doc, raw)
  if (Array.isArray(s.enum) && s.enum.length) return `one of ${s.enum.slice(0, 8).map((x) => String(x)).join(', ')}${s.enum.length > 8 ? ', …' : ''}`
  if (s.const !== undefined) return JSON.stringify(s.const)
  for (const k of ['oneOf', 'anyOf'] as const) {
    const alts = Array.isArray(s[k]) ? (s[k] as unknown[]) : null
    if (alts && depth < 3) return alts.map((a) => typeWords(doc, a, depth + 1)).filter(Boolean).join(' or ')
  }
  const types = (Array.isArray(s.type) ? s.type : [s.type]).filter((t): t is string => typeof t === 'string')
  const nullable = types.includes('null') || s.nullable === true
  const t = types.find((x) => x !== 'null') ?? (s.properties ? 'object' : '')
  let w = t
  if (t === 'array') w = depth < 3 ? `array of ${typeWords(doc, s.items, depth + 1) || 'values'}` : 'array'
  else if (t === 'object' && name) w = name
  else if (t === 'string' && str(s.format)) w = `string (${str(s.format)})`
  else if ((t === 'integer' || t === 'number') && (typeof s.minimum === 'number' || typeof s.maximum === 'number'))
    w = `${t} (${typeof s.minimum === 'number' ? s.minimum : '…'} to ${typeof s.maximum === 'number' ? s.maximum : '…'})`
  if (!w && name) w = name
  return nullable && w ? `${w} or null` : w
}

/** An example value made up from a schema, when the document gives none. */
export function exampleOf(doc: Obj, raw: unknown, depth = 0): unknown {
  const s = deref(doc, raw)
  if (s.example !== undefined) return s.example
  if (Array.isArray(s.examples) && s.examples.length) return s.examples[0]
  if (s.const !== undefined) return s.const
  if (s.default !== undefined) return s.default
  if (Array.isArray(s.enum) && s.enum.length) return s.enum[0]
  if (depth > 5) return null
  for (const k of ['oneOf', 'anyOf'] as const) if (Array.isArray(s[k]) && (s[k] as unknown[]).length) return exampleOf(doc, (s[k] as unknown[])[0], depth + 1)
  if (Array.isArray(s.allOf)) {
    const out: Obj = {}
    for (const part of s.allOf) {
      const v = exampleOf(doc, part, depth + 1)
      if (isObj(v)) Object.assign(out, v)
    }
    return out
  }
  const types = (Array.isArray(s.type) ? s.type : [s.type]).filter((t): t is string => typeof t === 'string')
  const t = types.find((x) => x !== 'null') ?? (s.properties ? 'object' : types[0])
  switch (t) {
    case 'object': {
      const out: Obj = {}
      if (isObj(s.properties)) for (const [k, v] of Object.entries(s.properties).slice(0, 40)) out[k] = exampleOf(doc, v, depth + 1)
      return out
    }
    case 'array':
      return s.items === undefined ? [] : [exampleOf(doc, s.items, depth + 1)]
    case 'string':
      return s.format === 'date-time' ? '2026-12-19T12:00:00Z' : s.format === 'date' ? '2026-12-19' : 'string'
    case 'integer':
    case 'number':
      return typeof s.minimum === 'number' ? s.minimum : 0
    case 'boolean':
      return false
    case 'null':
      return null
    default:
      return null
  }
}

/** A media type's example: `example`, the first of `examples`, else the schema's. */
function mediaExample(doc: Obj, media: Obj): unknown {
  if (media.example !== undefined) return media.example
  if (isObj(media.examples)) {
    const first = Object.values(media.examples)[0]
    const e = deref(doc, first)
    if (e.value !== undefined) return e.value
  }
  return media.schema === undefined ? undefined : exampleOf(doc, media.schema)
}

/** The JSON media type of a `content` map, else its first. */
function pickMedia(content: unknown): [string, Obj] | null {
  if (!isObj(content)) return null
  const keys = Object.keys(content)
  const k = keys.find((x) => /json/i.test(x)) ?? keys[0]
  return k && isObj(content[k]) ? [k, content[k] as Obj] : null
}

function paramOf(doc: Obj, raw: unknown): Param | null {
  const p = deref(doc, raw)
  const name = str(p.name)
  const where = str(p.in) as ParamIn
  if (!name || !['path', 'query', 'header', 'cookie'].includes(where)) return null
  const schema = p.schema ?? {}
  const ex = p.example !== undefined ? p.example : isObj(p.examples) ? deref(doc, Object.values(p.examples)[0]).value : deref(doc, schema).example
  return {
    name,
    in: where,
    required: where === 'path' || p.required === true,
    description: str(p.description) || str(deref(doc, schema).description),
    type: typeWords(doc, schema),
    example: ex === undefined || ex === null ? null : typeof ex === 'string' ? ex : JSON.stringify(ex),
  }
}

/** Security in force: an empty requirement ({}) among them means a token is optional; only {} means none. */
function authOf(sec: unknown): Auth {
  if (!Array.isArray(sec) || sec.length === 0) return 'none'
  const named = sec.some((r) => isObj(r) && Object.keys(r).length > 0)
  if (!named) return 'none'
  const empty = sec.some((r) => isObj(r) && Object.keys(r).length === 0)
  return empty ? 'optional' : 'required'
}

/** "partnerKey" → "partner key". */
const schemeWords = (n: string) => n.replace(/([a-z0-9])([A-Z])/g, '$1 $2').replace(/[_-]+/g, ' ').toLowerCase().trim()
/** "partnerKey" → "$PARTNER_KEY". */
const schemeVariable = (n: string) => `$${n.replace(/([a-z0-9])([A-Z])/g, '$1_$2').replace(/[^A-Za-z0-9]+/g, '_').toUpperCase()}`

/** The credentials named in the requirements in force, read from the document's security schemes. */
function credentialsOf(doc: Obj, sec: unknown): Credential[] {
  if (!Array.isArray(sec)) return []
  const schemes = isObj(doc.components) && isObj(doc.components.securitySchemes) ? doc.components.securitySchemes : {}
  const out: Credential[] = []
  for (const r of sec) {
    if (!isObj(r)) continue
    for (const name of Object.keys(r)) {
      if (out.some((c) => c.scheme === name)) continue
      const sc = deref(doc, schemes[name])
      const where = str(sc.in)
      const via: Credential['via'] = str(sc.type) === 'apiKey' && (where === 'header' || where === 'query' || where === 'cookie') ? where : 'bearer'
      out.push({ scheme: name, words: schemeWords(name), via, name: via === 'bearer' ? 'Authorization' : str(sc.name) || name, variable: schemeVariable(name) })
    }
  }
  return out
}

/** The document read into operations, in path order then method order; null when it isn't OpenAPI 3. */
export function readSpec(v: unknown, fallbackServer: string): Spec | null {
  if (!isObj(v) || !/^3\./.test(str(v.openapi)) || !isObj(v.paths)) return null
  const doc = v
  const info = isObj(v.info) ? v.info : {}
  const servers = Array.isArray(v.servers) ? v.servers : []
  const first = servers.map((s) => (isObj(s) ? str(s.url) : '')).find((u) => /^https?:\/\//.test(u))
  const server = (first ?? fallbackServer).replace(/\/+$/, '')
  const tags = (Array.isArray(v.tags) ? v.tags : []).filter(isObj).map((t) => ({ name: str(t.name), description: str(t.description) })).filter((t) => t.name)
  const operations: Operation[] = []
  for (const [path, rawItem] of Object.entries(doc.paths as Obj)) {
    const item = deref(doc, rawItem)
    const shared = (Array.isArray(item.parameters) ? item.parameters : []).map((p) => paramOf(doc, p)).filter((p): p is Param => !!p)
    for (const method of METHODS) {
      const op = item[method]
      if (!isObj(op)) continue
      const own = (Array.isArray(op.parameters) ? op.parameters : []).map((p) => paramOf(doc, p)).filter((p): p is Param => !!p)
      // An operation's own parameter replaces the path's of the same name and place.
      const params = [...shared.filter((s) => !own.some((o) => o.name === s.name && o.in === s.in)), ...own]
      let body: Body | null = null
      const rb = deref(doc, op.requestBody)
      const media = pickMedia(rb.content)
      if (media) body = { contentType: media[0], required: rb.required === true, description: str(rb.description), type: typeWords(doc, media[1].schema), example: mediaExample(doc, media[1]) }
      const responses: Resp[] = []
      if (isObj(op.responses))
        for (const [status, rr] of Object.entries(op.responses)) {
          const r = deref(doc, rr)
          const m = pickMedia(r.content)
          responses.push({ status, description: str(r.description), contentType: m ? m[0] : null, type: m ? typeWords(doc, m[1].schema) : '', example: m ? mediaExample(doc, m[1]) : undefined })
        }
      responses.sort((a, b) => a.status.localeCompare(b.status))
      operations.push({
        id: str(op.operationId) || `${method} ${path}`,
        method: method.toUpperCase(),
        path,
        summary: str(op.summary),
        description: str(op.description),
        tags: (Array.isArray(op.tags) ? op.tags : []).filter((t): t is string => typeof t === 'string'),
        params,
        body,
        responses,
        auth: authOf(op.security !== undefined ? op.security : doc.security),
        needs: credentialsOf(doc, op.security !== undefined ? op.security : doc.security),
        websocket: op['x-websocket'] === true || responses.some((r) => r.status === '101'),
        deprecated: op.deprecated === true,
      })
    }
  }
  operations.sort((a, b) => a.path.localeCompare(b.path) || METHODS.indexOf(a.method.toLowerCase() as (typeof METHODS)[number]) - METHODS.indexOf(b.method.toLowerCase() as (typeof METHODS)[number]))
  return { title: str(info.title), version: str(info.version), description: str(info.description), server, tags, operations }
}

/** Quoted for a POSIX shell: inside single quotes, a quote is '\''. */
export const shellQuote = (s: string) => `'${s.replace(/'/g, `'\\''`)}'`

/** The operation's URL: path parameters filled from their examples (else `<name>`), required query
 * parameters and those with an example appended. */
export function urlOf(op: Operation, server: string): string {
  let path = op.path
  for (const p of op.params.filter((x) => x.in === 'path')) path = path.split(`{${p.name}}`).join(p.example != null ? encodeURIComponent(p.example) : `<${p.name}>`)
  const q = op.params
    .filter((p) => p.in === 'query' && (p.required || p.example != null))
    .map((p) => `${encodeURIComponent(p.name)}=${p.example != null ? encodeURIComponent(p.example).replace(/%2C/gi, ',') : `<${p.name}>`}`)
  return `${server}${path}${q.length ? `?${q.join('&')}` : ''}`
}

/** A line to try the operation: curl (with the credential when one is needed, sent the way its scheme says: a
 * Bearer header, another header, a query parameter or a cookie; and the JSON body), or websocat for a WebSocket. */
export function curlLine(op: Operation, server: string): string {
  let url = urlOf(op, server)
  const fallback: Credential = { scheme: 'key', words: 'key', via: 'bearer', name: 'Authorization', variable: '$MB_KEY' }
  const cred = op.auth === 'required' ? (op.needs[0] ?? fallback) : null
  if (cred?.via === 'query') url += `${url.includes('?') ? '&' : '?'}${encodeURIComponent(cred.name)}=${cred.variable}`
  if (op.websocket) return `websocat ${shellQuote(url.replace(/^http/, 'ws'))}`
  const parts = ['curl', '-s']
  // A stream of Server-Sent Events: shown as it comes, not when it ends.
  if (op.responses.some((r) => r.contentType === 'text/event-stream')) parts.push('-N')
  if (op.method !== 'GET') parts.push('-X', op.method)
  if (cred?.via === 'bearer') parts.push('-H', `"Authorization: Bearer ${cred.variable}"`)
  if (cred?.via === 'header') parts.push('-H', `"${cred.name}: ${cred.variable}"`)
  if (cred?.via === 'cookie') parts.push('-b', `"${cred.name}=${cred.variable}"`)
  if (op.body) {
    parts.push('-H', shellQuote(`content-type: ${op.body.contentType}`))
    if (op.body.example !== undefined) parts.push('-d', shellQuote(JSON.stringify(op.body.example)))
  }
  parts.push(shellQuote(url))
  return parts.join(' ')
}

/** An example as text to show: JSON pretty-printed, cut to `max` lines. */
export function exampleText(v: unknown, max = 60): string {
  if (v === undefined) return ''
  const t = typeof v === 'string' ? v : JSON.stringify(v, null, 2)
  const lines = t.split('\n')
  return lines.length > max ? `${lines.slice(0, max).join('\n')}\n…` : t
}

/** Operations in groups: by their first tag (in the document's tag order), else by the path's section. */
export function groupOps(ops: Operation[], tags: Spec['tags'] = []): { name: string; description: string; ops: Operation[] }[] {
  const out = new Map<string, Operation[]>()
  for (const o of ops) {
    const seg = o.path.replace(/^\/api\/(v1\/|community\/)?/, '').split('/')[0] || 'general'
    const k = o.tags[0] ?? seg
    out.set(k, [...(out.get(k) ?? []), o])
  }
  const order = tags.map((t) => t.name)
  return [...out.entries()]
    .sort(([a], [b]) => {
      const ia = order.indexOf(a)
      const ib = order.indexOf(b)
      return (ia < 0 ? 1e9 : ia) - (ib < 0 ? 1e9 : ib) || a.localeCompare(b)
    })
    .map(([name, ops]) => ({ name, description: tags.find((t) => t.name === name)?.description ?? '', ops }))
}

/** An id for an operation's section (letters, digits and dashes). */
export const opAnchor = (o: Operation) => `op-${o.method.toLowerCase()}-${o.path.replace(/[^a-zA-Z0-9]+/g, '-').replace(/^-|-$/g, '')}`
