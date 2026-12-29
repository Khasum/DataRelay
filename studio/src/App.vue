<script setup lang="ts">
import { computed, reactive, ref } from 'vue'
import { invoke } from '@tauri-apps/api/core'
import { cloneConfig, validateConfig } from './schema'
import { DEFAULT_CONFIG, INTEGER_TYPES, type Input, type Protocol, type RelayConfig, type Route } from './types'

type Tab = 'protocols' | 'inputs' | 'outputs' | 'routes'
const config = reactive<RelayConfig>(cloneConfig(DEFAULT_CONFIG))
const path = ref('../../config/thermal-demo.json')
const tab = ref<Tab>('inputs')
const status = ref('Ready. No changes yet.')
const errors = ref<string[]>([])
const busy = ref(false)
const selectedProtocol = ref(0)
const activeTitle = computed(() => ({ protocols: 'Protocols and structs', inputs: 'Input links', outputs: 'Output links', routes: 'Routes and queues' })[tab.value])
const protocolOptions = computed(() => config.protocols.map((item) => item.id))
const routeCount = computed(() => config.routes.length)

function hostScope(address: string): string {
  const host = address.trim().replace(/^\[/, '').split(']')[0].split(':')[0]
  if (host === '127.0.0.1' || host === '::1' || host === 'localhost') return 'localhost of the Engine host (PC or Orin)'
  if (host === '0.0.0.0' || host === '::') return 'all local interfaces'
  return 'specific interface or remote host'
}
function protocolFor(id: string): Protocol | undefined { return config.protocols.find((item) => item.id === id) }
function fieldsForProtocol(id: string) { return protocolFor(id)?.fields ?? [] }
function structPreview(protocol: Protocol): string {
  const lines = protocol.fields.map((field) => `  ${field.name}: ${field.type} @ byte ${field.offset}, width ${field.type.includes('32') ? 4 : field.type.includes('16') ? 2 : 1}`)
  return `struct ${protocol.id.replace(/[^a-zA-Z0-9_]/g, '_')} /* ${protocol.bytes} bytes */ {\\n${lines.join('\\n')}\\n}`
}
function mapEntry(route: Route, field: string) {
  if (!route.map[field]) route.map[field] = { field: fieldsForProtocol(route.from)[0]?.name ?? '', multiply: 1, add: 0 }
  return route.map[field]
}
function newId(prefix: string, values: Array<{ id: string }>): string { let count = values.length + 1; while (values.some((item) => item.id === `${prefix}${count}`)) count += 1; return `${prefix}${count}` }
function addInput() { config.inputs.push({ id: newId('in', config.inputs), mode: 'tcp_listen', bind: '127.0.0.1:15002', framing: { fixed_bytes: config.protocols[0]?.bytes ?? 1 }, protocol: config.protocols[0]?.id ?? '' }); status.value = 'New input added.' }
function addOutput() { config.outputs.push({ id: newId('out', config.outputs), mode: 'udp_send', target: '127.0.0.1:16002', protocol: config.protocols[0]?.id ?? '' }); status.value = 'New output added.' }
function addProtocol() { config.protocols.push({ id: newId('protocol@', config.protocols), bytes: 1, fields: [{ name: 'value', type: 'u8', offset: 0 }] }); selectedProtocol.value = config.protocols.length - 1; tab.value = 'protocols'; status.value = 'New protocol added.' }
function addRoute() { config.routes.push({ id: newId('route', config.routes), from: config.inputs[0]?.id ?? '', to: config.outputs[0]?.id ?? '', map: {}, on_overflow: 'reject_frame', queue: { mode: 'fifo', max_frames: 16, max_bytes: 4096, when_full: 'drop_newest' } }); status.value = 'New route added.' }
function removeAt<T>(items: T[], index: number, label: string) { if (items.length <= 1) { status.value = `Keep at least one ${label}.`; return } items.splice(index, 1); status.value = `Deleted ${label}.` }
function parseConfig(text: string): RelayConfig { return JSON.parse(text) as RelayConfig }

async function loadConfig() {
  busy.value = true; errors.value = []
  try {
    const text = await invoke<string>('read_config', { path: path.value })
    Object.assign(config, cloneConfig(parseConfig(text)))
    errors.value = validateConfig(config)
    status.value = errors.value.length ? 'Read with schema errors.' : 'Read and passed frontend schema.'
  } catch (error) {
    const local = localStorage.getItem('datarelay-studio-config')
    if (local && !window.__TAURI_INTERNALS__) { Object.assign(config, cloneConfig(parseConfig(local))); errors.value = validateConfig(config); status.value = 'Loaded browser draft.' }
    else { status.value = `Read failed: ${String(error)}`; errors.value = [status.value] }
  } finally { busy.value = false }
}
async function checkConfig() {
  errors.value = validateConfig(config)
  if (errors.value.length) { status.value = `Check failed with ${errors.value.length} error(s).`; return }
  busy.value = true
  try { status.value = await invoke<string>('check_config', { path: path.value }) }
  catch (error) { status.value = window.__TAURI_INTERNALS__ ? `Engine check failed: ${String(error)}` : 'Frontend schema passed; browser preview has no Engine.' }
  finally { busy.value = false }
}
async function saveConfig() {
  errors.value = validateConfig(config)
  if (errors.value.length) { status.value = `Save blocked with ${errors.value.length} error(s).`; return }
  busy.value = true
  const json = JSON.stringify(config, null, 2)
  try { await invoke('save_config', { path: path.value, json }); status.value = 'Validated by Engine schema and saved.' }
  catch (error) { if (!window.__TAURI_INTERNALS__) { localStorage.setItem('datarelay-studio-config', json); status.value = 'Saved browser draft.' } else status.value = `Save failed: ${String(error)}` }
  finally { busy.value = false }
}
function inputProtocolChanged(input: Input) { const p = protocolFor(input.protocol); if (p) input.framing.fixed_bytes = p.bytes }
function outputProtocolChanged() {}
function showError(pathPart: string) { return errors.value.filter((item) => item.startsWith(pathPart)).join(' | ') }
</script>

<template>
  <main class="shell">
    <header class="topbar"><div><p class="eyebrow">DATARELAY / M5</p><h1>Studio</h1><p class="subtitle">Auditable link configuration editor</p></div><div class="header-meta"><span class="pill">Schema v1</span><span class="pill">Tauri 2 · Vue 3 · TypeScript</span></div></header>
    <section class="toolbar panel"><label class="path-label">Config file path<input v-model="path" aria-label="Config file path" /></label><div class="actions"><button :disabled="busy" @click="loadConfig">Read</button><button class="secondary" :disabled="busy" @click="checkConfig">check-config</button><button class="primary" :disabled="busy" @click="saveConfig">Save (validate first)</button></div><p class="status" :class="{ danger: errors.length }">{{ status }}</p></section>
    <section v-if="errors.length" class="errors panel" role="alert"><strong>Schema errors</strong><ul><li v-for="error in errors" :key="error">{{ error }}</li></ul></section>
    <section class="summary-grid"><div class="summary panel"><span>Project</span><strong>{{ config.project_id }}</strong><small>revision {{ config.revision }}</small></div><div class="summary panel"><span>Protocols</span><strong>{{ config.protocols.length }}</strong><small>integer field formats</small></div><div class="summary panel"><span>Links</span><strong>{{ config.inputs.length }} → {{ config.outputs.length }}</strong><small>{{ routeCount }} routes</small></div><div class="summary panel"><span>Migration</span><strong>M3 compatible</strong><small>No unknown M4 fields</small></div></section>
    <section class="workspace panel">
      <nav class="tabs" aria-label="Config categories"><button v-for="item in ([['inputs','Inputs'],['outputs','Outputs'],['protocols','Protocols'],['routes','Routes']] as [Tab,string][])" :key="item[0]" :class="{ active: tab === item[0] }" @click="tab = item[0]">{{ item[1] }}</button></nav>
      <div class="section-heading"><div><p class="eyebrow">Editor</p><h2>{{ activeTitle }}</h2></div><div class="actions"><button v-if="tab === 'inputs'" @click="addInput">Add input</button><button v-if="tab === 'outputs'" @click="addOutput">Add output</button><button v-if="tab === 'protocols'" @click="addProtocol">Add protocol</button><button v-if="tab === 'routes'" @click="addRoute">Add route</button></div></div>
      <div v-if="tab === 'inputs'" class="cards"><article v-for="(input, index) in config.inputs" :key="input.id" class="item-card"><div class="card-title"><input v-model="input.id" class="id-input" aria-label="Input ID" /><button class="icon-button" @click="removeAt(config.inputs, index, 'input')">Delete</button></div><div class="form-grid"><label>Protocol<select v-model="input.protocol" @change="inputProtocolChanged(input)"><option v-for="item in protocolOptions" :key="item">{{ item }}</option></select></label><label>Mode<select v-model="input.mode"><option value="tcp_listen">tcp_listen</option><option value="udp_listen">udp_listen</option></select></label><label class="wide">Listen IP:port<input v-model="input.bind" /><small>{{ hostScope(input.bind) }}</small></label><label>Fixed frame bytes<input v-model.number="input.framing.fixed_bytes" type="number" min="1" /><small>{{ showError(`inputs[${index}].framing`) }}</small></label></div><p class="scope-note">Scope: {{ hostScope(input.bind) }}. 127.0.0.1 is interpreted by the host running Engine, so PC and Orin localhost are separate.</p></article></div>
      <div v-else-if="tab === 'outputs'" class="cards"><article v-for="(output, index) in config.outputs" :key="output.id" class="item-card"><div class="card-title"><input v-model="output.id" class="id-input" aria-label="Output ID" /><button class="icon-button" @click="removeAt(config.outputs, index, 'output')">Delete</button></div><div class="form-grid"><label>Protocol<select v-model="output.protocol" @change="outputProtocolChanged"><option v-for="item in protocolOptions" :key="item">{{ item }}</option></select></label><label>Mode<select v-model="output.mode"><option value="udp_send">udp_send</option></select></label><label class="wide">Target IP:port<input v-model="output.target" /><small>{{ hostScope(output.target) }}</small></label></div><p class="scope-note">Scope: {{ hostScope(output.target) }}. Use a reachable address for cross-host deployment.</p></article></div>
      <div v-else-if="tab === 'protocols'" class="protocol-layout"><div class="protocol-list"><button v-for="(protocol, index) in config.protocols" :key="protocol.id" :class="{ selected: selectedProtocol === index }" @click="selectedProtocol = index">{{ protocol.id }}<small>{{ protocol.bytes }} bytes</small></button></div><article v-if="config.protocols[selectedProtocol]" class="item-card protocol-editor"><div class="card-title"><input v-model="config.protocols[selectedProtocol].id" class="id-input" /><button class="icon-button" @click="removeAt(config.protocols, selectedProtocol, 'protocol')">Delete</button></div><label>Frame length (bytes)<input v-model.number="config.protocols[selectedProtocol].bytes" type="number" min="1" /></label><h3>Fields</h3><div v-for="(field, fieldIndex) in config.protocols[selectedProtocol].fields" :key="fieldIndex" class="field-row"><input v-model="field.name" placeholder="field name" /><select v-model="field.type"><option v-for="type in INTEGER_TYPES" :key="type">{{ type }}</option></select><input v-model.number="field.offset" type="number" min="0" placeholder="offset" /><button class="icon-button" @click="config.protocols[selectedProtocol].fields.splice(fieldIndex, 1)">×</button></div><button class="secondary" @click="config.protocols[selectedProtocol].fields.push({ name: `field${config.protocols[selectedProtocol].fields.length + 1}`, type: 'u8', offset: 0 })">Add field</button><pre class="preview">{{ structPreview(config.protocols[selectedProtocol]) }}</pre></article></div>
      <div v-else class="cards"><article v-for="(route, index) in config.routes" :key="route.id" class="item-card"><div class="card-title"><input v-model="route.id" class="id-input" /><button class="icon-button" @click="removeAt(config.routes, index, 'route')">Delete</button></div><div class="form-grid"><label>Input<select v-model="route.from"><option v-for="item in config.inputs" :key="item.id">{{ item.id }}</option></select></label><label>Output<select v-model="route.to"><option v-for="item in config.outputs" :key="item.id">{{ item.id }}</option></select></label><label>Queue strategy<select v-model="route.queue.mode"><option value="fifo">fifo</option><option value="latest-only">latest-only</option></select></label><label>Full queue<select v-model="route.queue.when_full"><option value="drop_newest">drop_newest</option></select></label><label>Max frames<input v-model.number="route.queue.max_frames" type="number" min="1" /></label><label>Max bytes<input v-model.number="route.queue.max_bytes" type="number" min="1" /></label></div><h3>Output field mapping</h3><div v-for="field in fieldsForProtocol(config.outputs.find((item) => item.id === route.to)?.protocol ?? '')" :key="field.name" class="mapping-row"><code>{{ field.name }}</code><select v-model="mapEntry(route, field.name).field"><option v-for="source in fieldsForProtocol(config.inputs.find((item) => item.id === route.from)?.protocol ?? '')" :key="source.name">{{ source.name }}</option></select><label>* <input v-model.number="mapEntry(route, field.name).multiply" type="number" /></label><label>+ <input v-model.number="mapEntry(route, field.name).add" type="number" /></label></div></article></div>
    </section>
    <footer><p><strong>Format</strong> Protocol fields use only Engine integer formats. Queue modes are fifo/latest-only with drop_newest, and overflow is reject_frame.</p><p><strong>Migration</strong> Studio writes M3 schema_version=1 only. M4 fields are not guessed or serialized. Existing M3 JSON can be read directly and future fields need an explicit migration.</p></footer>
  </main>
</template>

