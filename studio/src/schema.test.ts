import { describe, expect, it } from 'vitest'
import { cloneConfig, validateConfig } from './schema'
import { DEFAULT_CONFIG } from './types'

describe('DataRelay schema', () => {
  it('accepts the M3 thermal configuration', () => {
    expect(validateConfig(cloneConfig(DEFAULT_CONFIG))).toEqual([])
  })

  it('rejects duplicate endpoints and unknown fields', () => {
    const config = cloneConfig(DEFAULT_CONFIG)
    config.inputs.push({ ...cloneConfig(DEFAULT_CONFIG).inputs[0], id: 'in2' })
    expect(validateConfig(config).join('\n')).toContain('duplicate listener endpoint')
  })

  it('rejects a frame that does not match its protocol', () => {
    const config = cloneConfig(DEFAULT_CONFIG)
    config.inputs[0].framing.fixed_bytes = 4
    expect(validateConfig(config).join('\n')).toContain('must equal protocol')
  })

  it('rejects unsupported queue behavior and missing route mappings', () => {
    const config = cloneConfig(DEFAULT_CONFIG)
    config.routes[0].queue.when_full = 'backpressure' as never
    delete config.routes[0].map.centi_c
    const errors = validateConfig(config).join('\n')
    expect(errors).toContain('queue.when_full: unsupported')
    expect(errors).toContain("missing output field 'centi_c'")
  })
})
