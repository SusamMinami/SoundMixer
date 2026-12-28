<template>
  <section class="upmix-console" :class="{ running: isRunning, faulted: isFaulted }">
    <div class="signal-route" aria-label="立体声经过实时上混后输出到环绕声场">
      <div><span>输入</span><strong>2.0</strong></div>
      <span class="route-line" :class="{ active: isRunning }" aria-hidden="true"><i></i><i></i><i></i></span>
      <div class="route-core"><span>上混引擎</span><strong>{{ selectedModeName }}</strong></div>
      <span class="route-line" :class="{ active: isRunning }" aria-hidden="true"><i></i><i></i><i></i></span>
      <div>
        <span>输出</span>
        <strong>{{ outputLayout === 4 ? '4.0' : '5.1' }}</strong>
      </div>
    </div>

    <div class="configuration-grid">
      <label>
        <span>房间校正叠加（可选）</span>
        <select v-model="profileId" @change="requestPreview" :disabled="busy || isRunning">
          <option value="">纯上混 · 不叠加校正</option>
          <option v-for="profile in eligibleProfiles" :key="profile.id" :value="profile.id">
            {{ profile.name }} · {{ profile.channel_count === 4 ? '4.0' : '5.1' }}
          </option>
        </select>
      </label>
      <div class="transport-field">
        <span>输出路径</span>
        <strong>{{ transportLabel }}</strong>
        <small>{{ transportDetail }}</small>
      </div>
    </div>

    <div class="output-mode-section">
      <div class="section-label">
        <span>输出方案</span>
        <small>{{ outputModeResolutionLabel }}</small>
      </div>
      <div class="output-mode-picker" role="group" aria-label="输出方案">
        <button
          v-for="option in outputModeOptions"
          :key="option.id"
          type="button"
          :class="{ active: outputMode === option.id, unavailable: !outputModeAvailable(option.id) }"
          :disabled="busy || isRunning"
          :aria-pressed="outputMode === option.id"
          @click="outputMode = option.id"
        >
          <strong>{{ option.name }}</strong><span>{{ option.detail }}</span>
        </button>
      </div>
    </div>

    <fieldset class="preset-picker" :disabled="busy || isRunning || transport === 'unavailable'">
      <legend>声场预设</legend>
      <button
        v-for="preset in presets"
        :key="preset.id"
        type="button"
        :class="{ active: mode === preset.id }"
        @click="mode = preset.id; requestPreview()"
      >
        <strong>{{ preset.name }}</strong><span>{{ preset.short }}</span>
      </button>
    </fieldset>

    <label v-if="selectedOutput && outputLayout === 6 && transport !== 'unavailable'" class="safety-confirmation bass-option">
      <input v-model="lfeEnabled" type="checkbox" :disabled="busy || isRunning">
      <span>
        <strong>从立体声提取低频到低音炮（LFE）</strong>
        <small>主声道仍保留低频。若转码器已管理低音，请保持关闭。</small>
      </span>
    </label>

    <label v-if="selectedOutput && transport !== 'unavailable'" class="safety-confirmation bass-option">
      <input v-model="hfRestoreEnabled" type="checkbox" :disabled="busy || isRunning">
      <span>
        <strong>启用码率提升（高频修复）</strong>
              <small>针对码率一般的网络音源，用神经网络预测并补回缺失的高频泛音与空气感，改善细节；不还原原始信息。</small>
      </span>
    </label>

    <div v-if="transport === 'encoded'" class="encoded-options">
      <label v-if="platformCapabilities.platform === 'windows'" class="capture-source">
        <span>Windows 立体声源</span>
        <select v-model="captureDeviceId" :disabled="busy || isRunning">
          <option value="">请选择独立的 48 kHz 输出端点</option>
          <option v-for="output in windowsCaptureOptions" :key="output.id" :value="output.id">
            {{ output.name }} · {{ output.sample_rate / 1000 }} kHz
          </option>
        </select>
        <small>先把 Windows 或播放器的声音路由到此端点；它不能与目标 HDMI 相同，推荐使用虚拟声卡。</small>
      </label>
      <template v-else>
        <label class="console-intro">
          立体声来源
          <select v-model="captureSource" :disabled="busy || isRunning">
            <option value="">与 HDMI 输出相同</option>
            <option v-for="o in sourceOptions" :key="o.id" :value="o.id">{{ o.name }}</option>
          </select>
        </label>
        <p v-if="captureSource" class="console-intro">请将播放应用或 Mac 的输出设为「{{ captureSource }}」，停止上混后恢复原输出。</p>
        <p v-else-if="transportReady && selectedOutput && !selectedOutput.is_default && !isRunning" class="console-intro">
          请将播放应用或 Mac 的输出设为「{{ selectedOutput.name }}」，上混只处理发往此设备的声音。
        </p>
      </template>
      <p v-if="cutLabels" class="console-intro">
        临时试听 · {{ cutLabels }}
        <button type="button" :disabled="busy || isRunning" @click="audition = null">清除</button>
      </p>
      <label class="safety-confirmation">
        <input v-model="safetyConfirmed" type="checkbox" :disabled="busy || isRunning">
        <span>
          <strong>我已将功放音量调低</strong>
          <small>启动会短暂独占 HDMI，停止或连续欠载时自动恢复 PCM。</small>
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

    <div v-else class="readiness-list">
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

    <p v-if="visibleError" class="console-error" role="alert">{{ visibleError }}</p>

    <div class="console-actions">
      <button
        v-if="selectedControlProfile"
        type="button"
        class="details-button"
        :disabled="busy || isRunning"
        @click="emit('edit-profile', profileId)"
      >
        调整详细参数
      </button>
      <span v-else class="uncorrected-label">校正可选</span>
      <button
        type="button"
        class="power-button"
        :class="{ stop: isRunning }"
        :disabled="primaryDisabled"
        @click="primaryAction"
      >
        <svg viewBox="0 0 24 24" aria-hidden="true">
          <path d="M12 3v9M6.3 6.7a8 8 0 1 0 11.4 0" />
        </svg>
        {{ primaryLabel }}
      </button>
    </div>

    <p v-if="transport === 'encoded'" class="prototype-note">
      {{ encodedPrototypeNote }}
    </p>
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
import { setStreamingAudio } from '../stores/audioActivity'
import { platformCapabilities } from '../stores/platform'

const props = defineProps<{
  outputs: AudioOutputDevice[]
  selectedOutput: AudioOutputDevice | null
  profiles: SavedProfileSummary[]
  preferredProfileId: string
  proEnabled: boolean
}>()
const emit = defineEmits<{
  changed: []
  'edit-profile': [profileId: string]
  'status-change': [label: string]
  'active-change': [active: boolean]
  'preview-layout': [layout: '4.0' | '5.1']
}>()
const profileId = ref('')
const mode = ref<UpmixMode>('music')
const outputMode = ref<AudioOutputMode>('auto')
const captureDeviceId = ref('')
const lfeEnabled = ref(false)
const hfRestoreEnabled = ref(false)
const captureSource = ref('')
const sourceOptions = computed(() => props.outputs.filter(o =>
  o.id !== props.selectedOutput?.id && o.channels === 2 && o.sample_rate === 48000))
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

const presets: Array<{ id: UpmixMode; name: string; short: string }> = [
  { id: 'music', name: '音乐', short: '保持左右声像' },
  { id: 'cinema', name: '电影', short: '稳定对白中置' },
  { id: 'ambient', name: '氛围', short: '增强空间包围' },
]
const outputModeOptions: Array<{ id: AudioOutputMode; name: string; detail: string }> = [
  { id: 'auto', name: '自动', detail: '按音质优先' },
  { id: 'lpcm', name: '多声道 LPCM', detail: '无损 · 首选' },
  { id: 'eac3', name: 'Dolby Digital Plus', detail: '1024 kbps' },
  { id: 'dts-core', name: 'DTS Core', detail: '1411.2 kbps' },
  { id: 'ac3', name: 'AC-3', detail: '640 kbps' },
]

const automaticCodecPriority: EncodedAudioCodec[] = ['eac3', 'dts-core', 'ac3']
const explicitCodec = computed<EncodedAudioCodec | null>(() => (
  outputMode.value === 'eac3' || outputMode.value === 'dts-core' || outputMode.value === 'ac3'
    ? outputMode.value
    : null
))
const explicitEncodedMode = computed(() => explicitCodec.value !== null)
const eligibleProfiles = computed(() => {
  const output = props.selectedOutput
  if (!output) return []
  if (explicitEncodedMode.value) {
    if (platformCapabilities.platform === 'windows') return []
    return props.profiles.filter((profile) => profile.channel_count === 6)
  }
  return props.profiles.filter((profile) => (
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
  ))
})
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
const targetLayout = computed(() => outputLayout.value === 4 ? '4.0' : '5.1')
function requestPreview() {
  emit('preview-layout', targetLayout.value)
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
const selectedModeName = computed(
  () => presets.find((preset) => preset.id === mode.value)?.name ?? '音乐',
)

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
const transportLabel = computed(() => {
  if (transport.value === 'pcm') {
    return platformCapabilities.platform === 'windows' ? 'Equalizer APO 多声道' : 'Core Audio 多声道 PCM'
  }
  if (transport.value === 'encoded') {
    return effectiveCodec.value ? `${codecName(effectiveCodec.value)} HDMI 源码` : '正在选择 HDMI 源码'
  }
  return '等待兼容输出'
})
const transportDetail = computed(() => {
  const correction = selectedControlProfile.value ? '叠加房间校正' : '纯上混'
  if (transport.value === 'pcm') return `${correction}，原生多声道内容自动旁路`
  if (transport.value === 'encoded') return `${correction} → 5.1 编码 → IEC 61937`
  return '当前输出无法承载 4.0/5.1 上混'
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
const encodedPrototypeNote = computed(() => (
  platformCapabilities.platform === 'windows'
    ? 'Windows 使用 WASAPI loopback → FFmpeg → IEC 61937；目标 HDMI 会被独占，商业分发仍需授权编码器。'
    : '当前源码路径使用本机 FFmpeg 编码器；商业分发仍需替换为获得授权的编码器。'
))
const outputModeResolutionLabel = computed(() => {
  if (outputMode.value === 'auto') {
    if (transport.value === 'pcm') return '自动选择：多声道 LPCM'
    if (effectiveCodec.value) return `自动回退：${codecName(effectiveCodec.value)}`
    return probing.value ? '自动检测：LPCM → DD+ → DTS → AC-3' : '未找到可用自动方案'
  }
  if (outputMode.value === 'lpcm') return '手动锁定，不会回退到压缩源码'
  return `手动锁定 ${codecName(outputMode.value)}，不可用时不会静默切换`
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
  if (transport.value === 'encoded' && !confirmed) return '请确认功放音量已调低'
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
      lfe_enabled: outputLayout.value === 6 && lfeEnabled.value,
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
    lfe_enabled: outputLayout.value === 6 && lfeEnabled.value,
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
async function start(once = false) {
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
      const captureDevice = platformCapabilities.platform === 'windows'
        ? captureDeviceId.value || captureSource.value || null
        : captureSource.value || null
      encodedStatus.value = await startEncodedStreaming(
        profileId.value || null, output.id, codec, buildUpmixConfig(), true, audition.value, captureDevice,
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
    outputMode.value,
  ],
  () => {
    selectDefaultProfile()
    selectDefaultCaptureSource()
  },
  { immediate: true, deep: true },
)
watch(selectedControlProfile, (profile) => {
  mode.value = profile?.upmix_config?.mode ?? 'music'
  lfeEnabled.value = profile?.upmix_config?.lfe_enabled ?? false
  hfRestoreEnabled.value = profile?.upmix_config?.hf_restore_enabled ?? false
  safetyConfirmed.value = false
}, { immediate: true })
watch([profileId, () => props.selectedOutput?.id], () => { audition.value = null })
watch(() => props.selectedOutput?.id, () => {
  captureSource.value = ''
  captureDeviceId.value = ''
  eqStatus.value = null
  void refreshRuntime()
}, { flush: 'sync' })
watch([outputMode, mode, lfeEnabled, hfRestoreEnabled, audition, captureSource, captureDeviceId], () => {
  safetyConfirmed.value = false
  localError.value = ''
})
watch(() => props.selectedOutput?.id, () => {
  safetyConfirmed.value = false
  lfeEnabled.value = selectedControlProfile.value?.upmix_config?.lfe_enabled ?? false
  hfRestoreEnabled.value = selectedControlProfile.value?.upmix_config?.hf_restore_enabled ?? false
})
watch([transport, () => props.selectedOutput?.id], () => void probeEncodedPath(), { immediate: true })
watch(phaseLabel, (label) => emit('status-change', label), { immediate: true })
watch(isRunning, (active) => emit('active-change', active), { immediate: true })
watch(isRunning, (active) => setStreamingAudio(active), { immediate: true })

onMounted(() => {
  void refreshRuntime()
  pollTimer = window.setInterval(() => { if (!busy.value) void refreshRuntime() }, 750)
})
onUnmounted(() => {
  if (pollTimer !== null) window.clearInterval(pollTimer)
  setStreamingAudio(false)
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
  audition.value = Object.keys(cuts).length ? cuts : null
  return { device, source: source || device, preset, cuts, requires_confirmation: true, lfe: false, started: false }
}
defineExpose({ prepareAudition, playingLayout, targetLayout, transport, transportReady, lfeEnabled, hfRestoreEnabled })

useLocalControl({
  panel: () => ({
    device: props.selectedOutput?.id, codec: effectiveCodec.value ?? 'ac3', lfe: lfeEnabled.value,
    preset: { music: 'music', cinema: 'movie', ambient: 'ambience' }[mode.value],
    source: (platformCapabilities.platform === 'windows' ? captureDeviceId.value : captureSource.value) || props.selectedOutput?.id,
    cuts: audition.value, confirmed: safetyConfirmed.value, busy: busy.value,
    blocked: startBlockingReason.value, error: localError.value,
  }),
  'upmix.start': ({ device, preset, source = '', confirm_low_volume }) => {
    const selected = { music: 'music', movie: 'cinema', ambience: 'ambient' }[preset]
    const expectedSource = (platformCapabilities.platform === 'windows' ? captureDeviceId.value : captureSource.value) || device
    if (transport.value !== 'encoded' || props.selectedOutput?.id !== device || !selected || selected !== mode.value || source !== expectedSource)
      throw new Error('请在首页选中匹配的 HDMI 设备和上混预设')
    const once = confirm_low_volume === true
    const reason = blockingReason(once || safetyConfirmed.value)
    if (busy.value || isRunning.value || isFaulted.value || reason)
      throw new Error(reason || '请检查上混状态')
    void start(once)
    return { accepted: true, device, preset, codec: effectiveCodec.value ?? 'ac3', lfe: lfeEnabled.value }
  },
})
</script>

<style scoped>
.upmix-console {
  --ink: #10263e;
  --ink-soft: #29445f;
  --muted: #5f748a;
  --accent: #0067b8;
  --accent-strong: #005895;
  --accent-pressed: #004a7d;
  --accent-soft: #e8f2fb;
  --line: #d7e2ed;
  --line-strong: #b7c9da;
  --danger: #a12b22;
  min-width: 0;
  padding: 0;
  overflow: visible;
  color: var(--ink);
  font-family: "Segoe UI Variable Text", "Segoe UI", "PingFang SC", "Hiragino Sans GB", "Microsoft YaHei UI", sans-serif;
  font-variant-numeric: tabular-nums;
  -webkit-font-smoothing: antialiased;
}
.console-heading, .title-group, .console-actions, .priming-progress > div:first-child {
  display: flex;
  align-items: center;
}
.console-heading { justify-content: space-between; gap: 12px; }
.title-group { gap: 10px; min-width: 0; }
.feature-icon {
  display: grid;
  flex: none;
  width: 36px;
  height: 36px;
  place-items: center;
  border-radius: 0;
  background: var(--accent-soft);
  color: var(--accent);
}
.feature-icon svg {
  width: 20px;
  height: 20px;
  fill: none;
  stroke: currentColor;
  stroke-width: 1.8;
  stroke-linecap: round;
}
.upmix-console .eyebrow {
  color: var(--accent);
  font-size: 9px;
  font-weight: 700;
  line-height: 1.25;
  letter-spacing: 0;
}
.upmix-console h2 {
  margin: 2px 0 0;
  color: var(--ink);
  font-family: "Segoe UI Variable Display", "Segoe UI", "PingFang SC", "Hiragino Sans GB", "Microsoft YaHei UI", sans-serif;
  font-size: 18px;
  font-weight: 600;
  line-height: 1.25;
  letter-spacing: 0;
}
.phase-pill {
  display: inline-flex;
  flex: none;
  align-items: center;
  gap: 6px;
  padding: 4px 7px;
  border: 1px solid var(--line);
  border-radius: 0;
  background: #fff;
  color: var(--muted);
  font-size: 10px;
  font-weight: 600;
  line-height: 1.3;
  white-space: nowrap;
}
.phase-pill i {
  display: block;
  flex: none;
  width: 6px;
  height: 6px;
  border-radius: 0;
  background: currentColor;
}
.phase-pill.ready {
  border-color: #c3d8eb;
  background: #f1f7fc;
  color: var(--accent-strong);
}
.phase-pill.active {
  border-color: #a9cce9;
  background: var(--accent-soft);
  color: var(--accent);
}
.phase-pill.active i { animation: status-pulse 1.8s ease-in-out infinite; }
.phase-pill.danger {
  border-color: #e7c1bd;
  background: #fdf3f1;
  color: var(--danger);
}
.console-intro {
  margin: 8px 0 0;
  color: var(--muted);
  font-size: 11px;
  line-height: 1.6;
}
.signal-route {
  display: grid;
  grid-template-columns: 40px minmax(24px, 1fr) 88px minmax(24px, 1fr) 40px;
  align-items: center;
  gap: 6px;
  margin-top: 10px;
  padding: 10px 12px;
  border: 1px solid var(--line);
  border-radius: 0;
  background: #eff5fa;
  text-align: center;
}
.signal-route div span, .signal-route div strong { display: block; }
.signal-route div span {
  color: var(--muted);
  font-size: 9px;
  font-weight: 500;
  line-height: 1.25;
}
.signal-route div strong {
  margin-top: 2px;
  color: var(--ink);
  font-size: 12.5px;
  font-weight: 600;
  line-height: 1.25;
  white-space: nowrap;
}
.signal-route .route-core {
  min-width: 0;
  padding: 6px 4px;
  border: 1px solid #cbdbe9;
  border-radius: 0;
  background: #fff;
}
.signal-route .route-core strong { color: var(--accent); }
.route-line {
  position: relative;
  display: flex;
  align-items: center;
  justify-content: space-around;
  height: 1px;
}
.route-line::before {
  position: absolute;
  inset: 0;
  height: 1px;
  background: #b9cadb;
  content: "";
}
.route-line i {
  position: relative;
  z-index: 1;
  display: block;
  width: 4px;
  height: 4px;
  border-radius: 0;
  background: #9db1c4;
}
.route-line.active i {
  background: var(--accent);
  animation: signal-travel 1.2s ease-in-out infinite;
}
.route-line.active i:nth-child(2) { animation-delay: .15s; }
.route-line.active i:nth-child(3) { animation-delay: .3s; }
.configuration-grid {
  display: grid;
  grid-template-columns: minmax(0, 1fr) minmax(120px, .85fr);
  gap: 10px;
  margin-top: 10px;
}
.configuration-grid label { min-width: 0; }
.configuration-grid label > span, .transport-field > span {
  display: block;
  margin-bottom: 5px;
  color: var(--ink-soft);
  font-size: 10.5px;
  font-weight: 600;
  line-height: 1.3;
}
.upmix-console select {
  width: 100%;
  min-width: 0;
  min-height: 34px;
  padding: 5px 8px;
  border: 1px solid var(--line-strong);
  border-radius: 0;
  background-color: #fff;
  color: var(--ink);
  font-family: inherit;
  font-size: 11px;
  font-weight: 500;
  line-height: 1.4;
  transition: border-color .16s ease, background-color .16s ease;
}
.upmix-console select:hover:not(:disabled) {
  border-color: #8fa9c1;
  background-color: #fbfdff;
}
.upmix-console select:focus-visible {
  border-color: var(--accent);
  outline: 2px solid var(--accent);
  outline-offset: 1px;
}
.upmix-console select:disabled {
  background-color: #eef3f8;
  color: #6b7f93;
  cursor: not-allowed;
  opacity: 1;
}
.transport-field {
  min-width: 0;
  padding: 0 2px;
}
.transport-field strong, .transport-field small { display: block; }
.transport-field strong {
  overflow: hidden;
  color: var(--ink);
  font-size: 11px;
  font-weight: 600;
  line-height: 1.5;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.transport-field small {
  margin-top: 3px;
  color: var(--muted);
  font-size: 9.5px;
  line-height: 1.4;
}
.preset-picker {
  display: grid;
  grid-template-columns: repeat(3, minmax(0, 1fr));
  gap: 6px;
  min-width: 0;
  margin: 10px 0 0;
  padding: 0;
  border: 0;
}
.preset-picker legend {
  grid-column: 1 / -1;
  width: 100%;
  margin-bottom: 6px;
  padding: 0;
  color: var(--ink-soft);
  font-size: 10.5px;
  font-weight: 600;
  line-height: 1.3;
}
.preset-picker button, .output-mode-picker button {
  min-width: 0;
  padding: 8px 9px;
  border: 1px solid var(--line);
  border-radius: 0;
  background: #fff;
  color: var(--ink-soft);
  font-family: inherit;
  text-align: left;
  transition: border-color .18s ease, background-color .18s ease, color .18s ease;
}
.preset-picker button:hover:not(:disabled), .output-mode-picker button:hover:not(:disabled) {
  border-color: #8fb1d0;
  background: #f4f9fd;
  color: var(--ink);
}
.preset-picker button.active, .output-mode-picker button.active {
  border-color: var(--accent);
  background: var(--accent-soft);
  color: var(--accent-strong);
  box-shadow: inset 0 -2px 0 var(--accent);
}
.preset-picker strong, .preset-picker span, .output-mode-picker strong, .output-mode-picker span { display: block; }
.preset-picker strong, .output-mode-picker strong {
  font-size: 11.5px;
  font-weight: 600;
  line-height: 1.35;
}
.preset-picker span, .output-mode-picker span {
  margin-top: 2px;
  color: var(--muted);
  font-size: 9.5px;
  line-height: 1.35;
}
.preset-picker button.active span, .output-mode-picker button.active span { color: #2f5f8c; }
.preset-picker:disabled { opacity: .55; }
.preset-picker:disabled button { cursor: not-allowed; }
.output-mode-picker button:disabled { cursor: not-allowed; opacity: .55; }
.encoded-options {
  margin-top: 10px;
  padding-top: 10px;
  border-top: 1px solid var(--line);
}
.encoded-options label.console-intro { display: block; }
.encoded-options > .console-intro:first-child { margin-top: 0; }
.encoded-options .console-intro select {
  display: block;
  margin-top: 5px;
}
.encoded-options .console-intro button {
  padding: 0 0 0 6px;
  border: 0;
  background: transparent;
  color: var(--accent);
  font-family: inherit;
  font-size: 10.5px;
  font-weight: 600;
}
.encoded-options .console-intro button:hover:not(:disabled) { color: var(--accent-strong); }
.encoded-options .console-intro button:disabled { cursor: not-allowed; opacity: .45; }
.output-mode-picker {
  display: grid;
  grid-template-columns: repeat(5, minmax(0, 1fr));
  gap: 6px;
  margin-top: 8px;
}
.output-mode-picker button.unavailable:not(.active) { opacity: .48; }
.output-mode-section { margin-top: 10px; }
.section-label {
  display: flex;
  align-items: baseline;
  justify-content: space-between;
  gap: 10px;
  margin-bottom: 6px;
}
.section-label span { color: var(--ink-soft); font-size: 10.5px; font-weight: 600; line-height: 1.3; }
.section-label small { overflow: hidden; color: var(--muted); font-size: 9.5px; text-overflow: ellipsis; white-space: nowrap; }
.capture-source { display: grid; gap: 4px; margin-top: 8px; color: var(--ink-soft); }
.capture-source > span { font-size: 10px; font-weight: 600; }
.capture-source small { color: var(--muted); font-size: 9.5px; line-height: 1.45; }
.safety-confirmation {
  display: flex;
  align-items: flex-start;
  gap: 8px;
  margin-top: 8px;
  padding: 8px 10px;
  border-radius: 0;
  background: #fff8ec;
  color: #6b4d1e;
}
.bass-option {
  border-left: 2px solid #9fb9d2;
  background: #eff5fa;
  color: var(--ink-soft);
}
.safety-confirmation input {
  flex: none;
  margin: 2px 0 0;
  accent-color: var(--accent);
}
.safety-confirmation span, .safety-confirmation strong, .safety-confirmation small { display: block; }
.safety-confirmation span { min-width: 0; }
.safety-confirmation strong {
  font-size: 10.5px;
  font-weight: 600;
  line-height: 1.4;
}
.safety-confirmation small {
  margin-top: 2px;
  color: inherit;
  font-size: 9.5px;
  line-height: 1.45;
  opacity: .86;
}
.bass-option small { color: var(--muted); opacity: 1; }
.readiness-list {
  display: flex;
  flex-wrap: wrap;
  gap: 5px 12px;
  margin-top: 10px;
}
.readiness-list span {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  color: var(--muted);
  font-size: 10px;
  line-height: 1.45;
}
.readiness-list i {
  display: block;
  flex: none;
  width: 5px;
  height: 5px;
  border-radius: 0;
  background: #a8b8c8;
}
.readiness-list span.ready { color: var(--ink-soft); }
.readiness-list span.ready i { background: var(--accent); }
.priming-progress {
  margin-top: 10px;
  padding: 9px 10px;
  border: 1px solid var(--line);
  border-radius: 0;
  background: #eff5fa;
}
.priming-progress > div:first-child {
  justify-content: space-between;
  gap: 8px;
  color: var(--ink-soft);
  font-size: 10px;
  font-weight: 500;
}
.priming-progress strong { color: var(--ink); font-weight: 600; }
.progress-track {
  height: 4px;
  margin-top: 7px;
  overflow: hidden;
  border-radius: 0;
  background: #d5e2ee;
}
.progress-track i {
  display: block;
  height: 100%;
  border-radius: 0;
  background: var(--accent);
  transition: width .2s ease;
}
.live-diagnostics {
  display: grid;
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
  background: #f8fbfe;
}
.live-diagnostics small, .live-diagnostics strong { display: block; }
.live-diagnostics small {
  color: var(--muted);
  font-size: 9.5px;
  line-height: 1.3;
}
.live-diagnostics strong {
  margin-top: 2px;
  color: var(--ink);
  font-size: 11px;
  font-weight: 600;
  line-height: 1.35;
}
.console-error {
  margin: 10px 0 0;
  padding: 8px 10px;
  border-left: 3px solid #c0392b;
  border-radius: 0;
  background: #fdf2f0;
  color: var(--danger);
  font-size: 10.5px;
  line-height: 1.5;
}
.console-actions {
  position: sticky;
  bottom: 0;
  z-index: 1;
  background: #f8fbfe;
  padding-block: 8px;
  border-top: 1px solid #c5d2e0;
  justify-content: space-between;
  gap: 8px;
  margin-top: 12px;
}
.details-button {
  padding: 6px 2px;
  border: 0;
  border-radius: 0;
  background: transparent;
  color: var(--accent);
  font-family: inherit;
  font-size: 10.5px;
  font-weight: 600;
  line-height: 1.4;
}
.details-button:hover:not(:disabled) {
  color: var(--accent-strong);
  text-decoration: underline;
  text-underline-offset: 2px;
}
.details-button:disabled { cursor: not-allowed; opacity: .45; }
.uncorrected-label { color: var(--muted); font-size: 10.5px; line-height: 1.4; }
.power-button {
  display: inline-flex;
  min-width: 132px;
  min-height: 38px;
  align-items: center;
  justify-content: center;
  gap: 7px;
  padding: 8px 14px;
  border: 0;
  border-radius: 0;
  background: var(--accent);
  color: #fff;
  font-family: inherit;
  font-size: 12px;
  font-weight: 600;
  line-height: 1.2;
  transition: background-color .16s ease;
}
.power-button:hover:not(:disabled) { background: var(--accent-strong); }
.power-button:active:not(:disabled) { background: var(--accent-pressed); }
.power-button.stop { background: var(--ink-soft); }
.power-button.stop:hover:not(:disabled) { background: var(--ink); }
.power-button:disabled { cursor: not-allowed; opacity: .46; }
.power-button svg {
  flex: none;
  width: 15px;
  height: 15px;
  fill: none;
  stroke: currentColor;
  stroke-width: 1.8;
  stroke-linecap: round;
}
.prototype-note {
  margin: 8px 0 0;
  color: #71859a;
  font-size: 9.5px;
  line-height: 1.45;
}
@keyframes status-pulse {
  50% { opacity: .35; transform: scale(.78); }
}
@keyframes signal-travel {
  0%, 100% { opacity: .35; transform: scale(.8); }
  50% { opacity: 1; transform: scale(1.2); }
}
@media (max-width: 640px) {
  .configuration-grid { grid-template-columns: 1fr; }
  .output-mode-picker { grid-template-columns: repeat(2, minmax(0, 1fr)); }
  .section-label { align-items: flex-start; flex-direction: column; gap: 2px; }
}
@media (prefers-reduced-motion: reduce) {
  .upmix-console, .preset-picker button, .output-mode-picker button, .power-button, .progress-track i, .console-intro button { transition: none; }
  .phase-pill.active i, .route-line.active i { animation: none; }
}
</style>
