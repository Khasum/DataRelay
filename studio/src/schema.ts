import type { Input, Output, Protocol, RelayConfig, Route } from './types'
import { INTEGER_TYPES } from './types'

function socketError(path: string, value: string): string | undefined {
  const match = /^(?:[\w.-]+|\[[0-9a-fA-F:]+\]):(\d+)$/.exec(value.trim())
  if (!match) return `${path}: invalid socket address`
  const port = Number(match[1])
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

export function validateConfig(config: RelayConfig): string[] {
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
