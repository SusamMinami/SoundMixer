<template>
  <dialog
    ref="dialogElement"
    class="hdmi-audition"
    aria-labelledby="hdmi-audition-title"
    aria-describedby="hdmi-audition-description"
    @cancel.prevent="requestClose"
    @click="handleBackdropClick"
  >
    <section class="audition-surface" :aria-busy="busy || checking">
      <header class="audition-header">
        <div>
          <p class="eyebrow">独立编码试听 · AC-3</p>
          <h2 id="hdmi-audition-title">{{ channelName }}</h2>
        </div>
        <button
          type="button"
          class="close-button"
          aria-label="关闭独立编码试听"
          :disabled="busy"
          @click="requestClose"
        >
          <svg viewBox="0 0 24 24" aria-hidden="true">
            <path d="M6 6l12 12M18 6 6 18" />
          </svg>
        </button>
      </header>

      <p id="hdmi-audition-description" class="context-line">
        当前 HDMI 仅提供双声道 PCM。本次通过 AC-3 单槽码流播放所选音箱，不启动实时上混。
      </p>

      <p v-if="checking" class="state-line" role="status">正在检查 AC-3 输出和编码器…</p>
      <p v-else-if="unavailable" class="notice error" role="alert">{{ unavailable }}</p>

      <template v-else>
        <p class="notice warning">
          测试会短暂独占 HDMI。请先将功放音量调低；若码流被错误解释为 PCM，仍可能产生强数字噪声。
        </p>

        <label class="confirm-row" :class="{ disabled: busy }">
          <input
            v-model="confirmed"
            type="checkbox"
            :disabled="busy || !ready"
          >
          <span class="confirm-box" aria-hidden="true">
            <svg viewBox="0 0 16 16"><path d="m3 8 3 3 7-7" /></svg>
          </span>
          <span class="confirm-copy">
            <strong>已调低功放音量</strong>
            <small>前置音箱已选转码器输入，准备好听辨{{ channelName }}。</small>
          </span>
        </label>
      </template>

      <p v-if="error" class="notice error" role="alert">{{ error }}</p>
      <p v-else-if="status" class="state-line" role="status" aria-live="polite">{{ status }}</p>

      <footer class="audition-actions">
        <button type="button" class="secondary" :disabled="busy" @click="requestClose">关闭</button>
        <button
          type="button"
          class="primary"
          :disabled="!canPlay"
          @click="play"
        >
          {{ busy ? '正在播放…' : '播放短音' }}
        </button>
      </footer>
    </section>
  </dialog>
</template>

<script setup lang="ts">
import { computed, nextTick, onMounted, onUnmounted, ref, watch } from 'vue'
import { invoke } from '@tauri-apps/api/core'
import type { SpeakerChannelId } from '../models/speakerLayouts'
import {
  armEncodedReceiverTest,
  getEncodedAudioCapabilities,
  getEncodedStreamingStatus,
  probeEncodedAudioEncoders,
  type EncodedReceiverTestReport,
} from '../services/backend'

const props = defineProps<{
  deviceId: string
  channelId: SpeakerChannelId
}>()

const emit = defineEmits<{
  close: []
}>()

const CHANNEL_SLOTS: Partial<Record<SpeakerChannelId, number>> = {
  'front-left': 0,
  'front-right': 1,
  center: 2,
  'surround-left': 4,
  'surround-right': 5,
}

const CHANNEL_NAMES: Record<SpeakerChannelId, string> = {
  'front-left': '左前置音箱',
  'front-right': '右前置音箱',
  center: '中置音箱',
  subwoofer: '低音炮 / LFE',
  'surround-left': '左环绕音箱',
  'surround-right': '右环绕音箱',
}

// The Rust command wraps EncodedReceiverTestController::play_with_tone.
const SINGLE_TONE_COMMAND = 'run_encoded_receiver_tone_test'
const TONE_DURATION_SECONDS = 2
const TONE_FREQUENCY_HZ = 1000
const TONE_LEVEL_DBFS = -48

// Shared across mounts so a second popup cannot overlap a running single-slot test.
let activePlayback = false

const dialogElement = ref<HTMLDialogElement | null>(null)
const checking = ref(true)
const ready = ref(false)
const busy = ref(false)
const confirmed = ref(false)
const unavailable = ref('')
const error = ref('')
const status = ref('')
let checkGeneration = 0
let playbackGeneration = 0
let disposed = false
let closeEmitted = false

const channelName = computed(() => CHANNEL_NAMES[props.channelId] ?? '当前音箱')
const canPlay = computed(() => (
  ready.value && confirmed.value && !busy.value && !checking.value
))

function errorText(value: unknown, fallback: string) {
  const text = value instanceof Error ? value.message : String(value ?? '')
  return text.trim() || fallback
}

function readablePlaybackError(value: unknown) {
  const text = errorText(value, '独立编码试听失败，请检查 HDMI 连接后重试。')
  if (text.includes('HDMI 正忙') || text.includes('已有功放锁定测试正在运行')) {
    return 'HDMI 正被另一项测试占用，请等待当前播放结束。'
  }
  if (text.includes('请先停止上混')) {
    return '请先停止实时上混，再试听独立声道。'
  }
  if (text.includes('请先记录上一轮功放')) {
    return '请先完成上一轮功放测试记录，再重试。'
  }
  return text
}

async function checkAvailability() {
  const generation = ++checkGeneration
  checking.value = true
  ready.value = false
  confirmed.value = false
  unavailable.value = ''
  error.value = ''
  status.value = ''

  const deviceId = props.deviceId.trim()
  const channelId = props.channelId
  const slot = CHANNEL_SLOTS[channelId]

  if (!deviceId) {
    unavailable.value = '未选择明确的 HDMI 输出设备。'
    checking.value = false
    return
  }
  if (slot === undefined) {
    unavailable.value = channelId === 'subwoofer'
      ? '独立编码短音不支持低音炮 / LFE，请使用低音炮校准流程。'
      : '当前音箱没有可用的 AC-3 独立声道槽位。'
    checking.value = false
    return
  }
  if (activePlayback) {
    unavailable.value = '另一项独立编码试听正在播放，请稍后再试。'
    checking.value = false
    return
  }

  try {
    const [capabilities, encoders, streaming] = await Promise.all([
      getEncodedAudioCapabilities(deviceId),
      probeEncodedAudioEncoders(),
      getEncodedStreamingStatus(),
    ])
    if (generation !== checkGeneration || disposed) return

    if (streaming.phase !== 'idle') {
      unavailable.value = '请先停止实时上混，再播放独立声道短音。'
    } else if (!capabilities.supports_ac3_transport) {
      unavailable.value = '所选 HDMI 未公开 AC-3 传输能力，无法进行独立编码试听。'
    } else if (!encoders.ac3_available) {
      unavailable.value = 'AC-3 编码器当前不可用，无法生成独立测试短音。'
    } else {
      ready.value = true
    }
  } catch (reason) {
    if (generation !== checkGeneration || disposed) return
    unavailable.value = errorText(reason, '无法检查 AC-3 输出能力。')
  } finally {
    if (generation === checkGeneration) checking.value = false
  }
}

function validateReport(report: EncodedReceiverTestReport) {
  if (!report.format_restored || !report.hog_released) {
    throw new Error('测试结束后 HDMI 输出未恢复，请立即静音并重新选择输出。')
  }
  if (
    report.codec !== 'ac3'
    || report.callbacks <= 0
    || report.bytes_written !== report.carrier_bytes
  ) {
    throw new Error('独立短音未完整输出，请检查 HDMI 连接后重试。')
  }
}

async function play() {
  const slot = CHANNEL_SLOTS[props.channelId]
  if (!canPlay.value || slot === undefined || activePlayback) return

  const generation = ++playbackGeneration
  activePlayback = true
  busy.value = true
  error.value = ''
  status.value = '正在准备 AC-3 独立短音…'

  try {
    const arm = await armEncodedReceiverTest(props.deviceId.trim(), 'ac3', false)
    if (disposed || generation !== playbackGeneration) return
    status.value = `正在播放${channelName.value}短音…`
    const report = await invoke<EncodedReceiverTestReport>(SINGLE_TONE_COMMAND, {
      token: arm.token,
      safetyConfirmed: confirmed.value,
      channel: slot,
      duration: TONE_DURATION_SECONDS,
      frequency: TONE_FREQUENCY_HZ,
      level: TONE_LEVEL_DBFS,
    })
    validateReport(report)
    if (!disposed && generation === playbackGeneration) {
      status.value = `短音播放完成。请确认声音来自${channelName.value}。`
    }
  } catch (reason) {
    if (!disposed && generation === playbackGeneration) {
      status.value = ''
      error.value = readablePlaybackError(reason)
    }
  } finally {
    activePlayback = false
    if (!disposed && generation === playbackGeneration) {
      busy.value = false
      confirmed.value = false
    }
  }
}

function requestClose() {
  if (busy.value) return
  emitClose()
}

function emitClose() {
  if (closeEmitted) return
  closeEmitted = true
  dialogElement.value?.close()
  emit('close')
}

function handleBackdropClick(event: MouseEvent) {
  if (event.target === dialogElement.value) requestClose()
}

watch(
  () => [props.deviceId, props.channelId] as const,
  () => {
    playbackGeneration += 1
    void checkAvailability()
  },
  { immediate: true },
)

onMounted(async () => {
  const dialog = dialogElement.value
  if (dialog && !dialog.open) {
    if (typeof dialog.showModal === 'function') {
      try {
        dialog.showModal()
      } catch {
        dialog.setAttribute('open', '')
      }
    } else {
      dialog.setAttribute('open', '')
    }
  }
  await nextTick()
  if (ready.value) dialogElement.value?.querySelector<HTMLInputElement>('input')?.focus()
})

onUnmounted(() => {
  disposed = true
  checkGeneration += 1
  playbackGeneration += 1
})
</script>

<style scoped>
.hdmi-audition {
  position: fixed;
  inset: 0;
  width: min(440px, calc(100vw - 32px));
  max-width: none;
  max-height: calc(100vh - 32px);
  max-height: calc(100dvh - 32px);
  margin: auto;
  padding: 0;
  overflow: hidden;
  border: 1px solid #9fb0c4;
  border-radius: 0;
  background: #f7fafd;
  color: #172e48;
  font-family: -apple-system, BlinkMacSystemFont, "SF Pro Text", "Segoe UI Variable Text",
    "Segoe UI", "PingFang SC", "Hiragino Sans GB", "Microsoft YaHei UI", sans-serif;
  font-variant-numeric: tabular-nums;
  -webkit-font-smoothing: antialiased;
}

.hdmi-audition::backdrop {
  background: rgba(16, 32, 50, .36);
}

.audition-surface {
  display: grid;
  gap: 12px;
  max-height: calc(100vh - 34px);
  max-height: calc(100dvh - 34px);
  padding: 18px 20px 20px;
  overflow-y: auto;
}

.audition-header {
  display: flex;
  align-items: flex-start;
  justify-content: space-between;
  gap: 12px;
}

.eyebrow {
  margin: 0 0 3px;
  color: #5d7188;
  font-size: 11px;
  font-weight: 700;
  letter-spacing: 0;
}

h2 {
  margin: 0;
  color: #13283f;
  font-size: 20px;
  font-weight: 700;
  line-height: 26px;
  letter-spacing: 0;
}

.close-button {
  display: grid;
  flex: none;
  width: 32px;
  height: 32px;
  padding: 0;
  place-items: center;
  border: 1px solid transparent;
  border-radius: 0;
  background: transparent;
  color: #40566e;
  cursor: pointer;
}

.close-button svg {
  width: 18px;
  height: 18px;
  fill: none;
  stroke: currentColor;
  stroke-linecap: square;
  stroke-width: 1.8;
}

.close-button:hover:not(:disabled) {
  border-color: #b8c6d6;
  background: #edf3f9;
}

.close-button:focus-visible,
.audition-actions button:focus-visible,
.confirm-row input:focus-visible + .confirm-box {
  outline: 2px solid #0a64c8;
  outline-offset: 2px;
}

.close-button:disabled {
  cursor: not-allowed;
  opacity: .4;
}

.context-line,
.notice,
.state-line {
  margin: 0;
  font-size: 13px;
  line-height: 1.55;
}

.context-line {
  color: #536a82;
}

.notice {
  padding: 9px 10px;
  border-left: 3px solid #8b9eb3;
  background: #eef3f8;
  color: #334b63;
}

.notice.warning {
  border-left-color: #c58b18;
  background: #fff7e5;
  color: #624710;
}

.notice.error {
  border-left-color: #c43d32;
  background: #fff0ee;
  color: #8d241d;
}

.state-line {
  color: #2d5379;
  font-weight: 600;
}

.confirm-row {
  display: grid;
  grid-template-columns: 18px minmax(0, 1fr);
  align-items: start;
  gap: 9px;
  padding: 10px;
  border: 1px solid #c2cfdd;
  background: #fff;
  cursor: pointer;
}

.confirm-row.disabled {
  cursor: not-allowed;
  opacity: .62;
}

.confirm-row input {
  position: absolute;
  width: 1px;
  height: 1px;
  opacity: 0;
  pointer-events: none;
}

.confirm-box {
  display: grid;
  width: 18px;
  height: 18px;
  margin-top: 1px;
  place-items: center;
  border: 1px solid #748aa2;
  border-radius: 0;
  background: #fff;
}

.confirm-box svg {
  width: 14px;
  height: 14px;
  fill: none;
  stroke: #fff;
  stroke-linecap: square;
  stroke-linejoin: miter;
  stroke-width: 2;
  opacity: 0;
}

.confirm-row input:checked + .confirm-box {
  border-color: #0a64c8;
  background: #0a64c8;
}

.confirm-row input:checked + .confirm-box svg {
  opacity: 1;
}

.confirm-copy {
  display: grid;
  gap: 2px;
  min-width: 0;
}

.confirm-copy strong {
  color: #172e48;
  font-size: 13px;
  line-height: 1.4;
}

.confirm-copy small {
  color: #5b7087;
  font-size: 12px;
  line-height: 1.45;
}

.audition-actions {
  display: flex;
  justify-content: flex-end;
  gap: 8px;
  margin-top: 2px;
}

.audition-actions button {
  min-width: 88px;
  min-height: 34px;
  padding: 6px 14px;
  border: 1px solid #9fb0c4;
  border-radius: 0;
  background: #fff;
  color: #213b55;
  font: inherit;
  font-size: 13px;
  font-weight: 650;
  cursor: pointer;
}

.audition-actions button:hover:not(:disabled) {
  background: #eaf2fa;
  border-color: #6e8aa7;
}

.audition-actions .primary {
  border-color: #0758b8;
  background: #0a64c8;
  color: #fff;
}

.audition-actions .primary:hover:not(:disabled) {
  border-color: #064b9e;
  background: #0758b8;
}

.audition-actions button:disabled {
  cursor: not-allowed;
  opacity: .48;
}

@media (max-width: 480px) {
  .audition-surface {
    padding: 16px;
  }

  .audition-actions button {
    flex: 1;
  }
}
</style>
