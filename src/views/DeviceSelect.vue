<template>
  <WizardLayout
    title="选择你的音响类型"
    :current-step="1"
    :total-steps="wizardTotalSteps(selectedType, config.listeningMode)"
    :can-proceed="canProceed"
    @next="next"
    @back="back"
  >
    <div class="device-select">
      <div class="selection-overview">
        <div class="device-grid" aria-label="音响类型">
          <button
            v-for="device in availableDeviceTypes"
            :key="device.id"
            type="button"
            class="device-card"
            :class="{ active: selectedType === device.id, unavailable: !device.measurable }"
            :title="[device.desc, device.unavailableReason].filter(Boolean).join(' · ')"
            :disabled="runningReceiverTest || armingReceiverTest !== null"
            @click="selectDevice(device)"
          >
            <div class="device-name">{{ device.name }}</div>
            <div class="device-desc">{{ device.desc }}</div>
            <small v-if="!device.measurable || device.id === '4.0' || device.id === '5.1'">
              {{ device.unavailableReason }}
            </small>
          </button>
        </div>

      </div>

      <div v-if="selectedType" class="capabilities">
        <div class="listening-mode">
          <div>
            <span class="section-label">听音用途</span>
          </div>
          <div class="mode-options">
            <button
              type="button"
              :class="{ active: config.listeningMode === 'fixed-position' }"
              @click="config.listeningMode = 'fixed-position'"
            >
              <strong>固定听音位</strong>
              <span>沙发、桌面或影院甜点位；七点三维测量，支持相位校正。</span>
            </button>
            <button
              type="button"
              :class="{ active: config.listeningMode === 'whole-room' }"
              @click="config.listeningMode = 'whole-room'"
            >
              <strong>全屋背景音乐</strong>
              <span>在常用区域走动；粉红噪声空间平均，仅生成 PEQ。</span>
            </button>
          </div>
        </div>

        <div class="settings-grid">
          <div class="output-settings">
            <div v-if="selectedType !== 'bluetooth-phone'" class="output-device">
              <label for="outputDevice">{{ outputDeviceLabel }}</label>
              <select id="outputDevice" v-model="config.outputDeviceId"
                :disabled="runningReceiverTest || armingReceiverTest !== null">
                <option v-for="device in outputDevices" :key="device.id" :value="device.id">
                  {{ device.name }}{{ device.is_default ? '（系统默认）' : '' }} · {{ formatSampleRate(device.sample_rate) }}
                </option>
              </select>
              <div
                v-if="selectedOutputDevice"
                class="device-status"
                :class="{
                  ready: platformCapabilities.supports_device_selector
                    && selectedOutputDevice.apo_enabled === true,
                  warning: platformCapabilities.supports_device_selector
                    && selectedOutputDevice.apo_enabled === false,
                }"
              >
                <strong>
                  {{ outputStatusTitle }}：{{ selectedOutputDevice.channels }} 声道 · {{ formatSampleRate(selectedOutputDevice.sample_rate) }}
                </strong>
                <span v-if="platformCapabilities.supports_endpoint_metadata">
                  {{ selectedOutputDevice.is_hdmi ? 'HDMI / DisplayPort 音频端点' : selectedOutputDevice.is_usb ? 'USB 音频端点' : '3.5 mm / 本地音频端点' }}
                  <template v-if="selectedOutputDevice.speaker_positions.length">
                    · {{ selectedOutputDevice.speaker_positions.join(' / ') }}
                  </template>
                </span>
                <template v-if="platformCapabilities.supports_device_selector">
                  <span v-if="selectedOutputDevice.apo_enabled === true">
                    Equalizer APO 已为此设备启用
                  </span>
                  <span v-else-if="selectedOutputDevice.apo_enabled === false">
                    测量可用；应用前需在 Equalizer APO Device Selector 中启用此设备
                  </span>
                  <span v-else>
                    暂时无法确认此设备的 Equalizer APO 状态
                  </span>
                  <button
                    v-if="selectedOutputDevice.apo_enabled === false"
                    type="button"
                    :disabled="openingSelector"
                    @click="openDeviceSelector"
                  >
                    {{ openingSelector ? '正在打开…' : '打开 Device Selector' }}
                  </button>
                </template>
                <span v-else>
                  当前后端：{{ platformCapabilities.audio_backend }}；本页仅确认测量输出格式。
                </span>
              </div>
              <p v-if="deviceError" class="error">{{ deviceError }}</p>
            </div>
            <p v-else class="error">
              手机直连蓝牙音响还缺少手机端扫频播放与时钟同步，当前不会进入测量。
            </p>
            <p
              v-if="isDiscreteSurround"
              class="model-note"
              :class="{ warning: !outputLayoutReady }"
            >
              {{ outputLayoutMessage }}
            </p>
            <p
              v-if="encodedPlaybackCandidate"
              class="hdmi-note"
            >
              日常上混走 AC-3/DTS 源码；逐声道测量要求系统提供 4/6 声道 PCM。
            </p>
            <div
              v-if="encodedPlaybackCandidate && !outputLayoutReady"
              class="encoded-playback-route"
            >
              <div>
                <strong>此 HDMI 可继续用于源码上混测试</strong>
                <span>
                  返回首页选择同一 HDMI，即可在低音量确认后测试 AC-3/DTS 实时上混；
                  当前限制只影响逐声道测量。
                </span>
              </div>
              <button type="button" @click="returnToUpmix">返回首页测试上混</button>
            </div>
            <section v-if="showEncodedDiagnostics" class="encoded-diagnostics">
              <div class="encoded-heading">
                <div>
                  <strong>AC-3 / DTS 源码能力</strong>
                  <span>请先停止实时上混，再进行独立编码的六声道功放测试。该测试不会经过立体声上混。</span>
                </div>
                <button
                  type="button"
                  :disabled="checkingEncodedAudio"
                  @click="checkEncodedAudio"
                >
                  {{ checkingEncodedAudio ? '正在检查…' : '重新检查源码能力' }}
                </button>
              </div>

              <p v-if="encodedDiagnosticError" class="error">
                {{ encodedDiagnosticError }}
              </p>

              <template v-if="encodedCapabilities && encoderAvailability">
                <p class="encoded-message">{{ encodedCapabilities.message }}</p>
                <div class="encoded-status-grid">
                  <div :class="{ pass: encodedCapabilities.supports_ac3_transport }">
                    <span>{{ platformCapabilities.platform === 'windows' ? 'WASAPI IEC 61937 AC-3 独占传输' : 'Core Audio AC-3 传输' }}</span>
                    <strong>
                      {{ encodedCapabilities.supports_ac3_transport ? '已枚举到' : '未枚举到' }}
                    </strong>
                  </div>
                  <div :class="{ pass: encodedCapabilities.supports_dts_transport }">
                    <span>DTS Core 传输</span>
                    <strong>
                      {{ encodedCapabilities.supports_dts_transport ? '可尝试 · 依赖功放' : '无候选格式' }}
                    </strong>
                  </div>
                  <div :class="{ pass: encoderAvailability.ffmpeg_available }">
                    <span>本机 FFmpeg 原型</span>
                    <strong>
                      {{ encoderAvailability.ffmpeg_available ? '可运行' : '不可用' }}
                    </strong>
                  </div>
                </div>

                <div v-if="diagnosticFormats.length" class="physical-formats">
                  <span class="diagnostic-label">相关物理格式</span>
                  <div
                    v-for="(format, index) in diagnosticFormats"
                    :key="`${format.stream_id}-${format.format_id_hex}-${format.sample_rate_min}-${format.sample_rate_max}-${index}`"
                    class="physical-format-row"
                  >
                    <code>{{ format.format_id.trim() || format.format_id_hex }}</code>
                    <span>{{ formatSampleRateRange(format.sample_rate_min, format.sample_rate_max) }}</span>
                    <span>{{ format.channels_per_frame || '动态' }} 声道</span>
                    <span v-if="format.is_current">当前格式</span>
                  </div>
                </div>

                <p class="encoded-message">{{ encoderAvailability.message }}</p>
                <div class="encoder-list">
                  <div
                    v-for="codec in encoderAvailability.codecs"
                    :key="codec.codec"
                    class="encoder-row"
                  >
                    <div>
                      <strong>{{ codec.codec_name }}</strong>
                      <span>
                        {{ codec.encoder }} · {{ codec.nominal_bitrate_kbps.toFixed(1) }} kbps
                        <template v-if="codec.experimental"> · 实验性</template>
                      </span>
                    </div>
                    <div class="encoder-actions">
                      <button
                        type="button"
                        :disabled="!codec.available || runningEncodedSelfTest !== null || runningReceiverTest"
                        @click="runCodecSelfTest(codec.codec)"
                      >
                        {{ runningEncodedSelfTest === codec.codec ? '自检中…' : '运行内存自检' }}
                      </button>
                      <button
                        type="button"
                        class="receiver-test-button"
                        :disabled="!encodedSelfTests[codec.codec]
                          || !supportsReceiverCodec(codec.codec)
                          || armingReceiverTest !== null
                          || runningReceiverTest"
                        @click="prepareReceiverTest(codec.codec)"
                      >
                        {{ armingReceiverTest === codec.codec ? '准备中…' : '准备功放锁定测试' }}
                      </button>
                      <button
                        v-if="platformCapabilities.platform === 'macos' && codec.codec === 'ac3' && selectedType === '5.1'"
                        type="button"
                        :disabled="!encodedSelfTests.ac3 || !encodedCapabilities.supports_ac3_transport
                          || armingReceiverTest !== null || runningReceiverTest"
                        @click="router.push({ path: '/connect', query: { hdmi: config.outputDeviceId } })"
                      >
                        5.0 手机扫频
                      </button>
                    </div>
                    <span
                      v-if="encodedSelfTests[codec.codec]"
                      class="self-test-result"
                    >
                      通过 · {{ encodedSelfTests[codec.codec]!.encoded_frames }} 帧 ·
                      {{ encodedSelfTests[codec.codec]!.average_bitrate_kbps.toFixed(1) }} kbps ·
                      IEC 61937 type 0x{{ encodedSelfTests[codec.codec]!.iec61937_data_type.toString(16) }}
                    </span>
                    <span
                      v-else-if="encodedSelfTestErrors[codec.codec]"
                      class="self-test-error"
                    >
                      {{ encodedSelfTestErrors[codec.codec] }}
                    </span>
                  </div>
                </div>
                <div v-if="armedReceiverTest" class="receiver-safety-panel">
                  <strong>{{ armedReceiverTest.codec_name }} 逐声道码流测试已准备</strong>
                  <p>{{ armedReceiverTest.warning }}</p>
                  <label>
                    <input v-model="receiverSafetyConfirmed" type="checkbox" />
                    我已把功放音量调至最低，并准备按顺序听辨各声道
                  </label>
                  <button
                    type="button"
                    :disabled="!receiverSafetyConfirmed || runningReceiverTest"
                    @click="playReceiverTest"
                  >
                    {{ runningReceiverTest ? '正在独占 HDMI…' : `发送约 ${armedReceiverTest.duration_ms / 1000} 秒测试信号` }}
                  </button>
                </div>
                <div v-if="receiverTestReport && !receiverObservation" class="receiver-result-panel">
                  <strong>
                    {{ receiverTestReport.codec_name }} 已发送，{{ platformCapabilities.platform === 'windows' ? 'HDMI 独占模式已释放' : 'PCM 格式与 hog mode 已恢复' }}
                  </strong>
                  <span>
                    {{ receiverTestReport.burst_count }} 个数据包 ·
                    {{ receiverTestReport.callbacks }} 次回调 ·
                    {{ receiverTestReport.actual_duration_ms }} ms
                  </span>
                  <p>是否依次听到左前、右前、中置、低音炮、左环绕、右环绕？</p>
                  <div>
                    <button
                      type="button"
                      :disabled="recordingReceiverObservation"
                      @click="saveReceiverObservation(true)"
                    >
                      声道顺序正确
                    </button>
                    <button
                      type="button"
                      class="receiver-failed-button"
                      :disabled="recordingReceiverObservation"
                      @click="saveReceiverObservation(false)"
                    >
                      未解码或顺序异常
                    </button>
                  </div>
                </div>
                <p
                  v-if="receiverObservation"
                  class="receiver-observation"
                  :class="{ pass: receiverObservation.receiver_locked }"
                >
                  已记录：{{ receiverObservation.codec === 'ac3' ? 'AC-3' : receiverObservation.codec === 'eac3' ? 'Dolby Digital Plus' : 'DTS Core' }}
                  {{ receiverObservation.receiver_locked ? '所测声道解码正确' : '未正确解码' }}
                </p>
                <p class="encoded-safety">
                  源码能力不影响本页“下一步”，逐声道测量仍需 PCM。
                  日常上混请返回首页启动；停止或连续欠载时自动恢复 PCM。
                </p>
              </template>
            </section>
            <p v-if="selectedType === '2.1'" class="model-note">
              模拟 2.1 仍为两声道输出；音量测试后将增加三次低音炮整合测量，
              并给出分频、相位与音量建议。
            </p>
          </div>

          <div class="feature-settings">
            <h3>音响附加功能</h3>
            <div class="checkbox-item">
              <input
                id="hasKnobs"
                v-model="config.hasKnobs"
                type="checkbox"
              />
              <label for="hasKnobs">本体带高低音旋钮</label>
            </div>

            <div class="checkbox-item">
              <input
                id="hasApp"
                v-model="config.hasOfficialApp"
                type="checkbox"
              />
              <label for="hasApp">有官方调音 App</label>
            </div>

            <div v-if="config.hasOfficialApp" class="eq-bands">
              <label for="eqBands">App EQ 段数</label>
              <select id="eqBands" v-model.number="config.eqBands">
                <option :value="3">3 段（高/中/低）</option>
                <option :value="5">5 段</option>
                <option :value="7">7 段</option>
                <option :value="10">10 段</option>
                <option :value="31">自定义/更多</option>
              </select>
            </div>
          </div>
        </div>
      </div>
    </div>
  </WizardLayout>
</template>

<script setup lang="ts">
import { reactive, computed, onMounted, ref, watch } from 'vue'
import { useRouter, useRoute } from 'vue-router'
import { useSpeakerScene, workspaceOutput } from '../stores/speakerScene'
import WizardLayout from '../components/WizardLayout.vue'
import { layoutForDeviceType, type SpeakerLayoutId } from '../models/speakerLayouts'
import { wizardTotalSteps } from '../models/workflow'
import {
  armEncodedReceiverTest,
  getEncodedAudioCapabilities,
  getOutputDevices,
  openApoDeviceSelector,
  probeEncodedAudioEncoders,
  recordEncodedReceiverObservation,
  runEncodedAudioSelfTest,
  runEncodedReceiverTest,
  type AudioOutputDevice,
  type EncodedAudioCapabilities,
  type EncodedAudioCodec,
  type EncodedAudioSelfTestResult,
  type EncodedReceiverObservation,
  type EncodedReceiverTestArm,
  type EncodedReceiverTestReport,
  type FfmpegPrototypeAvailability,
} from '../services/backend'
import {
  ambientNoiseProfile,
  calibrationResult,
  channelVerificationDeviceId,
  config as sessionConfig,
  distanceCompensation,
  microphoneLevelCalibration,
  measurementResults,
  measurementSession,
  resetMeasurementRecoveryState,
  loadedProfileId,
  loadedProfileName,
  roomScanResults,
  subwooferHardwareValidated,
  subwooferIntegration,
  verifiedOutputChannels,
  verificationResults,
  type DeviceType,
} from '../stores/tuning'
import { platformCapabilities } from '../stores/platform'

const router = useRouter()

interface DeviceOption {
  id: DeviceType
  name: string
  desc: string
  measurable: boolean
  unavailableReason?: string
}

const deviceTypes: DeviceOption[] = [
  { id: 'wired', name: '2.0 有线音响', desc: 'AUX、USB、HDMI 或外置声卡连接到电脑', measurable: true },
  { id: '2.1', name: '2.1 音响', desc: '双声道音箱与独立低音炮组成的系统', measurable: true },
  {
    id: '4.0',
    name: '4.0 四声道音响',
    desc: '左右前置与左右后环绕，无中置和独立 LFE',
    measurable: true,
    unavailableReason: '需要输出设备提供至少 4 个离散声道',
  },
  {
    id: '5.1',
    name: '5.1 环绕音响',
    desc: '前方三声道、低音炮与左右环绕组成的系统',
    measurable: true,
    unavailableReason: '需要输出设备提供至少 6 个离散声道',
  },
  { id: 'bluetooth-pc', name: '电脑蓝牙音响', desc: '音响直接作为电脑的蓝牙输出设备', measurable: true },
  {
    id: 'bluetooth-phone',
    name: '手机蓝牙音响',
    desc: '音响由手机直接播放，暂不支持桌面扫频',
    measurable: false,
    unavailableReason: '手机播放链路待接入',
  },
]

// Editing the setup must not change an active or recoverable session.
const { output, type } = useRoute().query
const config = reactive({ ...sessionConfig })
if (typeof output === 'string') config.outputDeviceId = output
const selectedType = ref<DeviceType | null>(
  deviceTypes.find(device => device.id === type)?.id ?? config.deviceType,
)
const outputDevices = ref<AudioOutputDevice[]>([])
const deviceError = ref('')
const openingSelector = ref(false)
const checkingEncodedAudio = ref(false)
const encodedDiagnosticError = ref('')
const encodedCapabilities = ref<EncodedAudioCapabilities | null>(null)
const encoderAvailability = ref<FfmpegPrototypeAvailability | null>(null)
const runningEncodedSelfTest = ref<EncodedAudioCodec | null>(null)
const encodedSelfTests = ref<Partial<Record<EncodedAudioCodec, EncodedAudioSelfTestResult>>>({})
const encodedSelfTestErrors = ref<Partial<Record<EncodedAudioCodec, string>>>({})
const armingReceiverTest = ref<EncodedAudioCodec | null>(null)
const armedReceiverTest = ref<EncodedReceiverTestArm | null>(null)
const receiverSafetyConfirmed = ref(false)
const runningReceiverTest = ref(false)
const receiverTestReport = ref<EncodedReceiverTestReport | null>(null)
const receiverObservation = ref<EncodedReceiverObservation | null>(null)
const recordingReceiverObservation = ref(false)
const selectedOutputDevice = computed(
  () => outputDevices.value.find((device) => device.id === config.outputDeviceId) ?? null,
)
const selectedOption = computed(
  () => deviceTypes.find((device) => device.id === selectedType.value) ?? null,
)
// 3.5 mm / analog stereo outputs only support 2.0 and 2.1 speaker layouts;
// multichannel layouts require an HDMI or USB output.
const expandedLayoutsAllowed = computed(() => {
  const device = selectedOutputDevice.value
  if (!device) return true
  return device.is_hdmi || device.is_usb
})
const availableDeviceTypes = computed(() => deviceTypes.filter((device) => (
  expandedLayoutsAllowed.value || (device.id !== '4.0' && device.id !== '5.1')
)))
watch(availableDeviceTypes, (available) => {
  if (selectedType.value && !available.some((device) => device.id === selectedType.value)) {
    selectedType.value = 'wired'
  }
})
const isDiscreteSurround = computed(
  () => selectedType.value === '4.0' || selectedType.value === '5.1',
)
const showEncodedDiagnostics = computed(
  () => isDiscreteSurround.value && selectedOutputDevice.value !== null
    && (platformCapabilities.platform === 'macos'
      || (platformCapabilities.platform === 'windows' && selectedOutputDevice.value.is_hdmi)),
)
const encodedPlaybackCandidate = computed(
  () => showEncodedDiagnostics.value && (
    selectedOutputDevice.value?.is_hdmi === true
    || encodedCapabilities.value?.has_encoded_physical_format === true
  ),
)
function supportsReceiverCodec(codec: EncodedAudioCodec) {
  const capabilities = encodedCapabilities.value
  if (!capabilities) return false
  if (codec === 'ac3') return capabilities.supports_ac3_transport
  if (codec === 'eac3') return capabilities.supports_eac3_transport
  return capabilities.supports_dts_transport
}
const diagnosticFormats = computed(
  () => encodedCapabilities.value?.formats.filter(
    (format) => format.kind !== 'linear-pcm' || format.is_current,
  ) ?? [],
)
const requiredOutputChannels = computed(
  () => selectedType.value === '5.1' ? 6 : selectedType.value === '4.0' ? 4 : 2,
)
const outputLayoutReady = computed(
  () => !isDiscreteSurround.value
    || (selectedOutputDevice.value?.channels ?? 0) === requiredOutputChannels.value,
)
const outputDeviceLabel = computed(() => (
  platformCapabilities.platform === 'windows'
    ? '扫频输出设备'
    : 'Core Audio 测量输出设备'
))
const outputStatusTitle = computed(() => (
  platformCapabilities.platform === 'windows'
    ? 'Windows 当前混音'
    : 'Core Audio 当前输出'
))
const outputLayoutMessage = computed(() => {
  if (outputLayoutReady.value) {
    return `${outputStatusTitle.value}为 ${requiredOutputChannels.value} 声道 PCM 布局。正式测量会逐个播放，请确认声音来自对应音箱。`
  }
  if (
    platformCapabilities.platform === 'windows'
    && selectedType.value === '4.0'
    && (selectedOutputDevice.value?.channels ?? 0) > 4
  ) {
    return '4.0 必须把 Windows 扬声器配置切换为四声道；5.1/7.1 的第 3、4 通道通常是中置和 LFE，不能当作后环绕。'
  }
  if (
    platformCapabilities.supports_endpoint_metadata
    && selectedOutputDevice.value?.is_hdmi
  ) {
    return '当前 HDMI 端点只协商出双声道 PCM，因此不能继续逐声道测量；这不影响首页使用 AC-3/DTS 源码进行实时上混。'
  }
  if (
    platformCapabilities.platform === 'macos'
    && encodedPlaybackCandidate.value
  ) {
    return `所选 HDMI 当前不是 ${requiredOutputChannels.value} 声道 PCM，因此不能逐个寻址音箱完成测量；首页 AC-3/DTS 实时上混仍可使用此设备。`
  }
  return platformCapabilities.platform === 'windows'
    ? `所选输出设备当前不是 ${requiredOutputChannels.value} 声道 PCM，请先在 Windows 扬声器配置中切换为对应布局。`
    : `所选 Core Audio 设备当前不是 ${requiredOutputChannels.value} 声道 PCM，无法用于逐声道测量；可在“音频 MIDI 设置”中配置对应布局。`
})
const selectedLayout = computed<SpeakerLayoutId>(
  () => layoutForDeviceType(selectedType.value),
)
const canProceed = computed(
  () => !!selectedType.value
    && selectedOption.value?.measurable === true
    && !!config.outputDeviceId
    && outputLayoutReady.value,
)

function selectDevice(device: DeviceOption) {
  selectedType.value = device.id
}

function formatSampleRate(sampleRate: number) {
  return sampleRate % 1000 === 0
    ? `${sampleRate / 1000} kHz`
    : `${(sampleRate / 1000).toFixed(1)} kHz`
}

function formatSampleRateRange(minimum: number, maximum: number) {
  if (minimum <= 0 && maximum <= 0) return '动态采样率'
  if (Math.abs(minimum - maximum) < 0.5) return formatSampleRate(maximum)
  return `${formatSampleRate(minimum)}–${formatSampleRate(maximum)}`
}

function resetEncodedDiagnostics() {
  encodedDiagnosticError.value = ''
  encodedCapabilities.value = null
  encoderAvailability.value = null
  encodedSelfTests.value = {}
  encodedSelfTestErrors.value = {}
  armedReceiverTest.value = null
  receiverSafetyConfirmed.value = false
}

function returnToUpmix() {
  workspaceOutput.value = config.outputDeviceId || ''
  router.push('/')
}

async function checkEncodedAudio() {
  const outputDeviceId = config.outputDeviceId
  if (!outputDeviceId) return
  checkingEncodedAudio.value = true
  resetEncodedDiagnostics()
  try {
    const [capabilities, availability] = await Promise.all([
      getEncodedAudioCapabilities(outputDeviceId),
      probeEncodedAudioEncoders(),
    ])
    if (config.outputDeviceId !== outputDeviceId) return
    encodedCapabilities.value = capabilities
    encoderAvailability.value = availability
  } catch (error) {
    if (config.outputDeviceId === outputDeviceId) {
      encodedDiagnosticError.value = error instanceof Error ? error.message : String(error)
    }
  } finally {
    checkingEncodedAudio.value = false
  }
}

async function runCodecSelfTest(codec: EncodedAudioCodec) {
  runningEncodedSelfTest.value = codec
  delete encodedSelfTests.value[codec]
  delete encodedSelfTestErrors.value[codec]
  try {
    encodedSelfTests.value[codec] = await runEncodedAudioSelfTest(codec)
  } catch (error) {
    encodedSelfTestErrors.value[codec] = error instanceof Error ? error.message : String(error)
  } finally {
    runningEncodedSelfTest.value = null
  }
}

async function prepareReceiverTest(codec: EncodedAudioCodec) {
  const outputId = config.outputDeviceId
  if (!outputId || armingReceiverTest.value !== null || runningReceiverTest.value) return
  armingReceiverTest.value = codec
  encodedDiagnosticError.value = ''
  try {
    const arm = await armEncodedReceiverTest(outputId, codec)
    if (config.outputDeviceId !== outputId) return
    armedReceiverTest.value = arm
    receiverSafetyConfirmed.value = false
    receiverTestReport.value = null
    receiverObservation.value = null
  } catch (error) {
    encodedDiagnosticError.value = error instanceof Error ? error.message : String(error)
  } finally {
    armingReceiverTest.value = null
  }
}

async function playReceiverTest() {
  const armed = armedReceiverTest.value
  if (!armed || runningReceiverTest.value || !receiverSafetyConfirmed.value) return
  runningReceiverTest.value = true
  encodedDiagnosticError.value = ''
  try {
    receiverTestReport.value = await runEncodedReceiverTest(
      armed.token,
      receiverSafetyConfirmed.value,
    )
    armedReceiverTest.value = null
    receiverSafetyConfirmed.value = false
  } catch (error) {
    encodedDiagnosticError.value = error instanceof Error ? error.message : String(error)
  } finally {
    runningReceiverTest.value = false
  }
}

async function saveReceiverObservation(receiverLocked: boolean) {
  const report = receiverTestReport.value
  if (!report) return
  recordingReceiverObservation.value = true
  encodedDiagnosticError.value = ''
  try {
    receiverObservation.value = await recordEncodedReceiverObservation(
      report.test_id,
      receiverLocked,
      receiverLocked ? report.codec_name : null,
    )
  } catch (error) {
    encodedDiagnosticError.value = error instanceof Error ? error.message : String(error)
  } finally {
    recordingReceiverObservation.value = false
  }
}

async function openDeviceSelector() {
  openingSelector.value = true
  deviceError.value = ''
  try {
    await openApoDeviceSelector()
  } catch (error) {
    deviceError.value = error instanceof Error ? error.message : String(error)
  } finally {
    openingSelector.value = false
  }
}

onMounted(async () => {
  try {
    outputDevices.value = await getOutputDevices()
    if (!outputDevices.value.length) {
      throw new Error('没有检测到可用的音频输出设备')
    }
    if (!outputDevices.value.some((device) => device.id === config.outputDeviceId)) {
      config.outputDeviceId = (
        outputDevices.value.find((device) => device.is_default)
        ?? outputDevices.value[0]
      ).id
    }
  } catch (error) {
    deviceError.value = error instanceof Error ? error.message : String(error)
  }
})

watch([() => config.outputDeviceId, selectedType, () => outputDevices.value.length], () => {
  resetEncodedDiagnostics()
  if (showEncodedDiagnostics.value) void checkEncodedAudio()
})

const next = () => {
  if (!canProceed.value) return
  config.deviceType = selectedType.value
  if (
    !platformCapabilities.supports_system_upmix
    || (selectedType.value !== '4.0' && selectedType.value !== '5.1')
  ) {
    config.upmixEnabled = false
  }
  if (selectedType.value === '4.0') config.upmixLfeEnabled = false
  if (config.listeningMode === 'whole-room') config.useMixedPhase = false
  Object.assign(sessionConfig, config)
  loadedProfileId.value = null
  loadedProfileName.value = ''
  channelVerificationDeviceId.value = config.outputDeviceId
  verifiedOutputChannels.value = []
  measurementSession.value = null
  resetMeasurementRecoveryState()
  ambientNoiseProfile.value = null
  microphoneLevelCalibration.value = null
  distanceCompensation.value = null
  measurementResults.value = []
  roomScanResults.value = []
  subwooferIntegration.value = null
  subwooferHardwareValidated.value = false
  calibrationResult.value = null
  verificationResults.value = []
  router.push('/channels')
}

const back = () => {
  router.push('/')
}
useSpeakerScene(() => ({
  layout: selectedLayout.value,
  showAngles: true,
  auditionOutputDeviceId: config.outputDeviceId,
}))
</script>

<style scoped>
.device-select {
  width: 760px;
  max-width: 100%;
  color: var(--metro-text, #102a43);
}

.selection-overview {
  display: block;
}

.device-grid {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: 1px;
  overflow: hidden;
  border: 1px solid var(--metro-border, #c5d2e0);
  background: var(--metro-border, #c5d2e0);
}

.device-card {
  width: 100%;
  min-width: 0;
  min-height: 74px;
  padding: 9px 10px;
  border: 0;
  border-radius: 0;
  background: var(--metro-surface, #fff);
  color: var(--metro-text, #102a43);
  cursor: pointer;
  text-align: left;
  transition: background-color .16s ease, box-shadow .16s ease;
}

.device-card:hover {
  background: #f2f7fc;
}

.device-card.active {
  background: #e7f1fb;
  box-shadow: inset 3px 0 0 var(--metro-accent, #0a64c8);
}

.device-card.unavailable {
  background: #f6f8fb;
  color: #6f8295;
}

.device-card small {
  display: block;
  margin-top: 4px;
  color: #825506;
  font-size: 10px;
  line-height: 1.35;
  white-space: normal;
}

.device-card:focus-visible {
  position: relative;
  z-index: 1;
  outline: 2px solid var(--metro-accent, #0a64c8);
  outline-offset: -2px;
}

.device-name {
  margin-bottom: 2px;
  font-size: 13px;
  font-weight: 650;
  line-height: 1.3;
}

.device-desc {
  font-size: 11px;
  line-height: 1.4;
  color: var(--metro-muted, #526a82);
  white-space: normal;
}

.capabilities {
  display: grid;
  gap: 14px;
  margin-top: 14px;
  padding-top: 14px;
  border-top: 1px solid var(--metro-border, #c5d2e0);
}

.listening-mode {
  display: grid;
  grid-template-columns: 1fr;
  gap: 8px;
  padding-bottom: 14px;
  border-bottom: 1px solid #dce5ee;
}

.section-label {
  color: var(--metro-accent, #0a64c8);
  font-size: 11px;
  font-weight: 750;
  letter-spacing: .06em;
}

.listening-mode p {
  margin: 4px 0 0;
  color: var(--metro-muted, #526a82);
  font-size: 11px;
  line-height: 1.45;
}

.mode-options {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: 1px;
  overflow: hidden;
  border: 1px solid var(--metro-border, #c5d2e0);
  background: var(--metro-border, #c5d2e0);
}

.mode-options button {
  min-width: 0;
  padding: 9px 10px;
  border: 0;
  border-radius: 0;
  background: var(--metro-surface, #fff);
  color: var(--metro-text, #102a43);
  text-align: left;
  cursor: pointer;
}

.mode-options button:hover {
  background: #f2f7fc;
}

.mode-options button.active {
  background: #e7f1fb;
  box-shadow: inset 3px 0 0 var(--metro-accent, #0a64c8);
}

.mode-options strong,
.mode-options span {
  display: block;
}

.mode-options strong {
  font-size: 12px;
  font-weight: 650;
}

.mode-options span {
  margin-top: 4px;
  color: var(--metro-muted, #526a82);
  font-size: 10.5px;
  line-height: 1.45;
}

.settings-grid {
  display: grid;
  grid-template-columns: 1fr;
  gap: 14px;
}

.output-settings,
.output-device,
.output-device select {
  min-width: 0;
}

.output-settings {
  display: grid;
  gap: 8px;
}

.output-device {
  display: grid;
  gap: 7px;
}

.output-device label,
.capabilities h3 {
  margin: 0;
  color: var(--metro-text, #102a43);
  font-size: 13px;
  font-weight: 650;
}

.output-device select,
.eq-bands select {
  width: 100%;
  border: 1px solid var(--metro-border, #c5d2e0);
  border-radius: 0;
  background: var(--metro-surface, #fff);
  color: var(--metro-text, #102a43);
  font-size: 12px;
}

.device-status {
  display: grid;
  gap: 4px;
  padding: 9px 10px;
  border-left: 3px solid #8da5bc;
  border-radius: 0;
  background: #edf3f8;
  color: var(--metro-muted, #526a82);
  font-size: 11.5px;
  line-height: 1.45;
}

.device-status strong {
  color: var(--metro-text, #102a43);
  font-size: 12px;
}

.device-status.ready {
  border-left-color: #0f7a4a;
  background: #edf7f1;
  color: #236140;
}

.device-status.warning {
  border-left-color: #b97900;
  background: #fff7e8;
  color: #795207;
}

.device-status button {
  justify-self: start;
  margin-top: 3px;
  padding: 5px 8px;
  border: 1px solid #b97900;
  border-radius: 0;
  background: #fff;
  color: #795207;
  cursor: pointer;
  font-size: 11px;
}

.device-status button:disabled {
  cursor: default;
  opacity: .6;
}

.error {
  margin: 0;
  color: #b42318;
  font-size: 12px;
  line-height: 1.5;
}

.model-note {
  margin: 0;
  padding: 8px 10px;
  border-left: 3px solid var(--metro-accent, #0a64c8);
  border-radius: 0;
  background: #edf5fc;
  color: #294f72;
  font-size: 11.5px;
  line-height: 1.5;
}

.model-note.warning {
  border-left-color: #b97900;
  background: #fff7e8;
  color: #795207;
}

.hdmi-note {
  margin: 0;
  color: var(--metro-muted, #526a82);
  font-size: 11px;
  line-height: 1.5;
}
.encoded-playback-route {
  display: grid;
  grid-template-columns: 1fr;
  gap: 8px;
  padding: 10px;
  border: 1px solid #9bbbd9;
  border-left: 3px solid var(--metro-accent, #0a64c8);
  border-radius: 0;
  background: #eef6fd;
  color: #264d70;
}

.encoded-playback-route div {
  display: grid;
  gap: 3px;
}

.encoded-playback-route strong {
  font-size: 12px;
}

.encoded-playback-route span {
  font-size: 11px;
  line-height: 1.5;
}

.encoded-playback-route button {
  justify-self: start;
  padding: 6px 9px;
  border: 1px solid var(--metro-accent, #0a64c8);
  border-radius: 0;
  background: #fff;
  color: var(--metro-accent, #0a64c8);
  cursor: pointer;
  font-size: 11px;
  font-weight: 650;
}

.encoded-playback-route button:hover {
  background: #e1effb;
}

.encoded-diagnostics {
  display: grid;
  gap: 10px;
  padding-top: 12px;
  border-top: 1px solid var(--metro-border, #c5d2e0);
}

.encoded-heading {
  display: flex;
  align-items: flex-start;
  justify-content: space-between;
  gap: 10px;
  flex-wrap: wrap;
}

.encoded-heading div {
  display: grid;
  flex: 1 1 130px;
  gap: 3px;
}

.encoded-heading strong {
  color: #173b60;
  font-size: 12px;
}

.encoded-heading span {
  color: var(--metro-muted, #526a82);
  font-size: 10.5px;
  line-height: 1.45;
}

.encoded-heading button,
.encoder-row button {
  flex: none;
  padding: 6px 8px;
  border: 1px solid #8daac4;
  border-radius: 0;
  background: #fff;
  color: #174f83;
  cursor: pointer;
  font-size: 10.5px;
}

.encoded-heading button:hover:not(:disabled),
.encoder-row button:hover:not(:disabled) {
  border-color: var(--metro-accent, #0a64c8);
  background: #edf5fc;
}

.encoded-heading button:disabled,
.encoder-row button:disabled {
  cursor: default;
  opacity: .55;
}

.encoded-message {
  margin: 0;
  color: var(--metro-muted, #526a82);
  font-size: 11px;
  line-height: 1.5;
}

.encoded-status-grid {
  display: grid;
  grid-template-columns: 1fr;
  gap: 1px;
  overflow: hidden;
  border: 1px solid var(--metro-border, #c5d2e0);
  background: var(--metro-border, #c5d2e0);
}

.encoded-status-grid div {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  padding: 7px 9px;
  border-radius: 0;
  background: #fff7e8;
  color: #795207;
}

.encoded-status-grid div.pass {
  background: #edf7f1;
  color: #236140;
}

.encoded-status-grid span,
.encoded-status-grid strong {
  font-size: 10.5px;
}

.encoded-status-grid strong {
  text-align: right;
}

.physical-formats {
  display: grid;
  gap: 4px;
}

.diagnostic-label {
  color: var(--metro-muted, #526a82);
  font-size: 10px;
  font-weight: 650;
}

.physical-format-row {
  display: grid;
  grid-template-columns: 62px minmax(0, 1fr);
  gap: 3px 8px;
  align-items: center;
  padding: 6px 8px;
  border-radius: 0;
  background: #eef3f8;
  color: var(--metro-muted, #526a82);
  font-size: 10px;
}

.physical-format-row code {
  color: #173b60;
  font-size: 10px;
  font-weight: 700;
}

.physical-format-row span:nth-last-child(-n+2) {
  grid-column: 2;
}

.encoder-list {
  display: grid;
}

.encoder-row {
  display: grid;
  grid-template-columns: 1fr;
  gap: 6px;
  align-items: center;
  padding: 9px 0;
  border-bottom: 1px solid #dce5ee;
  border-radius: 0;
  background: transparent;
}

.encoder-row > div {
  display: grid;
  gap: 2px;
}

.encoder-row .encoder-actions {
  display: flex;
  flex-wrap: wrap;
  justify-content: flex-start;
  gap: 5px;
}

.encoder-row strong {
  color: var(--metro-text, #102a43);
  font-size: 11px;
}

.encoder-row span {
  color: var(--metro-muted, #526a82);
  font-size: 10px;
}

.encoder-row .receiver-test-button {
  border-color: #b97900;
  color: #795207;
}

.encoder-row .self-test-result,
.encoder-row .self-test-error {
  grid-column: 1 / -1;
  font-size: 10px;
  line-height: 1.45;
}

.encoder-row .self-test-result {
  color: #0f7a4a;
}

.encoder-row .self-test-error {
  color: #b42318;
}

.receiver-safety-panel,
.receiver-result-panel {
  display: grid;
  gap: 7px;
  padding: 9px 10px;
  border: 1px solid #d1aa61;
  border-left: 3px solid #b97900;
  border-radius: 0;
  background: #fff7e8;
  color: #704b08;
}

.receiver-safety-panel strong,
.receiver-result-panel strong {
  font-size: 11.5px;
}

.receiver-safety-panel p,
.receiver-result-panel p {
  margin: 0;
  font-size: 10.5px;
  line-height: 1.5;
}

.receiver-safety-panel label {
  display: flex;
  align-items: flex-start;
  gap: 7px;
  font-size: 10.5px;
  line-height: 1.45;
}

.receiver-safety-panel button,
.receiver-result-panel button {
  justify-self: start;
  padding: 6px 8px;
  border: 1px solid #b97900;
  border-radius: 0;
  background: #fff;
  color: #704b08;
  cursor: pointer;
  font-size: 10.5px;
}

.receiver-safety-panel button:disabled,
.receiver-result-panel button:disabled {
  cursor: default;
  opacity: .55;
}

.receiver-result-panel {
  border-color: #8fb9a0;
  border-left-color: #0f7a4a;
  background: #edf7f1;
  color: #245b35;
}

.receiver-result-panel > span {
  font-size: 10px;
}

.receiver-result-panel > div {
  display: flex;
  flex-wrap: wrap;
  gap: 6px;
}

.receiver-result-panel .receiver-failed-button {
  border-color: #b98078;
  color: #8d352b;
}

.receiver-observation {
  margin: 0;
  padding: 8px 9px;
  border-radius: 0;
  background: #fff0ee;
  color: #8d352b;
  font-size: 10.5px;
  line-height: 1.45;
}

.receiver-observation.pass {
  background: #eaf7ee;
  color: #236140;
}

.encoded-safety {
  margin: 0;
  padding-top: 7px;
  border-top: 1px solid #d5e0eb;
  color: #795207;
  font-size: 10.5px;
  line-height: 1.5;
}

.feature-settings {
  padding-top: 12px;
  border-top: 1px solid #dce5ee;
}

.feature-settings h3 {
  margin-bottom: 10px;
}

.checkbox-item {
  display: flex;
  align-items: center;
  gap: 9px;
  margin-bottom: 9px;
  color: var(--metro-text, #102a43);
  cursor: pointer;
  font-size: 12px;
}

.eq-bands {
  display: grid;
  gap: 5px;
  margin-top: 9px;
  color: var(--metro-muted, #526a82);
  font-size: 11px;
}

@container (min-width: 560px) {
  .settings-grid {
    grid-template-columns: minmax(0, 1.45fr) minmax(210px, .55fr);
    gap: 18px;
  }

  .feature-settings {
    padding-top: 0;
    padding-left: 18px;
    border-top: 0;
    border-left: 1px solid #dce5ee;
  }
}
</style>
