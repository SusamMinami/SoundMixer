<template>
  <section class="upmix-console" :class="{ running: isRunning, faulted: isFaulted }">
    <div class="signal-route" aria-label="立体声经过实时上混后输出到环绕声场">
      <div class="route-node route-input"><span>输入</span><strong>2.0</strong></div>
      <span class="route-arrow route-arrow-in" :class="{ active: isRunning }" aria-hidden="true"></span>
      <label class="route-core">
        <span>上混引擎</span>
        <span class="select-wrap route-mode-select">
          <select
            v-model="mode"
            :disabled="busy || isRunning || transport === 'unavailable'"
            :title="selectedModeDescription"
            aria-label="上混模式"
            @change="requestPreview"
          >
            <option v-for="option in upmixModes" :key="option.id" :value="option.id">
              {{ option.name }}
            </option>
          </select>
          <svg class="select-chevron" viewBox="0 0 24 24" aria-hidden="true">
            <path d="m6 9 6 6 6-6" />
          </svg>
        </span>
      </label>
      <span class="route-arrow route-arrow-out" :class="{ active: isRunning }" aria-hidden="true"></span>
      <div class="route-node route-output">
        <span>输出</span>
        <strong>{{ targetLayout }}</strong>
      </div>
    </div>

    <section class="room-section">
      <div v-if="!eligibleProfiles.length" class="section-label">
        <span>房间校正</span>
        <span class="room-empty">尚未校正</span>
      </div>
      <label v-else class="field-label">
        <span>房间校正</span>
        <span class="select-wrap">
          <select
            v-model="profileId"
            aria-label="房间校正"
            :disabled="busy || isRunning"
            @change="requestPreview"
          >
            <option value="">{{ hasLocalProfile ? '暂不使用校正' : '尚未校正' }}</option>
            <option v-for="profile in eligibleProfiles" :key="profile.id" :value="profile.id">
              {{ profile.name }}{{ profile.output_device_id === selectedOutput?.id ? '' : ` · ${profile.output_device_name}` }}
            </option>
          </select>
          <svg class="select-chevron" viewBox="0 0 24 24" aria-hidden="true">
            <path d="m6 9 6 6 6-6" />
          </svg>
        </span>
      </label>
    </section>

    <section class="output-mode-section">
      <div class="section-label">
        <span>输出方案</span>
        <small :title="outputModeResolutionLabel">{{ outputModeResolutionLabel }}</small>
      </div>
      <div class="output-mode-picker" role="group" aria-label="输出方案">
        <button
          v-for="option in outputModeOptions"
          :key="option.id"
          type="button"
          :class="{
            active: outputMode === option.id,
            unavailable: !outputModeAvailable(option.id),
          }"
          :disabled="busy || isRunning || !outputModeAvailable(option.id)"
          :title="`${option.name} · ${option.detail}`"
          :aria-label="`${option.name}，${option.detail}`"
          :aria-pressed="outputMode === option.id"
          @click="selectOutputMode(option.id)"
        >
          {{ option.short }}
        </button>
      </div>
    </section>

    <section v-if="transport === 'encoded'" class="audio-source-section">
      <label v-if="platformCapabilities.platform === 'windows'" class="audio-source-row">
        <span>音频来源</span>
        <span class="select-wrap audio-source-select">
          <select
            v-model="captureDeviceId"
            aria-label="音频来源"
            :disabled="busy || isRunning"
          >
            <option value="">系统音频</option>
            <option v-for="output in windowsCaptureOptions" :key="output.id" :value="output.id">
              {{ output.name }}
            </option>
          </select>
          <svg class="select-chevron" viewBox="0 0 24 24" aria-hidden="true">
            <path d="m6 9 6 6 6-6" />
          </svg>
        </span>
      </label>
      <div v-if="macEncoded" class="signal-path" :title="sourceTitle" :aria-label="sourceTitle" role="group">
        <span>{{ sourceName }}</span>
        <svg viewBox="0 0 28 12" aria-hidden="true"><path d="M1 6h25m-5-5 5 5-5 5" /></svg>
        <span>{{ destinationName }}</span>
      </div>
      <p v-if="sourceHint && !visibleError" class="source-hint">{{ sourceHint }}</p>
    </section>

    <div v-if="selectedOutput && transport !== 'unavailable'" class="quality-options">
      <label v-if="showLfe" class="quality-option">
        <span>低频提取（LFE）</span>
        <span class="switch-control">
          <input v-model="lfeEnabled" type="checkbox" :disabled="busy || isRunning || physicalFiveZero">
          <span class="switch-track" aria-hidden="true"></span>
        </span>
      </label>
      <label class="quality-option" :title="mode !== 'cinema' ? '音乐、氛围模式可按需进行高频修复' : '电影模式禁用高频修复；音乐、氛围模式的偏好保留'">
        <span>{{ mode !== 'cinema' ? '高频修复' : '高频修复（音乐、氛围可用）' }}</span>
        <span class="switch-control">
          <input v-model="effectiveHfRestore" type="checkbox" :disabled="busy || isRunning || mode === 'cinema'">
          <span class="switch-track" aria-hidden="true"></span>
        </span>
      </label>
    </div>

    <div v-if="encodedStatus?.phase === 'priming'" class="priming-progress" role="status">
      <div>
        <span>正在建立稳定码流</span>
        <strong>{{ encodedStatus.prefill_actual_bursts }} / {{ encodedStatus.prefill_target_bursts }} bursts</strong>
      </div>
      <div class="progress-track"><i :style="{ width: `${prefillPercent}%` }"></i></div>
    </div>

    <div v-else-if="isRunning" class="live-diagnostics" role="status">
      <span><small>传输</small><strong>{{ activeTransportLabel }}</strong></span>
      <span><small>恢复保护</small><strong>{{ recoveryLabel }}</strong></span>
    </div>

    <div v-if="showReadinessDiagnostics && encodedStatus?.phase !== 'priming' && !isRunning" class="readiness-list">
      <span class="ready">
        <i aria-hidden="true"></i>
        {{ selectedControlProfile ? '将叠加房间校正与用户 EQ' : '纯上混模式，无房间校正' }}
      </span>
      <span :class="{ ready: transportReady }"><i aria-hidden="true"></i>{{ transportReadinessLabel }}</span>
      <span v-if="transport === 'encoded'" :class="{ ready: codecReady }">
        <i aria-hidden="true"></i>{{ codecReadinessLabel }}
      </span>
      <span
        v-if="transport === 'encoded' && platformCapabilities.platform === 'windows'"
        :class="{ ready: windowsCaptureReady }"
      >
        <i aria-hidden="true"></i>{{ windowsCaptureReadinessLabel }}
      </span>
    </div>

    <div class="bottom-controls">
      <p v-if="audition" class="audition-note">
        <span>临时试听{{ cutLabels ? ` · ${cutLabels}` : '' }}</span>
        <button type="button" :disabled="busy || isRunning" @click="audition = null">清除</button>
      </p>
      <p v-if="visibleError" class="console-error" role="alert">{{ visibleError }}</p>
      <p v-if="showFadeNote" class="fade-note">开始播放时，音量将在 6 秒内逐渐升高</p>
      <label class="safety-confirmation">
        <span class="check-control">
          <input v-model="safetyConfirmed" type="checkbox" :disabled="busy || isRunning">
          <span class="check-box" aria-hidden="true">
            <svg viewBox="0 0 16 16">
              <path d="m3.2 8.2 3.1 3.1 6.5-6.7" />
            </svg>
          </span>
        </span>
        <span>我已将功放音量调低</span>
      </label>
      <button
        type="button"
        class="power-button"
        :class="{ stop: isRunning }"
        :disabled="primaryDisabled"
        @click="primaryAction"
      >
        {{ primaryLabel }}
      </button>
    </div>
  </section>
</template>

<script setup lang="ts">
import { runningLayout } from '../models/playbackLayout'
import { useLocalControl } from '../services/localControl'
import type { AuditionCuts } from '../services/backend'
import { computed, nextTick, onMounted, onUnmounted, ref, watch } from 'vue'
import {
  getEncodedAudioCapabilities,
  getEncodedStreamingStatus,
  getEqStatus,
  probeEncodedAudioEncoders,
  setCorrectionEnabled,
  startEncodedStreaming,
  startPcmUpmix,
  stopEncodedStreaming,
  type AudioOutputDevice,
  type AudioOutputMode,
  type EncodedAudioCapabilities,
  type EncodedAudioCodec,
  type EncodedStreamingStatus,
  type EqBackendStatus,
  type FfmpegPrototypeAvailability,
  type SavedProfileSummary,
  type UpmixConfig,
  type UpmixMode,
} from '../services/backend'
import { monitorOutput } from '../stores/audioActivity'
import { platformCapabilities } from '../stores/platform'

const props = defineProps<{
  outputs: AudioOutputDevice[]
  selectedOutput: AudioOutputDevice | null
  profiles: SavedProfileSummary[]
  preferredProfileId: string
  proEnabled: boolean
  physicalLayout?: string
}>()
const emit = defineEmits<{
  changed: []
  'edit-profile': [profileId: string]
  'status-change': [label: string]
  'active-change': [active: boolean]
  'preview-layout': [layout: '4.0' | '5.0' | '5.1']
}>()
const profileId = ref('')
const mode = ref<UpmixMode>('music')
const outputMode = ref<AudioOutputMode>('auto')
const captureDeviceId = ref('')
const lfeEnabled = ref(false)
// Saved preference remains unchanged in Cinema; display the actual effective
// state and restore the preference in Music/Ambient.
const hfRestoreEnabled = ref(false)
const effectiveHfRestore = computed({
  get: () => mode.value !== 'cinema' && hfRestoreEnabled.value,
  set: (enabled: boolean) => { if (mode.value !== 'cinema') hfRestoreEnabled.value = enabled },
})
const captureSource = ref('')
const sourceOptions = computed(() => props.outputs.filter(o =>
  o.id !== props.selectedOutput?.id && o.channels === 2 && o.sample_rate === 48000))
const macEncoded = computed(() => platformCapabilities.platform === 'macos' && transport.value === 'encoded')
const defaultOutput = computed(() => props.outputs.find(output => output.is_default))
const currentSource = computed(() => {
  if (isRunning.value && encodedStatus.value?.capture_device) return encodedStatus.value.capture_device
  if (macEncoded.value) return captureSource.value || defaultOutput.value?.id
  return platformCapabilities.platform === 'windows' && transport.value === 'encoded'
    ? captureDeviceId.value : props.selectedOutput?.id
})
const sourceName = computed(() => {
  if (isRunning.value && encodedStatus.value?.capture_device) return encodedStatus.value.capture_device
  if (!captureSource.value) return defaultOutput.value?.name || '系统默认输出'
  return props.outputs.find(output => output.id === captureSource.value)?.name || '设备已断开'
})
const destinationName = computed(() => (
  (isRunning.value && encodedStatus.value?.device_name) || props.selectedOutput?.name || 'HDMI'
))
const sourceTitle = computed(() => {
  const mode = captureSource.value ? '手动选择播放器使用的设备' : '启动时自动读取 macOS 默认输出'
  return `${mode}，从「${sourceName.value}」采集，送至「${destinationName.value}」。不会更改系统默认输出。`
})
const sourceHint = computed(() => {
  if (!macEncoded.value || isRunning.value || busy.value || isFaulted.value) return ''
  if (currentSource.value === props.selectedOutput?.id)
    return '同一 HDMI 采集和输出可能断音。建议将 Mac 声音输出切换到另一台 48 kHz 立体声设备。'
  if (captureSource.value && captureSource.value !== defaultOutput.value?.id)
    return '请确认播放器使用的是所选设备。'
  return ''
})
const safetyConfirmed = ref(false)
const audition = ref<AuditionCuts | null>(null)
const cutLabels = computed(() => Object.entries(audition.value ?? {}).flatMap(([ch, v]) => [
  ...(v.trim_db ? [ch + ' ' + v.trim_db + ' dB'] : []),
  ...(v.peaks ?? []).map(p => ch + ' ' + p.hz + ' Hz ' + p.db + ' dB Q ' + p.q),
]).join(' · '))
const busy = ref(false)
const localError = ref('')
const probing = ref(false)
const encodedCapabilities = ref<EncodedAudioCapabilities | null>(null)
const encoderAvailability = ref<FfmpegPrototypeAvailability | null>(null)
const encodedStatus = ref<EncodedStreamingStatus | null>(null)
const eqStatus = ref<EqBackendStatus | null>(null)
let pollTimer: number | null = null
let probeGeneration = 0

const upmixModes: Array<{ id: UpmixMode; name: string; short: string }> = [
  { id: 'music', name: '音乐', short: '保持左右声像' },
  { id: 'cinema', name: '电影', short: '稳定对白中置' },
  { id: 'ambient', name: '氛围', short: '增强空间包围' },
]
const outputModeOptions: Array<{ id: AudioOutputMode; name: string; short: string; detail: string }> = [
  { id: 'auto', name: '自动', short: '自动', detail: '音质优先' },
  { id: 'lpcm', name: '多声道 LPCM', short: 'LPCM', detail: '无损 · 首选' },
  { id: 'eac3', name: 'Dolby Digital Plus', short: 'DD+', detail: '1024 kbps' },
  { id: 'dts-core', name: 'DTS Core', short: 'DTS', detail: '1411.2 kbps' },
  { id: 'ac3', name: 'AC-3', short: 'AC-3', detail: '640 kbps' },
]

const automaticCodecPriority: EncodedAudioCodec[] = ['eac3', 'dts-core', 'ac3']
const explicitCodec = computed<EncodedAudioCodec | null>(() => (
  outputMode.value === 'eac3' || outputMode.value === 'dts-core' || outputMode.value === 'ac3'
    ? outputMode.value
    : null
))
const explicitEncodedMode = computed(() => explicitCodec.value !== null)
const physicalFiveZero = computed(() => (
  platformCapabilities.platform === 'macos'
  && props.physicalLayout === '5.0'
  && props.selectedOutput?.is_hdmi === true
  && props.selectedOutput.channels === 2
))
function isPhysicalFiveZeroProfile(profile: SavedProfileSummary) {
  return physicalFiveZero.value
    && profile.output_device_id === props.selectedOutput?.id
    && profile.device_type === '5.0'
    && profile.channel_count === 5
}
const eligibleProfiles = computed(() => {
  const output = props.selectedOutput
  if (!output) return []
  if (explicitEncodedMode.value) {
    if (platformCapabilities.platform === 'windows') return []
    return props.profiles.filter((profile) => (
      profile.channel_count === 6 || isPhysicalFiveZeroProfile(profile)
    ))
  }
  return props.profiles.filter((profile) => (
    isPhysicalFiveZeroProfile(profile)
    || (
      (profile.channel_count === 4 || profile.channel_count === 6)
      && (
        (
          output.channels === profile.channel_count
          && profile.output_device_id === output.id
        )
        || (
          output.channels !== profile.channel_count
          && platformCapabilities.platform === 'macos'
          && profile.channel_count === 6
        )
      )
    )
  ))
})
const hasLocalProfile = computed(() => eligibleProfiles.value.some(
  profile => profile.output_device_id === props.selectedOutput?.id,
))
const selectedControlProfile = computed(
  () => eligibleProfiles.value.find((profile) => profile.id === profileId.value) ?? null,
)
const windowsCaptureOptions = computed(() => {
  if (platformCapabilities.platform !== 'windows' || !props.selectedOutput) return []
  return props.outputs.filter((output) => (
    output.id !== props.selectedOutput?.id
    && output.channels >= 2
    && output.sample_rate === 48_000
  ))
})
const windowsCaptureReady = computed(() => (
  platformCapabilities.platform !== 'windows'
  || (
    !!captureDeviceId.value
    && windowsCaptureOptions.value.some((output) => output.id === captureDeviceId.value)
  )
))
const lpcmCompatible = computed(() => {
  const output = props.selectedOutput
  if (!output || (output.channels !== 4 && output.channels !== 6)) return false
  return !selectedControlProfile.value
    || selectedControlProfile.value.channel_count === output.channels
})
const encodedDeviceCompatible = computed(() => {
  const output = props.selectedOutput
  if (!output) return false
  if (platformCapabilities.platform === 'macos') return true
  return platformCapabilities.platform === 'windows' && output.is_hdmi
})
function capabilitySupportsCodec(value: EncodedAudioCodec) {
  if (value === 'eac3') return encodedCapabilities.value?.supports_eac3_transport === true
  if (value === 'dts-core') return encodedCapabilities.value?.supports_dts_transport === true
  return encodedCapabilities.value?.supports_ac3_transport === true
}
function encoderSupportsCodec(value: EncodedAudioCodec) {
  if (value === 'eac3') return encoderAvailability.value?.eac3_available === true
  if (value === 'dts-core') return encoderAvailability.value?.dts_core_available === true
  return encoderAvailability.value?.ac3_available === true
}
function codecAvailable(value: EncodedAudioCodec) {
  return capabilitySupportsCodec(value) && encoderSupportsCodec(value)
}
const automaticCodec = computed<EncodedAudioCodec | null>(() => (
  automaticCodecPriority.find((candidate) => codecAvailable(candidate)) ?? null
))
const effectiveCodec = computed<EncodedAudioCodec | null>(() => (
  explicitCodec.value ?? (
    outputMode.value === 'auto' && !lpcmCompatible.value ? automaticCodec.value : null
  )
))
const outputLayout = computed(() => {
  if (transport.value === 'encoded') return 6
  if (selectedControlProfile.value) return selectedControlProfile.value.channel_count
  if (props.selectedOutput?.channels === 4) return 4
  return 6
})
const showLfe = computed(() => outputLayout.value === 6 && !physicalFiveZero.value)
const targetLayout = computed<'4.0' | '5.0' | '5.1'>(() => (
  physicalFiveZero.value ? '5.0' : outputLayout.value === 4 ? '4.0' : '5.1'
))
function requestPreview() {
  emit('preview-layout', targetLayout.value)
}
async function selectOutputMode(value: AudioOutputMode) {
  if (busy.value || isRunning.value || outputMode.value === value || !outputModeAvailable(value)) return
  outputMode.value = value
  await nextTick()
  requestPreview()
}
const playingLayout = computed(() => runningLayout(props.selectedOutput, encodedStatus.value, eqStatus.value))

const transport = computed<'pcm' | 'encoded' | 'unavailable'>(() => {
  if (!props.selectedOutput) return 'unavailable'
  if (outputMode.value === 'lpcm') return lpcmCompatible.value ? 'pcm' : 'unavailable'
  if (explicitEncodedMode.value) return encodedDeviceCompatible.value ? 'encoded' : 'unavailable'
  if (lpcmCompatible.value) return 'pcm'
  if (encodedDeviceCompatible.value) return 'encoded'
  return 'unavailable'
})
const encodedPhaseActive = computed(() => !!encodedStatus.value && [
  'priming', 'streaming', 'recovering-underrun', 'restoring-pcm',
].includes(encodedStatus.value.phase))
const pcmActive = computed(() => eqStatus.value?.upmix_enabled === true)
const isRunning = computed(() => encodedPhaseActive.value || pcmActive.value)
const isFaulted = computed(() => (
  encodedStatus.value?.phase === 'faulted'
))
const showFadeNote = computed(() => (
  !audition.value && !isFaulted.value && !isRunning.value && !busy.value
  && (transport.value === 'encoded' || (transport.value === 'pcm' && platformCapabilities.platform === 'macos'))
))
const selectedModeDescription = computed(() => {
  const option = upmixModes.find((item) => item.id === mode.value) ?? upmixModes[0]
  return `${option.name} · ${option.short}`
})

const transportReady = computed(() => {
  if (transport.value === 'pcm') {
    if (platformCapabilities.platform === 'windows') {
      return eqStatus.value?.installed === true && eqStatus.value.device_apo_enabled === true
    }
    return eqStatus.value?.installed === true
  }
  if (transport.value === 'encoded') {
    return (
      encodedCapabilities.value?.supports_ac3_transport === true
      || encodedCapabilities.value?.supports_dts_transport === true
      || encodedCapabilities.value?.supports_eac3_transport === true
    )
  }
  return false
})
const codecReady = computed(() => {
  if (transport.value !== 'encoded') return true
  return effectiveCodec.value !== null && codecAvailable(effectiveCodec.value)
})
const transportReadinessLabel = computed(() => {
  if (transport.value === 'pcm') return transportReady.value ? '多声道实时输出已就绪' : '系统音频后端尚未就绪'
  if (transport.value === 'encoded') {
    if (probing.value) return '正在探测 HDMI 源码格式'
    return transportReady.value ? 'HDMI 源码透传格式已找到' : '所选输出没有可用源码格式'
  }
  return '当前设备与方案声道数不匹配'
})
const codecReadinessLabel = computed(() => {
  if (probing.value) return '正在探测本机编码器'
  if (effectiveCodec.value) {
    return codecReady.value
      ? `${codecName(effectiveCodec.value)} 编码器与传输能力已就绪`
      : `${codecName(effectiveCodec.value)} 编码器或传输能力不可用`
  }
  return 'DD+、DTS Core 和 AC-3 均不可用'
})
const windowsCaptureReadinessLabel = computed(() => {
  if (windowsCaptureReady.value) return '独立 48 kHz loopback 源已选择'
  if (!windowsCaptureOptions.value.length) return '未找到独立的 48 kHz 立体声源'
  return '请选择 Windows/播放器实际输出声音的端点'
})
const showReadinessDiagnostics = computed(() => (
  !props.proEnabled
  || transport.value === 'unavailable'
  || !transportReady.value
  || probing.value
  || (
    transport.value === 'encoded'
    && (!codecReady.value || !windowsCaptureReady.value)
  )
))
const outputModeResolutionLabel = computed(() => {
  if (outputMode.value === 'auto') {
    if (transport.value === 'pcm') return '多声道 LPCM'
    if (effectiveCodec.value) return codecName(effectiveCodec.value)
    return probing.value ? '正在检测…' : '不可用'
  }
  if (outputMode.value === 'lpcm') return '多声道 LPCM'
  return codecName(outputMode.value)
})
const requestedModeBlockingReason = computed(() => {
  const output = props.selectedOutput
  if (!output) return '请先选择输出设备'
  if (outputMode.value === 'lpcm' && !lpcmCompatible.value) {
    if (output.channels !== 4 && output.channels !== 6) {
      return `所选设备仅公开 ${output.channels} 声道，无法使用多声道 LPCM`
    }
    return '所选校正方案的声道数与 LPCM 输出不匹配'
  }
  if (explicitEncodedMode.value && !encodedDeviceCompatible.value) {
    return platformCapabilities.platform === 'windows'
      ? 'Windows 压缩源码输出只对 HDMI/DisplayPort 端点开放'
      : '当前平台或输出设备不支持 HDMI 压缩源码'
  }
  if (
    outputMode.value === 'auto'
    && !lpcmCompatible.value
    && !encodedDeviceCompatible.value
  ) {
    return '当前设备既未公开 4/6 声道 LPCM，也不支持 HDMI 压缩源码'
  }
  return ''
})
function blockingReason(confirmed: boolean) {
  if (!props.proEnabled) return '专业版账户才能应用实时上混'
  if (requestedModeBlockingReason.value) return requestedModeBlockingReason.value
  if (transport.value === 'unavailable') return '当前输出无法承载此环绕方案'
  if (transport.value === 'encoded' && !codecReady.value) {
    return probing.value ? '正在检查编码器' : codecReadinessLabel.value
  }
  if (!transportReady.value) return probing.value ? '正在检查输出能力' : transportReadinessLabel.value
  if (transport.value === 'encoded' && !windowsCaptureReady.value) return windowsCaptureReadinessLabel.value
  if (!confirmed) return '请确认功放音量已调低'
  return ''
}
const startBlockingReason = computed(() => blockingReason(safetyConfirmed.value))
const phaseLabel = computed(() => {
  const phase = encodedStatus.value?.phase
  if (phase === 'priming') return '正在预填充'
  if (phase === 'streaming' && encodedStatus.value?.silence_bypass) return '待机 · 等待音源'
  if (phase === 'streaming' || pcmActive.value) return '实时上混中'
  if (phase === 'recovering-underrun') return '正在保护恢复'
  if (phase === 'restoring-pcm') return '正在恢复 PCM'
  if (isFaulted.value) return '已安全停止'
  if (probing.value) return '正在检查'
  return startBlockingReason.value ? '等待配置' : '准备就绪'
})
const visibleError = computed(() => (
  localError.value
  || (
    transport.value === 'encoded' || isFaulted.value
      ? encodedStatus.value?.last_error
      : ''
  )
  || ''
))
const primaryDisabled = computed(() => {
  if (busy.value) return true
  if (isRunning.value) return encodedStatus.value?.phase === 'restoring-pcm'
  if (isFaulted.value) return false
  if (!props.proEnabled) return false
  return !!startBlockingReason.value
})
const primaryLabel = computed(() => {
  if (busy.value) return isRunning.value || isFaulted.value ? '正在恢复…' : '正在启动…'
  if (isRunning.value) return '停止上混'
  if (isFaulted.value) return '恢复 PCM'
  if (!props.proEnabled) return '专业版解锁'
  return probing.value ? '正在检查…' : '启动上混'
})
const prefillPercent = computed(() => {
  const status = encodedStatus.value
  return status?.prefill_target_bursts
    ? Math.min(100, Math.round(status.prefill_actual_bursts / status.prefill_target_bursts * 100))
    : 0
})
const activeTransportLabel = computed(() => {
  if (!encodedPhaseActive.value) return '多声道 PCM'
  const activeCodec = encodedStatus.value?.codec ?? effectiveCodec.value
  return activeCodec ? codecName(activeCodec) : 'HDMI 源码'
})
const recoveryLabel = computed(() => {
  if (!encodedPhaseActive.value) return '系统旁路'
  const pauseBytes = encodedStatus.value?.output_pause_bytes ?? 0
  return pauseBytes > 0 ? `${formatBytes(pauseBytes)} pause` : '正常'
})

function codecName(value: EncodedAudioCodec) {
  if (value === 'eac3') return 'Dolby Digital Plus'
  return value === 'ac3' ? 'AC-3' : 'DTS Core'
}
function outputModeAvailable(value: AudioOutputMode) {
  if (value === 'auto') {
    if (lpcmCompatible.value) return true
    if (!encodedDeviceCompatible.value) return false
    if (!encodedCapabilities.value || !encoderAvailability.value) return true
    return automaticCodec.value !== null
  }
  if (value === 'lpcm') return lpcmCompatible.value
  if (!encodedDeviceCompatible.value) return false
  if (!encodedCapabilities.value || !encoderAvailability.value) return true
  return codecAvailable(value)
}
function formatBytes(bytes: number) {
  return bytes < 1024 ? `${bytes} B` : `${(bytes / 1024).toFixed(1)} KB`
}
function selectDefaultProfile() {
  if (audition.value) return
  const options = eligibleProfiles.value
  if (profileId.value && options.some((profile) => profile.id === profileId.value)) return
  profileId.value = options.find(
    (profile) => profile.id === props.preferredProfileId,
  )?.id ?? ''
}
function selectDefaultCaptureSource() {
  const options = windowsCaptureOptions.value
  if (options.some((output) => output.id === captureDeviceId.value)) return
  captureDeviceId.value = options.find((output) => output.is_default)?.id ?? options[0]?.id ?? ''
}
function buildUpmixConfig(): UpmixConfig {
  const output = props.selectedOutput
  const profile = selectedControlProfile.value
  const saved = profile?.upmix_config
  if (saved?.mode === mode.value) {
    return {
      ...saved,
      sample_rate: transport.value === 'encoded' ? 48_000 : output?.sample_rate ?? 48_000,
      lfe_enabled: !physicalFiveZero.value && outputLayout.value === 6 && lfeEnabled.value,
      hf_restore_enabled: hfRestoreEnabled.value,
    }
  }
  const values = {
    music: [-3, -6, 0.72, 0.62, -4],
    cinema: [0, -5, 0.90, 0.55, -5],
    ambient: [-6, -3, 0.45, 0.82, -5],
  }[mode.value]
  return {
    sample_rate: transport.value === 'encoded' ? 48_000 : output?.sample_rate ?? 48_000,
    fft_size: 2048,
    mode: mode.value,
    center_gain_db: values[0],
    surround_gain_db: values[1],
    center_focus: values[2],
    ambience: values[3],
    lfe_enabled: !physicalFiveZero.value && outputLayout.value === 6 && lfeEnabled.value,
    hf_restore_enabled: hfRestoreEnabled.value,
    lfe_gain_db: -10,
    lfe_cutoff_hz: 100,
    output_gain_db: values[4],
  }
}
async function probeEncodedPath() {
  const generation = ++probeGeneration
  encodedCapabilities.value = null
  probing.value = false
  localError.value = ''
  if (transport.value !== 'encoded' || !props.selectedOutput) return
  probing.value = true
  try {
    const [capabilities, availability] = await Promise.all([
      getEncodedAudioCapabilities(props.selectedOutput.id),
      encoderAvailability.value ? Promise.resolve(encoderAvailability.value) : probeEncodedAudioEncoders(),
    ])
    if (generation !== probeGeneration) return
    encodedCapabilities.value = capabilities
    encoderAvailability.value = availability
  } catch (error) {
    if (generation === probeGeneration) localError.value = error instanceof Error ? error.message : String(error)
  } finally {
    if (generation === probeGeneration) probing.value = false
  }
}
let runtimeRequest = 0
async function refreshRuntime() {
  const request = runtimeRequest
  const outputId = props.selectedOutput?.id
  try {
    const [stream, status] = await Promise.all([
      getEncodedStreamingStatus(),
      props.selectedOutput ? getEqStatus(props.selectedOutput.id) : Promise.resolve(null),
    ])
    if (request !== runtimeRequest || outputId !== props.selectedOutput?.id) return
    runtimeRequest++
    encodedStatus.value = stream
    eqStatus.value = status
  } catch (error) {
    if (isRunning.value) localError.value = error instanceof Error ? error.message : String(error)
  }
}
async function start(once = false, dailyPlayback = true) {
  const output = props.selectedOutput
  if (!output || blockingReason(once || safetyConfirmed.value)) return
  runtimeRequest++
  requestPreview()
  busy.value = true
  emit('active-change', true)
  localError.value = ''
  try {
    if (transport.value === 'encoded') {
      const codec = effectiveCodec.value
      if (!codec) throw new Error('没有可用的 HDMI 源码编码与传输格式')
      // A null Mac source resolves the current default at start, even if the
      // system changed devices since this view last refreshed.
      const captureDevice = platformCapabilities.platform === 'windows'
        ? captureDeviceId.value : captureSource.value || null
      encodedStatus.value = await startEncodedStreaming(
        profileId.value || null, output.id, codec, buildUpmixConfig(), true,
        audition.value, captureDevice, dailyPlayback && !audition.value,
      )
      safetyConfirmed.value = false
    } else {
      eqStatus.value = await startPcmUpmix(
        profileId.value || null, output.id, buildUpmixConfig(),
      )
    }
    emit('changed')
    await refreshRuntime()
  } catch (error) {
    localError.value = error instanceof Error ? error.message : String(error)
    await refreshRuntime()
  } finally {
    safetyConfirmed.value = false
    busy.value = false
    emit('active-change', isRunning.value)
  }
}
async function stop() {
  runtimeRequest++
  busy.value = true
  localError.value = ''
  try {
    if (encodedPhaseActive.value || isFaulted.value) {
      encodedStatus.value = await stopEncodedStreaming()
    }
    else await setCorrectionEnabled(false)
    emit('changed')
    await refreshRuntime()
  } catch (error) {
    localError.value = error instanceof Error ? error.message : String(error)
  } finally {
    busy.value = false
  }
}
function primaryAction() {
  if (isRunning.value || isFaulted.value) void stop()
  else void start()
}

watch(
  () => [
    props.selectedOutput?.id,
    props.outputs,
    props.profiles,
    props.preferredProfileId,
    props.physicalLayout,
    outputMode.value,
  ],
  () => {
    selectDefaultProfile()
    selectDefaultCaptureSource()
  },
  { immediate: true, deep: true },
)
watch(() => props.preferredProfileId, (preferred) => {
  if (audition.value) return
  profileId.value = eligibleProfiles.value.some((profile) => profile.id === preferred)
    ? preferred
    : ''
}, { flush: 'sync' })
watch(selectedControlProfile, (profile) => {
  mode.value = profile?.upmix_config?.mode ?? 'music'
  lfeEnabled.value = !physicalFiveZero.value && (profile?.upmix_config?.lfe_enabled ?? false)
  hfRestoreEnabled.value = profile?.upmix_config?.hf_restore_enabled ?? false
  safetyConfirmed.value = false
}, { immediate: true })
watch(physicalFiveZero, (disabled) => {
  lfeEnabled.value = disabled
    ? false
    : selectedControlProfile.value?.upmix_config?.lfe_enabled ?? false
  safetyConfirmed.value = false
})
watch([profileId, () => props.selectedOutput?.id], () => { audition.value = null })
watch(audition, value => {
  if (!value) captureSource.value = ''
})
watch(() => props.selectedOutput?.id, () => {
  profileId.value = ''
  captureSource.value = ''
  captureDeviceId.value = ''
  eqStatus.value = null
  void refreshRuntime()
}, { flush: 'sync' })
watch(() => defaultOutput.value?.id, () => {
  if (macEncoded.value && !captureSource.value && !isRunning.value) safetyConfirmed.value = false
})
watch([outputMode, mode, lfeEnabled, hfRestoreEnabled, audition, captureSource, captureDeviceId], () => {
  safetyConfirmed.value = false
  localError.value = ''
})
watch(() => props.selectedOutput?.id, () => {
  safetyConfirmed.value = false
  lfeEnabled.value = !physicalFiveZero.value
    && (selectedControlProfile.value?.upmix_config?.lfe_enabled ?? false)
  hfRestoreEnabled.value = selectedControlProfile.value?.upmix_config?.hf_restore_enabled ?? false
})
watch([transport, () => props.selectedOutput?.id], () => void probeEncodedPath(), { immediate: true })
watch(phaseLabel, (label) => emit('status-change', label), { immediate: true })
watch(isRunning, (active) => emit('active-change', active), { immediate: true })
watch(() => playingLayout.value ? props.selectedOutput?.id ?? null : null, (device) => {
  if (device) localError.value = ''
  monitorOutput(device)
}, { immediate: true })

onMounted(() => {
  void refreshRuntime()
  pollTimer = window.setInterval(() => { if (!busy.value) void refreshRuntime() }, 750)
})
onUnmounted(() => {
  if (pollTimer !== null) window.clearInterval(pollTimer)
  monitorOutput(null)
})

async function prepareAudition(device: string, preset: string, cuts: AuditionCuts, source = '') {
  const selected = ({ music: 'music', movie: 'cinema', ambience: 'ambient' } as const)[preset as 'music' | 'movie' | 'ambience']
  if (!selected || busy.value || isRunning.value || isFaulted.value || props.selectedOutput?.id !== device)
    throw new Error('当前无法准备试听')
  if (source && !sourceOptions.value.some(o => o.id === source)) throw new Error('立体声来源需要独立的 48 kHz 双声道输出')
  localError.value = ''
  profileId.value = ''
  safetyConfirmed.value = false
  await nextTick()
  if (transport.value !== 'encoded' || props.selectedOutput?.id !== device) throw new Error('需要 HDMI 码流输出')
  outputMode.value = 'ac3'
  mode.value = selected
  requestPreview()
  lfeEnabled.value = false
  captureSource.value = source
  if (platformCapabilities.platform === 'windows') captureDeviceId.value = source
  // An audition with no EQ cuts still needs the unaltered test signal.
  audition.value = cuts
  return { device, source: currentSource.value, preset, cuts, requires_confirmation: true, lfe: false, started: false }
}
async function prepareSurround() {
  if (busy.value || isRunning.value) {
    return { outputMode: outputMode.value, requires_confirmation: true, started: false }
  }
  outputMode.value = 'auto'
  safetyConfirmed.value = false
  localError.value = ''
  await nextTick()
  requestPreview()
  return { outputMode: 'auto', requires_confirmation: true, started: false }
}
defineExpose({
  prepareAudition,
  prepareSurround,
  playingLayout,
  targetLayout,
  transport,
  transportReady,
  lfeEnabled,
  hfRestoreEnabled,
})

useLocalControl({
  panel: () => ({
    device: props.selectedOutput?.id, codec: effectiveCodec.value ?? 'ac3', lfe: lfeEnabled.value,
    preset: { music: 'music', cinema: 'movie', ambient: 'ambience' }[mode.value],
    source: currentSource.value,
    cuts: audition.value, confirmed: safetyConfirmed.value, busy: busy.value,
    blocked: startBlockingReason.value, error: localError.value,
  }),
  'upmix.start': ({ device, preset, source = '', confirm_low_volume }) => {
    const selected = { music: 'music', movie: 'cinema', ambience: 'ambient' }[preset]
    const expectedSource = platformCapabilities.platform === 'windows' ? captureDeviceId.value : captureSource.value
    if (transport.value !== 'encoded' || props.selectedOutput?.id !== device || !selected || selected !== mode.value || source !== expectedSource)
      throw new Error('请在首页选中匹配的 HDMI 设备和上混预设')
    const once = confirm_low_volume === true
    const reason = blockingReason(once || safetyConfirmed.value)
    if (busy.value || isRunning.value || isFaulted.value || reason)
      throw new Error(reason || '请检查上混状态')
    void start(once, false)
    return { accepted: true, device, preset, codec: effectiveCodec.value ?? 'ac3', lfe: lfeEnabled.value }
  },
})
</script>

<style scoped>
.room-section .section-label { margin: 0; }
.room-section .room-empty { color: var(--muted); font-weight: 400; }
.signal-path {
  display: flex;
  gap: 9px;
  align-items: center;
  font-size: 13px;
  color: var(--ink-soft);
}
.signal-path span {
  overflow: hidden;
  white-space: nowrap;
  text-overflow: ellipsis;
}
.signal-path svg {
  flex: 1 0 24px;
  height: 12px;
  width: 28px;
  fill: none;
  stroke: var(--accent);
  stroke-width: 1.4;
}
.source-hint, .fade-note {
  margin: 5px 0 0;
  color: var(--muted);
  font-size: 12px;
  line-height: 1.45;
}
.fade-note { margin: 6px 0; }

.upmix-console {
  --ink: var(--metro-text, #102a43);
  --ink-soft: #294b68;
  --muted: var(--metro-muted, #526a82);
  --accent: var(--metro-accent, #0a64c8);
  --accent-strong: var(--metro-accent-hover, #0757ae);
  --accent-pressed: var(--metro-accent-pressed, #06498f);
  --accent-soft: var(--metro-accent-soft, #e7f1fb);
  --line: var(--metro-border, #c5d2e0);
  --line-strong: var(--metro-border-strong, #8ea5bc);
  --danger: var(--metro-error, #b42318);
  box-sizing: border-box;
  container-type: inline-size;
  display: flex;
  flex: 1 1 auto;
  flex-direction: column;
  min-width: 0;
  min-height: min(584px, calc(100vh - 200px));
  padding: 0;
  overflow: visible;
  color: var(--ink);
  font-family: "Segoe UI Variable Text", "Segoe UI", "Microsoft YaHei UI",
    -apple-system, BlinkMacSystemFont, "PingFang SC", sans-serif;
  font-size: 13px;
  font-variant-numeric: tabular-nums;
  line-height: 1.4;
  -webkit-font-smoothing: antialiased;
}
.upmix-console *,
.upmix-console *::before,
.upmix-console *::after { box-sizing: border-box; }

.signal-route {
  position: relative;
  display: grid;
  flex: none;
  grid-template-columns: minmax(44px, 56px) minmax(0, 1fr) minmax(84px, 92px) minmax(0, 1fr) minmax(44px, 56px);
  align-items: start;
  width: min(300px, 100%);
  height: 64px;
  padding: 0 0 14px;
  border-bottom: 1px solid var(--line);
  text-align: center;
}
.route-node { grid-row: 1; min-width: 0; text-align: center; }
.route-input { grid-column: 1; }
.route-core {
  display: flex;
  grid-column: 3;
  grid-row: 1;
  flex-direction: column;
  align-items: stretch;
  min-width: 0;
  margin: 0;
  text-align: center;
}
.route-output { grid-column: 5; }
.route-node span,
.route-core > span:first-child {
  display: block;
  color: #465366;
  font-size: 12px;
  font-weight: 500;
  line-height: 16px;
  text-align: center;
}
.route-node strong {
  display: block;
  margin-top: 5px;
  color: var(--ink);
  font-size: 13px;
  font-weight: 500;
  line-height: 18px;
  white-space: nowrap;
}
.route-arrow {
  position: absolute;
  top: 33px;
  z-index: 1;
  display: block;
  width: 7.6%;
  height: 1px;
  background: #858b96;
  pointer-events: none;
  transform: translateY(-50%);
}
.route-arrow-in { left: 20.9%; }
.route-arrow-out { right: 20.1%; }
.route-arrow.active {
  background: var(--accent);
}

.select-wrap {
  position: relative;
  display: block;
  width: 100%;
  min-width: 0;
}
.route-mode-select { height: 28px; margin-top: 4px; }
.upmix-console .select-wrap select {
  display: block;
  width: 100%;
  min-width: 0;
  height: 28px;
  min-height: 28px;
  margin: 0;
  padding: 0 30px 0 11px;
  border: 1px solid var(--line-strong);
  border-radius: 0;
  outline: 0;
  appearance: none;
  -webkit-appearance: none;
  background: var(--metro-surface, #fff);
  color: var(--ink);
  font-family: inherit;
  font-size: 14px;
  font-weight: 500;
  line-height: 26px;
  text-align: left;
  text-overflow: ellipsis;
  transition: border-color .16s ease, background-color .16s ease;
}
.upmix-console .select-wrap select:hover:not(:disabled) { border-color: var(--accent); }
.upmix-console .select-wrap select:focus-visible {
  border-color: var(--accent);
  outline: 2px solid var(--accent);
  outline-offset: 1px;
}
.upmix-console .select-wrap select:disabled {
  background: var(--metro-subtle, #edf3f8);
  color: #70869c;
  cursor: not-allowed;
  opacity: 1;
}
.select-chevron {
  position: absolute;
  top: 50%;
  right: 9px;
  width: 12px;
  height: 12px;
  fill: none;
  stroke: var(--ink);
  stroke-linecap: square;
  stroke-linejoin: miter;
  stroke-width: 2;
  pointer-events: none;
  transform: translateY(-50%);
}
.select-wrap:has(select:disabled) .select-chevron { opacity: .42; }
.upmix-console .route-mode-select select {
  padding: 0 22px;
  color: var(--ink);
  font-size: 13px;
  line-height: 26px;
  text-align: center;
  text-align-last: center;
}
.upmix-console .route-mode-select select option { text-align: center; }
.route-mode-select .select-chevron {
  right: 8px;
  width: 11px;
  height: 11px;
  stroke-width: 2.2;
}

.room-section,
.output-mode-section,
.audio-source-section { flex: none; min-width: 0; }
.room-section {
  padding: 13px 0 18px;
  border-bottom: 1px solid var(--line);
}
.field-label {
  display: block;
  min-width: 0;
  margin: 0;
  color: var(--ink);
}
.field-label > span:first-child {
  display: block;
  margin-bottom: 10px;
  color: var(--ink);
  font-size: 14px;
  font-weight: 500;
  line-height: 18px;
}

.output-mode-section {
  padding: 12px 0 20px;
  border-bottom: 1px solid var(--line);
}
.section-label {
  display: flex;
  align-items: baseline;
  justify-content: space-between;
  gap: 10px;
  min-width: 0;
  margin-bottom: 12px;
  line-height: 18px;
}
.section-label > span {
  flex: none;
  color: var(--ink);
  font-size: 14px;
  font-weight: 500;
}
.section-label small {
  min-width: 0;
  overflow: hidden;
  color: #2e3543;
  font-size: 12px;
  font-weight: 400;
  line-height: 18px;
  text-align: right;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.output-mode-picker {
  display: grid;
  grid-template-columns: 96fr 95fr 96fr 96fr 89fr;
  width: 100%;
  min-width: 0;
  height: 28px;
  overflow: hidden;
  border-radius: 0;
  background: var(--metro-surface, #fff);
}
.output-mode-picker button {
  position: relative;
  min-width: 0;
  height: 28px;
  margin: 0;
  padding: 0 4px;
  overflow: hidden;
  border: 1px solid var(--line);
  border-radius: 0;
  background: var(--metro-surface, #fff);
  color: var(--ink);
  font-family: inherit;
  font-size: 14px;
  font-weight: 500;
  line-height: 26px;
  text-align: center;
  text-overflow: ellipsis;
  white-space: nowrap;
  cursor: pointer;
  transition: background-color .15s ease, border-color .15s ease, color .15s ease, opacity .15s ease;
}
.output-mode-picker button + button { margin-left: -1px; }
.output-mode-picker button:hover:not(:disabled) { background: var(--accent-soft); }
.output-mode-picker button.active {
  z-index: 1;
  border-color: var(--accent);
  background: var(--accent);
  color: #fff;
}
.output-mode-picker button.active:hover:not(:disabled) { background: var(--accent-strong); }
.output-mode-picker button:focus-visible {
  z-index: 2;
  outline: 2px solid var(--accent);
  outline-offset: -3px;
}
.output-mode-picker button.unavailable:not(.active) {
  background: #f3f6f9;
  color: #7b8fa4;
}
.output-mode-picker button:disabled {
  cursor: not-allowed;
}
.output-mode-picker button:disabled:not(.active) { opacity: .55; }

.audio-source-section { padding: 12px 0 13px; }
.audio-source-row {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 10px;
  min-width: 0;
  margin: 0;
  color: var(--ink);
  font-size: 14px;
  font-weight: 500;
  line-height: 18px;
}
.audio-source-row > span:first-child { flex: none; }
.audio-source-select {
  flex: 0 1 220px;
  width: 220px;
  max-width: calc(100% - 90px);
}

.quality-options { flex: none; min-width: 0; }
.quality-option {
  position: relative;
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
  width: 100%;
  height: 45px;
  margin: 0;
  padding: 0;
  border-bottom: 1px solid var(--line);
  color: var(--ink);
  font-size: 14px;
  font-weight: 500;
  line-height: 18px;
  cursor: pointer;
  user-select: none;
}
.quality-option > span:first-child {
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.switch-control {
  position: relative;
  display: block;
  flex: none;
  width: 40px;
  height: 22px;
}
.switch-control input {
  position: absolute;
  z-index: 1;
  inset: 0;
  width: 100%;
  height: 100%;
  margin: 0;
  cursor: pointer;
  opacity: 0;
}
.switch-control input:disabled { cursor: not-allowed; }
.switch-track {
  position: absolute;
  inset: 0;
  display: block;
  border: 1px solid var(--line-strong);
  border-radius: 0;
  background: #e5ebf1;
  transition: background-color .16s ease, border-color .16s ease, opacity .16s ease;
}
.switch-track::after {
  position: absolute;
  top: 2px;
  left: 2px;
  width: 16px;
  height: 16px;
  border: 1px solid #aebfd0;
  border-radius: 0;
  background: var(--metro-surface, #fff);
  content: "";
  transition: transform .16s ease, border-color .16s ease;
}
.switch-control input:checked + .switch-track {
  border-color: var(--accent);
  background: var(--accent);
}
.switch-control input:checked + .switch-track::after {
  border-color: transparent;
  transform: translateX(18px);
}
.switch-control input:focus-visible + .switch-track {
  outline: 2px solid var(--accent);
  outline-offset: 1px;
}
.switch-control input:disabled + .switch-track { opacity: .5; }
.quality-option:has(input:disabled) { cursor: not-allowed; }

.priming-progress {
  flex: none;
  margin-top: 10px;
  padding: 9px 10px;
  border: 1px solid var(--line);
  border-radius: 0;
  background: var(--metro-subtle, #edf3f8);
}
.priming-progress > div:first-child {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  color: var(--ink-soft);
  font-size: 12px;
  font-weight: 500;
}
.priming-progress strong { color: var(--ink); font-weight: 600; }
.upmix-console .progress-track {
  height: 4px;
  margin-top: 7px;
  overflow: hidden;
  border-radius: 0;
  background: #cbd8e6;
}
.upmix-console .progress-track i {
  display: block;
  height: 100%;
  border-radius: inherit;
  background: var(--accent);
  transition: width .2s ease;
}
.live-diagnostics {
  display: grid;
  flex: none;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: 1px;
  margin-top: 10px;
  overflow: hidden;
  border: 1px solid var(--line);
  border-radius: 0;
  background: var(--line);
}
.live-diagnostics span {
  min-width: 0;
  padding: 8px 10px;
  background: var(--metro-subtle, #edf3f8);
}
.live-diagnostics small,
.live-diagnostics strong { display: block; }
.live-diagnostics small {
  color: var(--muted);
  font-size: 10px;
  line-height: 1.3;
}
.live-diagnostics strong {
  margin-top: 2px;
  overflow: hidden;
  color: var(--ink);
  font-size: 12px;
  font-weight: 600;
  line-height: 1.35;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.readiness-list {
  display: flex;
  flex: none;
  flex-wrap: wrap;
  gap: 5px 12px;
  margin-top: 10px;
}
.readiness-list span {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  color: var(--muted);
  font-size: 11px;
  line-height: 1.45;
}
.readiness-list i {
  display: block;
  flex: none;
  width: 5px;
  height: 5px;
  background: #a8b8c8;
}
.readiness-list span.ready { color: var(--ink-soft); }
.readiness-list span.ready i { background: var(--accent); }

.bottom-controls {
  display: flex;
  flex: none;
  flex-direction: column;
  margin-top: auto;
  padding-bottom: 15px;
}
.audition-note {
  display: flex;
  align-items: flex-start;
  justify-content: space-between;
  gap: 8px;
  margin: 0 0 10px;
  color: var(--ink-soft);
  font-size: 12px;
  line-height: 1.5;
}
.audition-note span { min-width: 0; overflow-wrap: anywhere; }
.audition-note button {
  flex: none;
  padding: 0 2px;
  border: 0;
  background: transparent;
  color: var(--accent);
  font-family: inherit;
  font-size: 12px;
  font-weight: 600;
}
.audition-note button:hover:not(:disabled) { color: var(--accent-strong); }
.audition-note button:disabled { cursor: not-allowed; opacity: .45; }
.console-error {
  margin: 0 0 10px;
  padding: 8px 10px;
  border: 1px solid #e5bbb5;
  border-left: 3px solid var(--danger);
  border-radius: 0;
  background: #fdf4f2;
  color: var(--danger);
  font-size: 12px;
  line-height: 1.5;
}
.safety-confirmation {
  display: flex;
  align-self: flex-start;
  align-items: center;
  gap: 9px;
  margin: 0;
  padding-left: 2px;
  color: var(--ink);
  font-size: 14px;
  font-weight: 400;
  line-height: 20px;
  cursor: pointer;
  user-select: none;
}
.check-control {
  position: relative;
  display: block;
  flex: none;
  width: 16px;
  height: 16px;
}
.check-control input {
  position: absolute;
  z-index: 1;
  inset: 0;
  width: 100%;
  height: 100%;
  margin: 0;
  cursor: pointer;
  opacity: 0;
}
.check-box {
  position: absolute;
  inset: 0;
  display: grid;
  place-items: center;
  border: 1px solid var(--line-strong);
  border-radius: 0;
  background: var(--metro-surface, #fff);
  transition: border-color .15s ease, background-color .15s ease;
}
.check-box svg {
  width: 12px;
  height: 12px;
  fill: none;
  opacity: 0;
  stroke: #fff;
  stroke-linecap: square;
  stroke-linejoin: miter;
  stroke-width: 2.1;
  transform: scale(.7);
  transition: opacity .15s ease, transform .15s ease;
}
.check-control input:checked + .check-box {
  border-color: var(--accent);
  background: var(--accent);
}
.check-control input:checked + .check-box svg { opacity: 1; transform: scale(1); }
.check-control input:focus-visible + .check-box {
  outline: 2px solid var(--accent);
  outline-offset: 1px;
}
.check-control input:disabled + .check-box { opacity: .5; }
.safety-confirmation:has(input:disabled) { cursor: not-allowed; }
.safety-confirmation:has(input:disabled) > span:last-child { opacity: .58; }
.power-button {
  display: flex;
  width: 100%;
  height: 36px;
  align-items: center;
  justify-content: center;
  margin-top: 11px;
  padding: 0 14px;
  border: 0;
  border-radius: 0;
  background: var(--accent);
  color: #fff;
  font-family: inherit;
  font-size: 16px;
  font-weight: 500;
  line-height: 1.2;
  transition: background-color .16s ease, opacity .16s ease;
}
.power-button:hover:not(:disabled) { background: var(--accent-strong); }
.power-button:active:not(:disabled) { background: var(--accent-pressed); }
.power-button:focus-visible {
  outline: 2px solid var(--accent-pressed);
  outline-offset: 2px;
}
.power-button:disabled {
  background: #dce8f5;
  color: #637d9a;
  cursor: not-allowed;
}
.power-button.stop { background: #294b68; }
.power-button.stop:hover:not(:disabled) { background: #1d3a55; }
.power-button.stop:disabled {
  background: #294b68;
  color: #fff;
  opacity: .58;
}

@media (max-height: 710px) {
  .room-section, .output-mode-section, .audio-source-section { padding-block: 9px; }
  .field-label > span:first-child, .output-mode-section .section-label { margin-bottom: 6px; }
  .quality-option { height: 39px; }
  .bottom-controls { padding-bottom: 0; }
}
@container (max-width: 280px) {
  .output-mode-picker button { padding-inline: 2px; font-size: 13px; }
}
@container (max-width: 220px) {
  .route-arrow { display: none; }
  .upmix-console .route-mode-select select { padding-inline: 18px; }
  .section-label { gap: 6px; }
  .audio-source-row { gap: 6px; }
  .audio-source-select { max-width: calc(100% - 82px); }
}
@media (prefers-reduced-motion: reduce) {
  .upmix-console .select-wrap select,
  .switch-track,
  .switch-track::after,
  .check-box,
  .check-box svg,
  .output-mode-picker button,
  .power-button,
  .progress-track i { transition: none; }
}
</style>
