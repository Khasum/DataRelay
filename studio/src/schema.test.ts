import { describe, expect, it } from 'vitest'
import { cloneConfig, validateConfig } from './schema'
import { DEFAULT_CONFIG } from './types'
import parity from '../../config/validation-parity.json'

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

  it('keeps the shared Rust/TypeScript acceptance fixtures in parity', () => {
    for (const fixture of parity.cases) {
      const errors = validateConfig(fixture.config)
      expect(errors.length > 0, fixture.name).toBe(!fixture.valid)
    }
  })

  it('rejects hostnames and out-of-range socket ports', () => {
    for (const fixtureName of ['localhost_address_rejected', 'dns_address_rejected', 'port_zero_rejected', 'port_too_large_rejected']) {
      const fixture = parity.cases.find((item) => item.name === fixtureName)
      expect(fixture, fixtureName).toBeDefined()
      expect(validateConfig(fixture!.config).length, fixtureName).toBeGreaterThan(0)
    }
  })

  it('rejects M4 adapter and localhost scope fields until an explicit migration', () => {
    const adapter = cloneConfig(DEFAULT_CONFIG)
    ;(adapter.inputs[0] as unknown as Record<string, unknown>).adapter = 'generic'
    expect(validateConfig(adapter)).toContain('inputs[0].adapter: unknown field')
    const scope = cloneConfig(DEFAULT_CONFIG)
    ;(scope.inputs[0] as unknown as Record<string, unknown>).localhost_scope = 'pc'
    expect(validateConfig(scope)).toContain('inputs[0].localhost_scope: unknown field')
  })
})
