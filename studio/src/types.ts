export type ProtocolType = 'u8' | 'i8' | 'u16le' | 'u16be' | 'i16le' | 'i16be' | 'u32le' | 'u32be' | 'i32le' | 'i32be'

export interface Field {
  name: string
  type: ProtocolType
  offset: number
}

export interface Protocol {
  id: string
  bytes: number
  fields: Field[]
}

export interface Framing {
  fixed_bytes: number
}

export interface Input {
  id: string
  mode: 'tcp_listen' | 'udp_listen'
  bind: string
  framing: Framing
  protocol: string
  enabled?: boolean
  fragmentation?: 'none' | 'disabled'
}

export interface Output {
  id: string
  mode: 'udp_send'
  target: string
  protocol: string
  enabled?: boolean
}

export interface Mapping {
  field: string
  multiply?: number
  add?: number
}

export interface Queue {
  mode: 'fifo' | 'latest-only'
  max_frames: number
  max_bytes: number
  when_full: 'drop_newest'
}

export interface Route {
  id: string
  from: string
  to: string
  map: Record<string, Mapping>
  on_overflow: 'reject_frame'
  queue: Queue
  enabled?: boolean
}

export interface RelayConfig {
  schema_version: 1
  project_id: string
  revision: number
  protocols: Protocol[]
  inputs: Input[]
  outputs: Output[]
  routes: Route[]
}

export const INTEGER_TYPES: ProtocolType[] = ['u8', 'i8', 'u16le', 'u16be', 'i16le', 'i16be', 'u32le', 'u32be', 'i32le', 'i32be']

export const DEFAULT_CONFIG: RelayConfig = {
  schema_version: 1,
  project_id: 'thermal-demo',
  revision: 1,
  protocols: [
    { id: 'temp-a@1', bytes: 3, fields: [{ name: 'id', type: 'u8', offset: 0 }, { name: 'deci_c', type: 'i16be', offset: 1 }] },
    { id: 'meter-x@1', bytes: 4, fields: [{ name: 'sensor', type: 'u16le', offset: 0 }, { name: 'centi_c', type: 'i16le', offset: 2 }] },
  ],
  inputs: [{ id: 'in1', mode: 'tcp_listen', bind: '127.0.0.1:15001', framing: { fixed_bytes: 3 }, protocol: 'temp-a@1' }],
  outputs: [{ id: 'out1', mode: 'udp_send', target: '127.0.0.1:16001', protocol: 'meter-x@1' }],
  routes: [{ id: 'r1', from: 'in1', to: 'out1', map: { sensor: { field: 'id' }, centi_c: { field: 'deci_c', multiply: 10 } }, on_overflow: 'reject_frame', queue: { mode: 'fifo', max_frames: 16, max_bytes: 4096, when_full: 'drop_newest' } }],
}
