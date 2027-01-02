<template>
  <WizardLayout :title="'独立诊断 · HDMI 5.0 · ' + point.label" :current-step="2" :total-steps="2" :show-progress="false"
    :can-proceed="!!path || ready" :next-text="path ? '完成并断开手机' : busy ? '测量中…' : '录音并开始扫频'"
    @back="back" @next="path ? router.push('/') : start()">
    <div class="sweep">
      <p class="output-context">{{ device || '—' }} · AC-3</p>
      <div class="mode-switch" role="group" aria-label="5.0 测量模式">
        <button
          type="button"
          :aria-pressed="mode === 'quick'"
          aria-label="快速，仅录制 1 号点位"
          :disabled="busy"
          @click="setMode('quick')"
        >
          <span class="mode-name">快速</span>
          <span class="mode-detail">仅 1 号点位</span>
        </button>
        <button
          type="button"
          :aria-pressed="mode === 'precise'"
          aria-label="精准，录制全部 5 个点位"
          :disabled="busy"
          @click="setMode('precise')"
        >
          <span class="mode-name">精准</span>
          <span class="mode-detail">5 个点位</span>
        </button>
      </div>
      <div v-if="mode === 'precise'" class="positions" role="group" aria-label="精准模式测量位置">
        <button
          v-for="(item, i) in availablePositions"
          :key="item.id"
          type="button"
          :aria-pressed="index === i"
          :aria-label="`${item.label}${completed.includes(item.id) ? '，已保存' : ''}`"
          :class="{ completed: completed.includes(item.id) }"
          :disabled="busy || !supported || !connected"
          @click="selectPoint(i)"
        >
          <span>{{ item.label }}</span>
          <span v-if="completed.includes(item.id)" class="position-state">已保存</span>
        </button>
      </div>
      <div class="sweep-guidance">
        <p>
          {{ placement }} 保持网页在前台。
          {{ mode === 'quick' ? '快速模式只录制 1 号点位，约 32 秒。' : '每点约 32 秒，录音单独保存，不会自动播放下一点。' }}
        </p>
        <p>本页只测量并保存手机原始录音，不会自动生成房间校正方案。</p>
        <p>静音 2 秒 → 左前 → 右前 → 中置 → 左环绕 → 右环绕。每路 5 秒，间隔 1 秒，LFE 保持静音。</p>
      </div>
      <AudioWaveform title="手机麦克风" compact />
      <label v-if="!path" class="safety-check">
        <input v-model="confirmed" type="checkbox" :disabled="busy || !connected || !supported">
        <span class="safety-copy">
          <strong>已调低音量，转码器设为 5.1，前置音箱已选转码器输入。</strong>
          <span>切换格式可能出现爆音，异常时立即静音。</span>
        </span>
      </label>
      <strong role="status">{{ phase }}</strong>
      <button v-if="path && nextPoint && connected" type="button" class="btn btn-secondary" @click="selectPoint(index + 1)">
        保持配对，准备{{ nextPoint.label }}
      </button>
      <code v-if="path">{{ path }}</code>
      <p v-if="error" class="error" role="alert">{{ error }}</p>
    </div>
  </WizardLayout>
</template>

<script setup lang="ts">
import { useLocalControl } from '../services/localControl'
import { computed, onMounted, onUnmounted, ref, watch } from 'vue'
import { onBeforeRouteLeave, useRoute, useRouter } from 'vue-router'
import { invoke } from '@tauri-apps/api/core'
import AudioWaveform from '../components/AudioWaveform.vue'
import WizardLayout from '../components/WizardLayout.vue'
import type { SpeakerChannelId } from '../models/speakerLayouts'
import { armEncodedReceiverTest, getEncodedAudioCapabilities, runEncodedAudioSelfTest, runEncodedReceiverTest } from '../services/backend'
import { measurementPeer } from '../services/webrtc'
import { useSpeakerScene } from '../stores/speakerScene'

const router = useRouter()
const route = useRoute()
const device = String(route.query.hdmi || '')
const connected = ref(false)
const confirmed = ref(false)
const supported = ref(false)
const busy = ref(false)
const path = ref('')
type MeasurementMode = 'quick' | 'precise'
const offsets: [number, number, number][] = [[0,0,0], [0,20,0], [0,-20,0], [-20,0,0], [20,0,0]]
const positions = [
  { id: 'center', label: '主听音位' },
  { id: 'front', label: '前方 20 cm' },
  { id: 'back', label: '后方 20 cm' },
  { id: 'left', label: '左侧 20 cm' },
  { id: 'right', label: '右侧 20 cm' },
]
const requestedIndex = positions.findIndex(p => p.id === route.query.position)
const mode = ref<MeasurementMode>(
  route.query.mode === 'precise' || requestedIndex > 0 ? 'precise' : 'quick',
)
const availablePositions = computed(() => mode.value === 'quick' ? positions.slice(0, 1) : positions)
const index = ref(mode.value === 'quick' ? 0 : Math.max(0, requestedIndex))
const completed = ref<string[]>([])
const point = computed(() => availablePositions.value[index.value] ?? positions[0])
const nextPoint = computed(() => mode.value === 'precise' ? availablePositions.value[index.value + 1] : undefined)
const modeLabel = computed(() => mode.value === 'quick' ? '快速' : '精准')
const placement = computed(() => index.value === 0 ? '手机固定在主听音位，麦克风与耳朵同高。' :
  '以原始耳位为中心，面向电视，手机放在' + point.value.label + '，高度和朝向不变。')
function selectPoint(i: number) {
  if (busy.value || !connected.value || !supported.value || !availablePositions.value[i]) return
  index.value = i
  confirmed.value = false
  path.value = ''
  error.value = ''
  phase.value = '等待音量确认'
}
const phase = ref('正在检查 HDMI 和 AC-3 编码器')
const error = ref('')
function setMode(next: MeasurementMode) {
  if (busy.value || mode.value === next) return
  const keepSavedCenter = index.value === 0 && !!path.value
  mode.value = next
  index.value = 0
  confirmed.value = false
  if (!keepSavedCenter) path.value = ''
  if (supported.value && !keepSavedCenter) {
    error.value = ''
    phase.value = '等待音量确认'
  }
}
const prepared = computed(() => connected.value && supported.value && !busy.value && !path.value)
const ready = computed(() => prepared.value && confirmed.value)
const activeSweepChannel = ref<SpeakerChannelId | null>(null)
let sweepStartedAt = 0
let sweepTimer: number | null = null
// Mirrors build_five_speaker_sweep: 2 s lead, then 5 s sweeps at 6 s spacing.
const sweepRouteDurationMs = 5000
const sweepSchedule: Array<{ startMs: number; channel: SpeakerChannelId }> = [
  { startMs: 2000, channel: 'front-left' },
  { startMs: 8000, channel: 'front-right' },
  { startMs: 14000, channel: 'center' },
  { startMs: 20000, channel: 'surround-left' },
  { startMs: 26000, channel: 'surround-right' },
]
const wait = (ms: number) => new Promise<void>(resolve => setTimeout(resolve, ms))
function updateSweepChannel() {
  const elapsed = performance.now() - sweepStartedAt
  activeSweepChannel.value = sweepSchedule.find(
    item => elapsed >= item.startMs && elapsed < item.startMs + sweepRouteDurationMs,
  )?.channel ?? null
}
function startSweepScene() {
  stopSweepScene()
  sweepStartedAt = performance.now()
  updateSweepChannel()
  sweepTimer = window.setInterval(updateSweepChannel, 100)
}
function stopSweepScene() {
  if (sweepTimer !== null) {
    window.clearInterval(sweepTimer)
    sweepTimer = null
  }
  activeSweepChannel.value = null
}
useSpeakerScene(() => ({
  layout: '5.0',
  measurementMarkers: availablePositions.value.map(item => {
    const i = positions.findIndex(position => position.id === item.id)
    const isCurrent = index.value === i && !path.value
    return {
      ...item,
      index: i + 1,
      offsetCm: offsets[i],
      status: isCurrent ? 'current' as const
        : completed.value.includes(item.id) ? 'complete' as const
          : index.value === i ? 'current' as const : 'pending' as const,
    }
  }),
  activeChannels: activeSweepChannel.value ? [activeSweepChannel.value] : [],
}))
const back = () => router.push(path.value ? '/' : { path: '/connect', query: { hdmi: device } })
const disposeStatus = measurementPeer.onStatus(status => {
  connected.value = status.connected && status.microphoneReady
  if (!connected.value) {
    confirmed.value = false
    error.value = '手机麦克风已断开，请返回上一步重新配对。'
  }
})
const disposeAction = measurementPeer.onRemoteAction(action => {
  if (action === 'primary' && ready.value) void start()
  if (action === 'next' && path.value && nextPoint.value) selectPoint(index.value + 1)
})
watch([phase, ready, busy, error, point, path, mode, nextPoint], () => {
  measurementPeer.publishWorkflow({
    stage: 'measurement', eyebrow: 'HDMI 5.0 · ' + modeLabel.value + ' · ' + point.value.label, title: phase.value,
    instruction: error.value || (path.value
      ? nextPoint.value ? '录音已保存。可继续下一点或在电脑上结束。' : '录音已保存。可在电脑上结束。'
      : placement.value + (busy.value || ready.value ? ' 保持安静。' : ' 检查前置输入和转码器 5.1 模式，在电脑上确认音量。')),
    busy: busy.value, levelMode: 'inactive',
    actions: ready.value ? [{ id: 'primary', label: '开始录音和扫频', enabled: true }] :
      path.value && nextPoint.value ? [{ id: 'next', label: '准备' + nextPoint.value.label, enabled: true }] : [],
  })
}, { immediate: true })

onMounted(async () => {
  try {
    if (!device || !(await getEncodedAudioCapabilities(device)).supports_ac3_transport) {
      throw new Error('请返回首页选择支持 AC-3 的 HDMI 输出。')
    }
    await runEncodedAudioSelfTest('ac3')
    supported.value = true
    phase.value = '等待音量确认'
  } catch (e) {
    phase.value = '输出未就绪'
    error.value = String(e)
  }
})

async function start(once = false) {
  if (!prepared.value || (!once && !confirmed.value)) return
  busy.value = true
  error.value = ''
  const id = Date.now()
  let recording = false
  let rate = 0
  let count = 0
  let sequence: number | undefined
  let invalid = false
  let peak = 0
  const chunks: Float32Array[] = []
  const unsubscribe = measurementPeer.onAudio(frame => {
    if (!recording || invalid) return
    rate ||= frame.sampleRate
    if (frame.sampleRate !== rate || rate < 32000 || rate > 96000 ||
        (sequence !== undefined && frame.sequence !== ((sequence + 1) >>> 0)) ||
        count + frame.samples.length > rate * 65) {
      invalid = true
      return
    }
    sequence = frame.sequence
    for (const sample of frame.samples) peak = Math.max(peak, Math.abs(sample))
    count += frame.samples.length
    chunks.push(frame.samples)
  })
  try {
    phase.value = '等待手机音频'
    const arm = await armEncodedReceiverTest(device, 'ac3', true)
    if (!connected.value) throw new Error('手机已断开')
    measurementPeer.send({ type: 'start-measurement', captureId: id })
    recording = true
    for (let i = 0; i < 40 && (!rate || count < rate * 0.6); i++) await wait(100)
    if (invalid || !connected.value || !rate || count < rate * 0.6 || !(peak > 0)) {
      throw new Error('手机音频未就绪，未播放扫频。请检查麦克风权限与网络。')
    }
    phase.value = '正在录音和扫频，请保持安静'
    startSweepScene()
    const report = await runEncodedReceiverTest(arm.token, true)
    stopSweepScene()
    await wait(600)
    await measurementPeer.stopMeasurement(id, 8000)
    recording = false
    if (!report.sweep_50 || !report.format_restored || !report.hog_released ||
        invalid || count < rate * 32 || report.bytes_written !== report.carrier_bytes) {
      throw new Error('播放或录音不完整，请检查连接后重试。')
    }
    phase.value = '正在保存手机原始录音'
    const samples = new Float32Array(count)
    let offset = 0
    for (const chunk of chunks) {
      samples.set(chunk, offset)
      offset += chunk.length
    }
    // Apple Silicon and Intel both store Float32 little-endian. Keep IPC compact
    // and use multiples of three bytes so only the final chunk has padding.
    const bytes = new Uint8Array(samples.buffer)
    const parts: string[] = []
    for (let i = 0; i < bytes.length; i += 12288) {
      parts.push(btoa(String.fromCharCode(...bytes.subarray(i, i + 12288))))
    }
    path.value = await invoke<string>('save_hdmi_capture', { sampleRate: rate, pcm: parts.join(''), point: point.value.id })
    if (!completed.value.includes(point.value.id)) completed.value.push(point.value.id)
    phase.value = '已保存 ' + (count / rate).toFixed(1) + ' 秒 · ' + rate + ' Hz'
    if (peak >= 0.99) error.value = '录音峰值接近满幅，分析前请先检查削波。'
  } catch (e) {
    phase.value = '本次测量未完成'
    error.value = String(e)
  } finally {
    stopSweepScene()
    unsubscribe()
    if (recording) await measurementPeer.stopMeasurement(id).catch(() => {})
    confirmed.value = false
    busy.value = false
  }
}

onBeforeRouteLeave(() => !busy.value)
onUnmounted(() => {
  stopSweepScene()
  disposeStatus()
  disposeAction()
  measurementPeer.close()
})

useLocalControl({
  'measure.status': () => ({
    position: point.value.id, connected: connected.value, supported: supported.value,
    mode: mode.value, busy: busy.value, ready: ready.value, phase: phase.value, path: path.value, error: error.value,
  }),
  'measure.prepare': ({ position }) => {
    const i = positions.findIndex(p => p.id === position)
    if (i < 0 || !connected.value || busy.value || !supported.value) throw new Error('当前无法准备测量，请检查连接和输出状态')
    if (i > 0) setMode('precise')
    selectPoint(i)
    return { position, prepared: true, requires_confirmation: true }
  },
  'measure.start': ({ position, confirm_low_volume }) => {
    const once = confirm_low_volume === true
    if (position !== point.value.id || !prepared.value || (!once && !confirmed.value)) throw new Error('请先准备相同位置，在电脑上确认音量并检查手机连接')
    void start(once)
    return { position, started: true }
  },
})
</script>

<style scoped>
.sweep {
  width: 100%;
  max-width: 620px;
  margin: 0 auto;
  display: grid;
  gap: 12px;
  color: var(--metro-text, #102a43);
  font-size: 13px;
  line-height: 1.55;
}
.sweep p { margin: 0; }
.output-context {
  color: var(--metro-muted, #526a82);
  font-size: 12px;
  font-weight: 600;
  line-height: 1.4;
  overflow-wrap: anywhere;
}
.mode-switch {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  border: 1px solid #b9c9d8;
  background: var(--metro-surface, #fff);
}
.mode-switch button {
  display: grid;
  justify-items: start;
  gap: 1px;
  min-width: 0;
  min-height: 44px;
  padding: 7px 9px;
  border: 0;
  border-radius: 0;
  background: transparent;
  box-shadow: none;
  color: #294761;
  text-align: left;
  cursor: pointer;
}
.mode-switch button + button { border-left: 1px solid #b9c9d8; }
.mode-switch button[aria-pressed="true"] {
  background: var(--metro-accent, #0a64c8);
  color: #fff;
}
.mode-switch button:hover:not(:disabled):not([aria-pressed="true"]) { background: #f1f6fb; }
.mode-switch button:disabled { cursor: not-allowed; opacity: .55; }
.mode-switch button:focus-visible {
  outline: 2px solid var(--metro-accent, #0a64c8);
  outline-offset: -3px;
}
.mode-name { font-size: 12.5px; font-weight: 700; line-height: 1.3; }
.mode-detail { opacity: .78; font-size: 10.5px; font-weight: 600; line-height: 1.3; }
.positions {
  display: flex;
  flex-wrap: wrap;
  gap: 6px;
}
.sweep .positions button {
  display: inline-flex;
  align-items: center;
  gap: 5px;
  min-height: 30px;
  padding: 4px 8px;
  border: 1px solid #c9d6e4;
  border-radius: 0;
  background: var(--metro-surface, #fff);
  box-shadow: none;
  color: #294761;
  font-size: 12px;
  font-weight: 600;
  line-height: 1.3;
}
.sweep .positions button:hover:not(:disabled):not([aria-pressed="true"]) {
  border-color: #9fb4ca;
  background: #f1f6fb;
}
.sweep .positions button.completed:not([aria-pressed="true"]) {
  border-color: #a9c6e2;
  background: #eef5fc;
  color: #17548e;
}
.sweep .positions button[aria-pressed="true"] {
  border-color: var(--metro-accent, #0a64c8);
  background: var(--metro-accent, #0a64c8);
  color: #fff;
}
.sweep .positions button:disabled {
  cursor: not-allowed;
  opacity: .5;
}
.position-state {
  margin-left: 2px;
  opacity: .82;
  font-size: 10.5px;
  font-weight: 600;
}
.sweep-guidance {
  display: grid;
  gap: 4px;
}
.sweep-guidance p {
  color: var(--metro-muted, #526a82);
  font-size: 12px;
  line-height: 1.5;
}
.sweep-guidance p:last-child { color: #3e5b76; }
.sweep .safety-check {
  display: flex;
  align-items: flex-start;
  gap: 9px;
  padding: 10px 11px;
  border-left: 3px solid #b97900;
  border-radius: 0;
  background: #fff7e8;
  color: #5c3e00;
  cursor: pointer;
  font-size: 12px;
  line-height: 1.5;
}
.sweep .safety-check:has(input:disabled) {
  cursor: not-allowed;
  opacity: .68;
}
.sweep .safety-check input {
  width: 15px;
  height: 15px;
  flex: none;
  margin: 2px 0 0;
  accent-color: var(--metro-accent, #0a64c8);
}
.sweep .safety-check input:focus-visible {
  outline: 2px solid var(--metro-accent, #0a64c8);
  outline-offset: 2px;
}
.safety-copy {
  display: grid;
  gap: 2px;
  min-width: 0;
}
.safety-copy strong {
  color: #5c3e00;
  font-size: 12px;
  font-weight: 650;
  line-height: 1.45;
}
.safety-copy span {
  color: #6b4b08;
  font-size: 11.5px;
  line-height: 1.45;
}
.sweep strong[role="status"] {
  color: var(--metro-text, #102a43);
  font-size: 12.5px;
  font-weight: 600;
  line-height: 1.45;
}
.sweep .btn {
  justify-self: start;
  min-height: 34px;
  padding: 6px 12px;
  border-radius: 0;
  box-shadow: none;
  font-size: 12.5px;
}
.sweep .btn:focus-visible { outline: 2px solid var(--metro-accent, #0a64c8); outline-offset: 2px; }
.sweep code {
  color: #405d78;
  font-family: ui-monospace, SFMono-Regular, Menlo, Consolas, monospace;
  font-size: 11px;
  line-height: 1.45;
  overflow-wrap: anywhere;
  user-select: text;
}
.sweep .error {
  margin: 0;
  padding: 8px 10px;
  border-left: 3px solid var(--metro-error, #b42318);
  border-radius: 0;
  background: #fff3f1;
  color: #81271e;
  font-size: 12px;
  line-height: 1.5;
}
:global(.wizard-container:has(.sweep) .next-btn),
:global(.wizard-container:has(.sweep) .page-back-button) {
  border-radius: 0;
}
</style>
