<template>
  <section class="upmix-console" :class="{ running: isRunning, faulted: isFaulted }">
    <div class="console-heading">
      <div class="title-group">
        <div class="feature-icon" aria-hidden="true">
          <svg viewBox="0 0 24 24">
            <path d="M4 8v8M8 5v14M12 10v4M16 6v12M20 8v8" />
          </svg>
        </div>
        <div>
          <span class="eyebrow">STEREO UPMIX</span>
          <h2>立体声上混</h2>
        </div>
      </div>
      <span class="phase-pill" :class="phaseTone">
        <i aria-hidden="true"></i>{{ phaseLabel }}
      </span>
    </div>

    <p class="console-intro">
      无需先测量即可开启上混；选择已有方案时，再叠加房间校正、距离和用户 EQ。
    </p>

    <div class="signal-route" aria-label="立体声经过实时上混后输出到环绕声场">
      <div><span>输入</span><strong>2.0</strong></div>
      <span class="route-line" :class="{ active: isRunning }" aria-hidden="true"><i></i><i></i><i></i></span>
      <div class="route-core"><span>Rust DSP</span><strong>{{ selectedModeName }}</strong></div>
      <span class="route-line" :class="{ active: isRunning }" aria-hidden="true"><i></i><i></i><i></i></span>
      <div>
        <span>输出</span>
        <strong>{{ outputLayout === 4 ? '4.0' : '5.1' }}</strong>
      </div>
    </div>

    <div class="configuration-grid">
      <label>
        <span>房间校正叠加（可选）</span>
        <select v-model="profileId" :disabled="busy || isRunning">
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

    <fieldset class="preset-picker" :disabled="busy || isRunning || transport === 'unavailable'">
      <legend>声场预设</legend>
      <button
        v-for="preset in presets"
        :key="preset.id"
        type="button"
        :class="{ active: mode === preset.id }"
        @click="mode = preset.id"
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

    <div v-if="transport === 'encoded'" class="encoded-options">
      <label class="console-intro">
        立体声来源
        <select v-model="captureSource" :disabled="busy || isRunning">
          <option value="">与 HDMI 输出相同</option>
          <option v-for="o in sourceOptions" :key="o.id" :value="o.id">{{ o.name }}</option>
        </select>
      </label>
      <p v-if="captureSource" class="console-intro">请将播放应用或 Mac 的声音输出设为「{{ captureSource }}」。停止上混后请恢复原来的输出。</p>
      <p v-else-if="transportReady && selectedOutput && !selectedOutput.is_default && !isRunning" class="console-intro">
        请将播放应用或 Mac 的声音输出设为「{{ selectedOutput.name }}」。上混只接收发往此设备的声音。
      </p>
      <div class="codec-picker" role="group" aria-label="源码编码格式">
        <button
          v-for="option in codecOptions"
          :key="option.id"
          type="button"
          :class="{ active: codec === option.id }"
          :disabled="busy || isRunning"
          @click="codec = option.id"
        >
          <strong>{{ option.name }}</strong><span>{{ option.detail }}</span>
        </button>
      </div>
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
      <span v-else class="uncorrected-label">校正为可选增强</span>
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
      当前源码路径使用本机 FFmpeg 编码器；商业分发仍需替换为获得授权的编码器。
    </p>
  </section>
</template>

<script setup lang="ts">
import { useLocalControl } from '../services/localControl'
import type { AuditionCuts } from '../services/backend'
import { computed, nextTick, onMounted, onUnmounted, ref, watch } from 'vue'
import { useRouter } from 'vue-router'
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
  type EncodedAudioCapabilities,
  type EncodedAudioCodec,
  type EncodedStreamingStatus,
  type EqBackendStatus,
  type FfmpegPrototypeAvailability,
  type SavedProfileSummary,
  type UpmixConfig,
  type UpmixMode,
} from '../services/backend'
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
}>()
const router = useRouter()

const profileId = ref('')
const mode = ref<UpmixMode>('music')
const codec = ref<EncodedAudioCodec>('ac3')
const lfeEnabled = ref(false)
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
const codecOptions: Array<{ id: EncodedAudioCodec; name: string; detail: string }> = [
  { id: 'ac3', name: 'AC-3', detail: '640 kbps · 推荐' },
  { id: 'dts-core', name: 'DTS Core', detail: '1411.2 kbps' },
]

const eligibleProfiles = computed(() => {
  const output = props.selectedOutput
  if (!output) return []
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
const outputLayout = computed(() => {
  if (selectedControlProfile.value) return selectedControlProfile.value.channel_count
  if (props.selectedOutput?.channels === 4) return 4
  return 6
})
const transport = computed<'pcm' | 'encoded' | 'unavailable'>(() => {
  const output = props.selectedOutput
  const profile = selectedControlProfile.value
  if (!output) return 'unavailable'
  if (profile) {
    if (output.channels === profile.channel_count) return 'pcm'
    if (platformCapabilities.platform === 'macos' && profile.channel_count === 6) return 'encoded'
    return 'unavailable'
  }
  if (output.channels === 4 || output.channels === 6) return 'pcm'
  if (platformCapabilities.platform === 'macos') return 'encoded'
  return 'unavailable'
})
const encodedPhaseActive = computed(() => !!encodedStatus.value && [
  'priming', 'streaming', 'recovering-underrun', 'restoring-pcm',
].includes(encodedStatus.value.phase))
const pcmActive = computed(() => eqStatus.value?.upmix_enabled === true)
const isRunning = computed(() => encodedPhaseActive.value || pcmActive.value)
const isFaulted = computed(() => (
  transport.value === 'encoded' && encodedStatus.value?.phase === 'faulted'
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
  if (transport.value === 'encoded') return (encodedCapabilities.value?.supports_ac3_transport === true || encodedCapabilities.value?.supports_dts_transport === true)
  return false
})
const codecReady = computed(() => {
  if (transport.value !== 'encoded') return true
  return codec.value === 'ac3'
    ? encodedCapabilities.value?.supports_ac3_transport === true && encoderAvailability.value?.ac3_available === true
    : encodedCapabilities.value?.supports_dts_transport === true && encoderAvailability.value?.dts_core_available === true
})
const transportLabel = computed(() => {
  if (transport.value === 'pcm') {
    return platformCapabilities.platform === 'windows' ? 'Equalizer APO 多声道' : 'Core Audio 多声道 PCM'
  }
  if (transport.value === 'encoded') return `${codecName(codec.value)} HDMI 源码`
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
  if (encoderAvailability.value && !encoderAvailability.value.ac3_available && !encoderAvailability.value.dts_core_available) {
    return '未找到可用编码器，请检查 FFmpeg 路径及 AC-3/DTS 支持'
  }
  return codecReady.value ? `${codecName(codec.value)} 编码器已就绪` : `${codecName(codec.value)} 编码器或传输能力不可用`
})
function blockingReason(confirmed: boolean) {
  if (!props.proEnabled) return '专业版账户才能应用实时上混'
  if (!props.selectedOutput) return '请先选择输出设备'
  if (transport.value === 'unavailable') return '当前输出无法承载此环绕方案'
  if (!transportReady.value) return probing.value ? '正在检查输出能力' : transportReadinessLabel.value
  if (!codecReady.value) return probing.value ? '正在检查编码器' : codecReadinessLabel.value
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
const phaseTone = computed(() => isFaulted.value ? 'danger' : isRunning.value ? 'active' : startBlockingReason.value ? 'waiting' : 'ready')
const visibleError = computed(() => (
  localError.value
  || (transport.value === 'encoded' ? encodedStatus.value?.last_error : '')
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
const activeTransportLabel = computed(() => encodedPhaseActive.value ? codecName(encodedStatus.value?.codec ?? codec.value) : '多声道 PCM')
const recoveryLabel = computed(() => {
  if (!encodedPhaseActive.value) return '系统旁路'
  const pauseBytes = encodedStatus.value?.output_pause_bytes ?? 0
  return pauseBytes > 0 ? `${formatBytes(pauseBytes)} pause` : '正常'
})

function codecName(value: EncodedAudioCodec) {
  return value === 'ac3' ? 'AC-3' : 'DTS Core'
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
function buildUpmixConfig(): UpmixConfig {
  const output = props.selectedOutput
  const profile = selectedControlProfile.value
  const saved = profile?.upmix_config
  if (saved?.mode === mode.value) {
    return {
      ...saved,
      sample_rate: transport.value === 'encoded' ? 48_000 : output?.sample_rate ?? 48_000,
      lfe_enabled: outputLayout.value === 6 && lfeEnabled.value,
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
    if (!availability.ac3_available && availability.dts_core_available) codec.value = 'dts-core'
  } catch (error) {
    if (generation === probeGeneration) localError.value = error instanceof Error ? error.message : String(error)
  } finally {
    if (generation === probeGeneration) probing.value = false
  }
}
async function refreshRuntime() {
  try {
    const [stream, status] = await Promise.all([
      getEncodedStreamingStatus(),
      props.selectedOutput ? getEqStatus(props.selectedOutput.id) : Promise.resolve(null),
    ])
    encodedStatus.value = stream
    eqStatus.value = status
  } catch (error) {
    if (isRunning.value) localError.value = error instanceof Error ? error.message : String(error)
  }
}
async function start(once = false) {
  const output = props.selectedOutput
  if (!output || blockingReason(once || safetyConfirmed.value)) return
  busy.value = true
  emit('active-change', true)
  localError.value = ''
  try {
    if (transport.value === 'encoded') {
      encodedStatus.value = await startEncodedStreaming(
        profileId.value || null, output.id, codec.value, buildUpmixConfig(), true, audition.value, captureSource.value || null,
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
  if (isRunning.value || isFaulted.value) {
    void stop()
  } else if (!props.proEnabled) {
    void router.push('/account')
  } else {
    void start()
  }
}

watch(
  () => [props.selectedOutput?.id, props.profiles, props.preferredProfileId],
  () => selectDefaultProfile(),
  { immediate: true, deep: true },
)
watch(selectedControlProfile, (profile) => {
  mode.value = profile?.upmix_config?.mode ?? 'music'
  lfeEnabled.value = profile?.upmix_config?.lfe_enabled ?? false
  safetyConfirmed.value = false
}, { immediate: true })
watch([profileId, () => props.selectedOutput?.id], () => { audition.value = null })
watch(() => props.selectedOutput?.id, () => { captureSource.value = '' })
watch([codec, mode, lfeEnabled, audition, captureSource], () => { safetyConfirmed.value = false })
watch(() => props.selectedOutput?.id, () => {
  safetyConfirmed.value = false
  lfeEnabled.value = selectedControlProfile.value?.upmix_config?.lfe_enabled ?? false
})
watch([transport, () => props.selectedOutput?.id], () => void probeEncodedPath(), { immediate: true })
watch(phaseLabel, (label) => emit('status-change', label), { immediate: true })
watch(isRunning, (active) => emit('active-change', active), { immediate: true })

onMounted(() => {
  void refreshRuntime()
  pollTimer = window.setInterval(() => void refreshRuntime(), 750)
})
onUnmounted(() => {
  if (pollTimer !== null) window.clearInterval(pollTimer)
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
  codec.value = 'ac3'
  mode.value = selected
  lfeEnabled.value = false
  captureSource.value = source
  audition.value = Object.keys(cuts).length ? cuts : null
  return { device, source: source || device, preset, cuts, requires_confirmation: true, lfe: false, started: false }
}
defineExpose({ prepareAudition })

useLocalControl({
  panel: () => ({
    device: props.selectedOutput?.id, codec: codec.value, lfe: lfeEnabled.value,
    preset: { music: 'music', cinema: 'movie', ambient: 'ambience' }[mode.value],
    source: captureSource.value || props.selectedOutput?.id, cuts: audition.value, confirmed: safetyConfirmed.value, busy: busy.value,
    blocked: startBlockingReason.value, error: localError.value,
  }),
  'upmix.start': ({ device, preset, source = '', confirm_low_volume }) => {
    const selected = { music: 'music', movie: 'cinema', ambience: 'ambient' }[preset]
    if (transport.value !== 'encoded' || props.selectedOutput?.id !== device || !selected || selected !== mode.value || source !== captureSource.value)
      throw new Error('请在首页选中匹配的 HDMI 设备和上混预设')
    const once = confirm_low_volume === true
    const reason = blockingReason(once || safetyConfirmed.value)
    if (busy.value || isRunning.value || isFaulted.value || reason)
      throw new Error(reason || '请检查上混状态')
    void start(once)
    return { accepted: true, device, preset, codec: codec.value, lfe: lfeEnabled.value }
  },
})
</script>

<style scoped>
.upmix-console {
  min-width: 0;
  padding: 19px;
  overflow: hidden;
  border: 1px solid #c8c4ea;
  border-radius: 15px;
  background:
    radial-gradient(circle at 90% 0, rgba(111, 91, 211, .13), transparent 42%),
    linear-gradient(145deg, rgba(247, 246, 255, .99), rgba(255, 255, 255, .98));
  box-shadow: 0 12px 30px rgba(63, 51, 123, .08);
  color: #29304d;
  transition: border-color .2s ease, box-shadow .2s ease;
}
.upmix-console.running {
  border-color: #8878d4;
  box-shadow: 0 16px 38px rgba(76, 61, 150, .14);
}
.upmix-console.faulted { border-color: #e5a7a1; }
.console-heading, .title-group, .console-actions, .priming-progress > div:first-child {
  display: flex;
  align-items: center;
}
.console-heading { justify-content: space-between; gap: 14px; }
.title-group { gap: 12px; }
.feature-icon {
  display: grid;
  width: 46px;
  height: 46px;
  place-items: center;
  border-radius: 14px;
  background: #e8e5fb;
  color: #6355a5;
  box-shadow: inset 0 0 0 1px rgba(99, 85, 165, .09);
}
.feature-icon svg {
  width: 24px;
  height: 24px;
  fill: none;
  stroke: currentColor;
  stroke-width: 1.8;
  stroke-linecap: round;
}
.eyebrow { color: #6355a5; font-size: 9px; font-weight: 750; letter-spacing: .8px; }
h2 { margin: 4px 0 0; color: #282443; font-size: 18px; }
.phase-pill {
  display: inline-flex;
  min-height: 27px;
  align-items: center;
  gap: 6px;
  padding: 5px 9px;
  border: 1px solid #ddd9ec;
  border-radius: 999px;
  background: rgba(255, 255, 255, .75);
  color: #726d88;
  font-size: 9px;
  font-weight: 700;
  white-space: nowrap;
}
.phase-pill i {
  width: 7px;
  height: 7px;
  border-radius: 50%;
  background: currentColor;
  box-shadow: 0 0 0 3px rgba(114, 109, 136, .1);
}
.phase-pill.ready { color: #326d48; }
.phase-pill.active { color: #4c3ca1; }
.phase-pill.active i { animation: status-pulse 1.8s ease-in-out infinite; }
.phase-pill.danger { color: #a13d35; }
.console-intro { margin: 12px 0 0; color: #64677a; font-size: 10px; line-height: 1.5; }
.signal-route {
  display: grid;
  grid-template-columns: 42px 1fr 74px 1fr 42px;
  align-items: center;
  gap: 7px;
  margin-top: 14px;
  padding: 11px 12px;
  border: 1px solid rgba(115, 102, 177, .14);
  border-radius: 11px;
  background: rgba(238, 235, 252, .55);
  text-align: center;
}
.signal-route div span, .signal-route div strong { display: block; }
.signal-route div span { color: #89839f; font-size: 7px; text-transform: uppercase; }
.signal-route div strong { margin-top: 2px; color: #3d365e; font-size: 12px; }
.route-core { padding: 5px 2px; border-radius: 7px; background: #fff; }
.route-line { display: flex; align-items: center; justify-content: space-around; }
.route-line::before { position: absolute; height: 1px; background: #c8c1e4; content: ""; }
.route-line i { z-index: 1; width: 3px; height: 3px; border-radius: 50%; background: #aca3d5; }
.route-line.active i { animation: signal-travel 1.2s ease-in-out infinite; background: #6e5bc8; }
.route-line.active i:nth-child(2) { animation-delay: .15s; }
.route-line.active i:nth-child(3) { animation-delay: .3s; }
.configuration-grid {
  display: grid;
  grid-template-columns: minmax(0, 1fr) minmax(150px, .85fr);
  gap: 10px;
  margin-top: 13px;
}
.configuration-grid label > span, .transport-field > span {
  display: block;
  margin-bottom: 5px;
  color: #655f7c;
  font-size: 9px;
  font-weight: 650;
}
.configuration-grid select {
  width: 100%;
  min-height: 37px;
  border-color: #cec9e2;
  background: rgba(255, 255, 255, .88);
  color: #35304f;
  font-size: 10px;
}
.transport-field {
  min-width: 0;
  padding: 0 4px;
}
.transport-field strong, .transport-field small { display: block; }
.transport-field strong { overflow: hidden; color: #3e385d; font-size: 10px; text-overflow: ellipsis; white-space: nowrap; }
.transport-field small { margin-top: 4px; color: #888398; font-size: 8px; line-height: 1.35; }
.preset-picker {
  display: grid;
  grid-template-columns: repeat(3, 1fr);
  gap: 6px;
  margin: 12px 0 0;
  padding: 0;
  border: 0;
}
.preset-picker legend {
  width: 100%;
  margin-bottom: 5px;
  color: #655f7c;
  font-size: 9px;
  font-weight: 650;
}
.preset-picker button, .codec-picker button {
  min-width: 0;
  padding: 8px;
  border: 1px solid #d8d4e8;
  border-radius: 8px;
  background: rgba(255, 255, 255, .82);
  color: #56516b;
  text-align: left;
  transition: border-color .18s ease, background-color .18s ease, color .18s ease;
}
.preset-picker button:hover:not(:disabled), .codec-picker button:hover:not(:disabled) {
  border-color: #aaa0d5;
  background: #fff;
}
.preset-picker button.active, .codec-picker button.active {
  border-color: #7766c5;
  background: #eeeafd;
  color: #46398d;
}
.preset-picker strong, .preset-picker span, .codec-picker strong, .codec-picker span { display: block; }
.preset-picker strong, .codec-picker strong { font-size: 9px; }
.preset-picker span, .codec-picker span { margin-top: 2px; opacity: .75; font-size: 7px; }
.encoded-options { margin-top: 11px; padding-top: 11px; border-top: 1px solid #e3dfef; }
.codec-picker { display: grid; grid-template-columns: 1fr 1fr; gap: 6px; }
.safety-confirmation {
  display: flex;
  align-items: flex-start;
  gap: 8px;
  margin-top: 9px;
  padding: 8px 9px;
  border-radius: 8px;
  background: #fff8e9;
  color: #745a25;
}
.bass-option { background: #f3f1fa; color: #463874; }
.safety-confirmation input { margin: 1px 0 0; accent-color: #6b59bd; }
.safety-confirmation span, .safety-confirmation strong, .safety-confirmation small { display: block; }
.safety-confirmation strong { font-size: 9px; }
.safety-confirmation small { margin-top: 2px; font-size: 7px; line-height: 1.4; }
.readiness-list { display: grid; gap: 5px; margin-top: 11px; }
.readiness-list span { display: flex; align-items: center; gap: 6px; color: #8a8495; font-size: 8px; }
.readiness-list i { width: 6px; height: 6px; border-radius: 50%; background: #c6c1cf; }
.readiness-list span.ready { color: #3d7250; }
.readiness-list span.ready i { background: #3f9b61; box-shadow: 0 0 0 3px rgba(63, 155, 97, .1); }
.priming-progress { margin-top: 12px; padding: 10px; border-radius: 9px; background: #f0edfc; }
.priming-progress > div:first-child { justify-content: space-between; color: #584b98; font-size: 8px; }
.progress-track { height: 4px; margin-top: 7px; overflow: hidden; border-radius: 4px; background: #dad4f0; }
.progress-track i { display: block; height: 100%; border-radius: inherit; background: #6e5bc8; transition: width .2s ease; }
.live-diagnostics {
  display: grid;
  grid-template-columns: repeat(2, 1fr);
  gap: 1px;
  margin-top: 12px;
  overflow: hidden;
  border: 1px solid #dcd7ee;
  border-radius: 9px;
  background: #dcd7ee;
}
.live-diagnostics span { padding: 8px; background: rgba(255, 255, 255, .86); }
.live-diagnostics small, .live-diagnostics strong { display: block; }
.live-diagnostics small { color: #89839a; font-size: 7px; }
.live-diagnostics strong { margin-top: 2px; color: #4a416d; font-size: 9px; }
.console-error {
  margin: 10px 0 0;
  padding: 8px 9px;
  border-radius: 8px;
  background: #fff0ee;
  color: #a13d35;
  font-size: 8px;
  line-height: 1.45;
}
.console-actions { justify-content: space-between; gap: 8px; margin-top: 13px; }
.details-button {
  padding: 7px 0;
  border: 0;
  background: transparent;
  color: #645b8f;
  font-size: 9px;
  font-weight: 650;
}
.details-button:disabled { cursor: not-allowed; opacity: .45; }
.uncorrected-label { color: #817b94; font-size: 9px; }
.power-button {
  display: inline-flex;
  min-width: 128px;
  min-height: 38px;
  align-items: center;
  justify-content: center;
  gap: 7px;
  padding: 8px 13px;
  border: 0;
  border-radius: 10px;
  background: #6552b5;
  box-shadow: 0 8px 18px rgba(89, 70, 171, .2);
  color: #fff;
  font-size: 10px;
  font-weight: 700;
  transition: background-color .18s ease, box-shadow .18s ease;
}
.power-button:hover:not(:disabled) { background: #5643a7; box-shadow: 0 10px 22px rgba(89, 70, 171, .26); }
.power-button.stop { background: #38334e; box-shadow: none; }
.power-button:disabled { cursor: not-allowed; opacity: .48; }
.power-button svg { width: 15px; height: 15px; fill: none; stroke: currentColor; stroke-width: 1.8; stroke-linecap: round; }
.prototype-note { margin: 9px 0 0; color: #918c9d; font-size: 7px; line-height: 1.4; }
@keyframes status-pulse {
  50% { box-shadow: 0 0 0 5px rgba(76, 60, 161, .12); }
}
@keyframes signal-travel {
  0%, 100% { opacity: .35; transform: scale(.8); }
  50% { opacity: 1; transform: scale(1.25); }
}
@media (max-width: 640px) {
  .configuration-grid { grid-template-columns: 1fr; }
}
@media (prefers-reduced-motion: reduce) {
  .upmix-console, .preset-picker button, .codec-picker button, .power-button, .progress-track i { transition: none; }
  .phase-pill.active i, .route-line.active i { animation: none; }
}
</style>
