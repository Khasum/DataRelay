import type { Input, Output, Protocol, RelayConfig, Route } from './types'
import { INTEGER_TYPES } from './types'

type JsonObject = Record<string, unknown>

const ROOT_KEYS = ['schema_version', 'project_id', 'revision', 'protocols', 'inputs', 'outputs', 'routes'] as const
const PROTOCOL_KEYS = ['id', 'bytes', 'fields'] as const
const FIELD_KEYS = ['name', 'type', 'offset'] as const
const INPUT_KEYS = ['id', 'mode', 'bind', 'framing', 'protocol', 'enabled', 'fragmentation'] as const
const OUTPUT_KEYS = ['id', 'mode', 'target', 'protocol', 'enabled'] as const
const ROUTE_KEYS = ['id', 'from', 'to', 'map', 'on_overflow', 'queue', 'enabled'] as const
const QUEUE_KEYS = ['mode', 'max_frames', 'max_bytes', 'when_full'] as const
const MAPPING_KEYS = ['field', 'multiply', 'add'] as const

function isObject(value: unknown): value is JsonObject {
  return typeof value === 'object' && value !== null && !Array.isArray(value)
}

function unknownFields(value: JsonObject, allowed: readonly string[], path: string, errors: string[]) {
  for (const key of Object.keys(value)) if (!allowed.includes(key)) errors.push(`${path}.${key}: unknown field`)
}

function requiredString(value: JsonObject, key: string, path: string, errors: string[]) {
  if (typeof value[key] !== 'string' || !value[key].trim()) errors.push(`${path}.${key}: must be a non-empty string`)
}

function requiredInteger(value: JsonObject, key: string, path: string, errors: string[], minimum: number) {
  if (typeof value[key] !== 'number' || !Number.isInteger(value[key]) || value[key] < minimum) errors.push(`${path}.${key}: must be an integer >= ${minimum}`)
}

function optionalBoolean(value: JsonObject, key: string, path: string, errors: string[]) {
  if (key in value && typeof value[key] !== 'boolean') errors.push(`${path}.${key}: must be boolean`)
}

function structuralErrors(value: unknown): string[] {
  const errors: string[] = []
  if (!isObject(value)) return ['config: must be an object']
  unknownFields(value, ROOT_KEYS, 'config', errors)
  for (const key of ROOT_KEYS) if (!(key in value)) errors.push(`config.${key}: is required`)
  if (value.schema_version !== 1) errors.push('schema_version: unsupported value, expected 1')
  requiredString(value, 'project_id', 'config', errors)
  requiredInteger(value, 'revision', 'config', errors, 0)
  for (const collection of ['protocols', 'inputs', 'outputs', 'routes'] as const) {
    if (!Array.isArray(value[collection])) { errors.push(`${collection}: must be an array`); continue }
    value[collection].forEach((item, index) => {
      const path = `${collection}[${index}]`
      if (!isObject(item)) { errors.push(`${path}: must be an object`); return }
      if (collection === 'protocols') {
        unknownFields(item, PROTOCOL_KEYS, path, errors)
        requiredString(item, 'id', path, errors)
        requiredInteger(item, 'bytes', path, errors, 1)
        if (!Array.isArray(item.fields)) { errors.push(`${path}.fields: must be an array`); return }
        item.fields.forEach((field, fieldIndex) => {
          const fieldPath = `${path}.fields[${fieldIndex}]`
          if (!isObject(field)) { errors.push(`${fieldPath}: must be an object`); return }
          unknownFields(field, FIELD_KEYS, fieldPath, errors)
          requiredString(field, 'name', fieldPath, errors)
          requiredString(field, 'type', fieldPath, errors)
          requiredInteger(field, 'offset', fieldPath, errors, 0)
        })
      } else if (collection === 'inputs') {
        validateEndpointShape(item, path, INPUT_KEYS, 'bind', errors)
        if (!isObject(item.framing)) errors.push(`${path}.framing: must be an object`)
        else {
          unknownFields(item.framing, ['fixed_bytes'], `${path}.framing`, errors)
          requiredInteger(item.framing, 'fixed_bytes', `${path}.framing`, errors, 0)
        }
        if ('fragmentation' in item && item.fragmentation !== 'none' && item.fragmentation !== 'disabled') errors.push(`${path}.fragmentation: unsupported value`)
      } else if (collection === 'outputs') {
        validateEndpointShape(item, path, OUTPUT_KEYS, 'target', errors)
      } else {
        unknownFields(item, ROUTE_KEYS, path, errors)
        for (const key of ['id', 'from', 'to', 'on_overflow'] as const) requiredString(item, key, path, errors)
        if (!isObject(item.map)) errors.push(`${path}.map: must be an object`)
        else for (const [name, mapping] of Object.entries(item.map)) {
          const mappingPath = `${path}.map.${name}`
          if (!isObject(mapping)) { errors.push(`${mappingPath}: must be an object`); continue }
          unknownFields(mapping, MAPPING_KEYS, mappingPath, errors)
          requiredString(mapping, 'field', mappingPath, errors)
          for (const key of ['multiply', 'add'] as const) if (key in mapping && (typeof mapping[key] !== 'number' || !Number.isInteger(mapping[key]))) errors.push(`${mappingPath}.${key}: must be an integer`)
        }
        if (!isObject(item.queue)) errors.push(`${path}.queue: must be an object`)
        else {
          unknownFields(item.queue, QUEUE_KEYS, `${path}.queue`, errors)
          requiredString(item.queue, 'mode', `${path}.queue`, errors)
          requiredInteger(item.queue, 'max_frames', `${path}.queue`, errors, 1)
          requiredInteger(item.queue, 'max_bytes', `${path}.queue`, errors, 1)
          requiredString(item.queue, 'when_full', `${path}.queue`, errors)
        }
      }
    })
  }
  return errors
}

function validateEndpointShape(value: JsonObject, path: string, allowed: readonly string[], addressKey: 'bind' | 'target', errors: string[]) {
  unknownFields(value, allowed, path, errors)
  for (const key of ['id', 'mode', addressKey, 'protocol']) requiredString(value, key, path, errors)
  optionalBoolean(value, 'enabled', path, errors)
}

function socketError(path: string, value: string): string | undefined {
  const match = /^(?:(\d{1,3}(?:\.\d{1,3}){3})|\[([0-9a-fA-F:]+)\]):(\d+)$/.exec(value.trim())
  if (!match) return `${path}: invalid socket address`
  if (match[1] && match[1].split('.').some((octet) => Number(octet) > 255)) return `${path}: invalid socket address`
  const port = Number(match[3])
  if (port < 1 || port > 65535) return `${path}: port must be 1..65535`
  return undefined
}

function idCheck(raw: string, key: string, path: string, ids: Set<string>, errors: string[]) {
  if (!raw.trim()) errors.push(`${path}: must not be empty`)
  if (ids.has(key)) errors.push(`${path}: duplicate '${raw}'`)
  ids.add(key)
}

function validateProtocol(protocol: Protocol, index: number, ids: Set<string>, errors: string[]) {
  const path = `protocols[${index}]`
  idCheck(protocol.id, `protocol:${protocol.id}`, `${path}.id`, ids, errors)
  if (!Number.isInteger(protocol.bytes) || protocol.bytes <= 0) errors.push(`${path}.bytes: must be > 0`)
  const fields = new Set<string>()
  const ranges: Array<[number, number, string]> = []
  for (const [fieldIndex, field] of protocol.fields.entries()) {
    const fp = `${path}.fields[${fieldIndex}]`
    if (!field.name.trim()) errors.push(`${fp}.name: must not be empty`)
    if (fields.has(field.name)) errors.push(`${fp}.name: duplicate '${field.name}'`)
    fields.add(field.name)
    const width = INTEGER_TYPES.includes(field.type) ? (field.type.length <= 2 ? 1 : field.type.startsWith('u32') || field.type.startsWith('i32') ? 4 : 2) : 0
    if (!width) errors.push(`${fp}.type: unsupported type '${field.type}'`)
    if (!Number.isInteger(field.offset) || field.offset < 0 || field.offset + width > protocol.bytes) errors.push(`${fp}.offset: range exceeds protocol bytes`)
    for (const [start, end, name] of ranges) if (field.offset < end && start < field.offset + width) errors.push(`${fp}: overlaps field '${name}'`)
    ranges.push([field.offset, field.offset + width, field.name])
  }
}

function validateInput(input: Input, index: number, config: RelayConfig, ids: Set<string>, errors: string[]) {
  const path = `inputs[${index}]`
  idCheck(input.id, `input:${input.id}`, `${path}.id`, ids, errors)
  if (!['tcp_listen', 'udp_listen'].includes(input.mode)) errors.push(`${path}.mode: unsupported '${input.mode}'`)
  if (!Number.isInteger(input.framing.fixed_bytes) || input.framing.fixed_bytes <= 0) errors.push(`${path}.framing.fixed_bytes: must be > 0`)
  const socket = socketError(`${path}.bind`, input.bind)
  if (socket) errors.push(socket)
  if (input.mode === 'udp_listen' && input.framing.fixed_bytes > 65507) errors.push(`${path}.framing.fixed_bytes: exceeds UDP datagram payload limit 65507 bytes`)
  const protocol = config.protocols.find((item) => item.id === input.protocol)
  if (!protocol) errors.push(`${path}.protocol: unknown reference '${input.protocol}'`)
  else if (input.framing.fixed_bytes !== protocol.bytes) errors.push(`${path}.framing.fixed_bytes: must equal protocol '${protocol.id}' bytes ${protocol.bytes}`)
  if (input.fragmentation && !['none', 'disabled'].includes(input.fragmentation)) errors.push(`${path}.fragmentation: unsupported value`)
}

function validateOutput(output: Output, index: number, config: RelayConfig, ids: Set<string>, errors: string[]) {
  const path = `outputs[${index}]`
  idCheck(output.id, `output:${output.id}`, `${path}.id`, ids, errors)
  if (output.mode !== 'udp_send') errors.push(`${path}.mode: unsupported '${output.mode}'`)
  const socket = socketError(`${path}.target`, output.target)
  if (socket) errors.push(socket)
  if (!config.protocols.some((item) => item.id === output.protocol)) errors.push(`${path}.protocol: unknown reference '${output.protocol}'`)
}

function validateRoute(route: Route, index: number, config: RelayConfig, ids: Set<string>, errors: string[]) {
  const path = `routes[${index}]`
  idCheck(route.id, `route:${route.id}`, `${path}.id`, ids, errors)
  const input = config.inputs.find((item) => item.id === route.from)
  const output = config.outputs.find((item) => item.id === route.to)
  if (!input) errors.push(`${path}.from: unknown input '${route.from}'`)
  if (!output) errors.push(`${path}.to: unknown output '${route.to}'`)
  if (route.on_overflow !== 'reject_frame') errors.push(`${path}.on_overflow: unsupported '${route.on_overflow}'`)
  if (!['fifo', 'latest-only'].includes(route.queue.mode)) errors.push(`${path}.queue.mode: unsupported '${route.queue.mode}'`)
  if (route.queue.when_full !== 'drop_newest') errors.push(`${path}.queue.when_full: unsupported '${route.queue.when_full}'`)
  if (!Number.isInteger(route.queue.max_frames) || route.queue.max_frames <= 0) errors.push(`${path}.queue.max_frames: must be > 0`)
  if (!Number.isInteger(route.queue.max_bytes) || route.queue.max_bytes <= 0) errors.push(`${path}.queue.max_bytes: must be > 0`)
  const inputProtocol = input && config.protocols.find((item) => item.id === input.protocol)
  const outputProtocol = output && config.protocols.find((item) => item.id === output.protocol)
  if (!inputProtocol || !outputProtocol) return
  const inputNames = new Set(inputProtocol.fields.map((field) => field.name))
  for (const [name, mapping] of Object.entries(route.map)) {
    if (!outputProtocol.fields.some((field) => field.name === name)) errors.push(`${path}.map.${name}: output field does not exist`)
    if (!inputNames.has(mapping.field)) errors.push(`${path}.map.${name}.field: input field does not exist`)
  }
  for (const field of outputProtocol.fields) if (!route.map[field.name]) errors.push(`${path}.map: missing output field '${field.name}'`)
}

export function validateConfig(input: unknown): string[] {
  const structural = structuralErrors(input)
  if (structural.length) return structural
  const config = input as RelayConfig
  const errors: string[] = []
  if (config.schema_version !== 1) errors.push(`schema_version: unsupported ${config.schema_version}, expected 1`)
  if (!config.project_id.trim()) errors.push('project_id: must not be empty')
  if (!Number.isInteger(config.revision) || config.revision < 0) errors.push('revision: must be a non-negative integer')
  const ids = new Set<string>()
  config.protocols.forEach((item, index) => validateProtocol(item, index, ids, errors))
  const endpoints = new Set<string>()
  config.inputs.forEach((item, index) => { validateInput(item, index, config, ids, errors); const endpoint = `${item.mode}:${item.bind}`; if (endpoints.has(endpoint)) errors.push(`inputs[${index}].bind: duplicate listener endpoint '${endpoint}'`); endpoints.add(endpoint) })
  config.outputs.forEach((item, index) => validateOutput(item, index, config, ids, errors))
  config.routes.forEach((item, index) => validateRoute(item, index, config, ids, errors))
  if (!config.inputs.length) errors.push('inputs: at least one input is required')
  if (!config.outputs.length) errors.push('outputs: at least one output is required')
  if (!config.routes.length) errors.push('routes: at least one route is required')
  return errors
}

export function cloneConfig(config: RelayConfig): RelayConfig {
  return JSON.parse(JSON.stringify(config)) as RelayConfig
}
