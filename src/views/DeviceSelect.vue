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
            v-for="device in deviceTypes"
            :key="device.id"
            type="button"
            class="device-card"
            :class="{ active: selectedType === device.id, unavailable: !device.measurable }"
            :title="[device.desc, device.unavailableReason].filter(Boolean).join(' · ')"
            @click="selectDevice(device)"
          >
            <div class="device-name">{{ device.name }}</div>
            <div class="device-desc">{{ device.desc }}</div>
            <small v-if="!device.measurable || device.id === '4.0' || device.id === '5.1'">
              {{ device.unavailableReason }}
            </small>
          </button>
        </div>

        <SpeakerLayout3D
          class="layout-preview"
          :layout="selectedLayout"
          show-angles
          compact
        />
      </div>

      <div v-if="selectedType" class="capabilities card">
        <div class="listening-mode">
          <div>
            <span class="section-label">听音用途</span>
            <p>用途决定测量范围与校正策略。</p>
          </div>
          <div class="mode-options">
            <button
              type="button"
              :class="{ active: config.listeningMode === 'fixed-position' }"
              @click="config.listeningMode = 'fixed-position'"
            >
              <strong>固定听音位</strong>
              <span>沙发、桌面或家庭影院甜点位；七点三维 ESS，支持相位校正。</span>
            </button>
            <button
              type="button"
              :class="{ active: config.listeningMode === 'whole-room' }"
              @click="config.listeningMode = 'whole-room'"
            >
              <strong>全屋背景音乐</strong>
              <span>在常用区域缓慢走动；粉红噪声空间平均，只生成稳定 PEQ。</span>
            </button>
          </div>
        </div>

        <div class="settings-grid">
          <div class="output-settings">
            <div v-if="selectedType !== 'bluetooth-phone'" class="output-device">
              <label for="outputDevice">{{ outputDeviceLabel }}</label>
              <select id="outputDevice" v-model="config.outputDeviceId">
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
                  {{ selectedOutputDevice.is_hdmi ? 'HDMI / DisplayPort 音频端点' : '本地或 USB 音频端点' }}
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
                  当前使用 {{ platformCapabilities.audio_backend }}；本页只确认测量输出格式。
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
              日常上混播放和音响测量使用不同输出链路：前者可以把 AC-3/DTS 源码穿透电视送到功放；
              后者必须逐个寻址音箱播放扫频，因此当前仍要求系统提供 4/6 声道 PCM。
            </p>
            <div
              v-if="encodedPlaybackCandidate && !outputLayoutReady"
              class="encoded-playback-route"
            >
              <div>
                <strong>此 HDMI 可继续用于源码上混测试</strong>
                <span>
                  返回首页后选择同一 HDMI，右侧上混面板会自动探测 AC-3/DTS，并在低音量确认后发送实时 5.1 码流。
                  当前限制只影响逐声道测量。
                </span>
              </div>
              <button type="button" @click="returnToUpmix">返回首页测试上混</button>
            </div>
            <section v-if="showEncodedDiagnostics" class="encoded-diagnostics">
              <div class="encoded-heading">
                <div>
                  <strong>AC-3 / DTS 源码能力</strong>
                  <span>这里用于查看 HDMI physical format、编码器和功放兼容性；实时上混启停位于首页。</span>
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
                    <span>Core Audio AC-3 transport</span>
                    <strong>
                      {{ encodedCapabilities.supports_ac3_transport ? '已枚举到' : '未枚举到' }}
                    </strong>
                  </div>
                  <div :class="{ pass: encodedCapabilities.supports_dts_transport }">
                    <span>DTS Core transport</span>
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
                  <span class="diagnostic-label">相关 physical formats</span>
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
                        <template v-if="codec.experimental"> · experimental</template>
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
                          || !encodedCapabilities.supports_ac3_transport
                          || armingReceiverTest !== null
                          || runningReceiverTest"
                        @click="prepareReceiverTest(codec.codec)"
                      >
                        {{ armingReceiverTest === codec.codec ? '准备中…' : '准备功放锁定测试' }}
                      </button>
                      <button
                        v-if="codec.codec === 'ac3' && selectedType === '5.1'"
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
                    {{ receiverTestReport.codec_name }} 已发送，PCM 格式与 hog mode 已恢复
                  </strong>
                  <span>
                    {{ receiverTestReport.burst_count }} bursts ·
                    {{ receiverTestReport.callbacks }} callbacks ·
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
                  已记录：{{ receiverObservation.codec === 'ac3' ? 'AC-3' : 'DTS Core' }}
                  {{ receiverObservation.receiver_locked ? '所测声道解码正确' : '未正确解码' }}
                </p>
                <p class="encoded-safety">
                  源码能力不会解锁本页的测量“下一步”，因为测量仍需逐声道 PCM。
                  日常上混可直接返回首页启动；停止或连续欠载时会自动恢复 PCM。
                </p>
              </template>
            </section>
            <p v-if="selectedType === '2.1'" class="model-note">
              模拟 2.1 仍是两声道输出。音量测试后会增加三次低音炮整合测量，由你切换电源和相位，
              软件给出分频、相位与音量旋钮建议。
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
import { computed, onMounted, ref, watch } from 'vue'
import { useRouter } from 'vue-router'
import SpeakerLayout3D from '../components/SpeakerLayout3D.vue'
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
  config,
  correctionEnabled,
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

const selectedType = ref<DeviceType | null>(config.deviceType)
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
const isDiscreteSurround = computed(
  () => selectedType.value === '4.0' || selectedType.value === '5.1',
)
const showEncodedDiagnostics = computed(
  () => platformCapabilities.platform === 'macos'
    && isDiscreteSurround.value
    && selectedOutputDevice.value !== null,
)
const encodedPlaybackCandidate = computed(
  () => platformCapabilities.platform === 'macos'
    && isDiscreteSurround.value
    && (
      selectedOutputDevice.value?.is_hdmi === true
      || encodedCapabilities.value?.has_encoded_physical_format === true
    ),
)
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
  if (!config.outputDeviceId) return
  armingReceiverTest.value = codec
  encodedDiagnosticError.value = ''
  try {
    armedReceiverTest.value = await armEncodedReceiverTest(config.outputDeviceId, codec)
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
  if (!armed) return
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
  correctionEnabled.value = false
  router.push('/channels')
}

const back = () => {
  router.push('/')
}
</script>

<style scoped>
.device-select {
  width: 760px;
  max-width: 100%;
}

.selection-overview {
  display: grid;
  grid-template-columns: minmax(228px, .72fr) minmax(0, 1.28fr);
  gap: 14px;
  align-items: stretch;
}

.device-grid {
  display: grid;
  gap: 7px;
}

.device-card {
  width: 100%;
  border: 1px solid #e5e5e7;
  border-radius: 11px;
  background: #fff;
  color: #1d1d1f;
  cursor: pointer;
  text-align: left;
  transition: border-color .2s ease, background-color .2s ease;
  padding: 9px 11px;
}

.device-card:hover {
  border-color: #a7a7ab;
}

.device-card.active {
  border-color: #0066cc;
  background: #f2f8ff;
}
.device-card.unavailable { opacity: .58; }
.device-card small { display: block; overflow: hidden; margin-top: 3px; color: #9a6700; font-size: 10px; line-height: 1.3; text-overflow: ellipsis; white-space: nowrap; }
.device-card:focus-visible { outline: 2px solid #0066cc; outline-offset: 2px; }

.device-name {
  font-size: 14px;
  font-weight: 600;
  margin-bottom: 2px;
}

.device-desc {
  overflow: hidden;
  font-size: 11px;
  color: #6e6e73;
  line-height: 1.35;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.capabilities {
  margin-top: 14px;
  margin-bottom: 8px;
  padding: 16px;
}
.listening-mode { display: grid; grid-template-columns: 150px 1fr; gap: 14px; margin-bottom: 16px; padding-bottom: 16px; border-bottom: 1px solid #ececf0; }
.section-label { color: #1d1d1f; font-size: 14px; font-weight: 600; }
.listening-mode p { margin: 4px 0 0; color: #6e6e73; font-size: 10px; }
.mode-options { display: grid; grid-template-columns: 1fr 1fr; gap: 7px; }
.mode-options button { padding: 10px 11px; border: 1px solid #d2d2d7; border-radius: 9px; background: #fff; color: #1d1d1f; text-align: left; cursor: pointer; }
.mode-options button.active { border-color: #0066cc; background: #f2f8ff; }
.mode-options strong, .mode-options span { display: block; }
.mode-options strong { font-size: 12px; }
.mode-options span { margin-top: 4px; color: #6e6e73; font-size: 9px; line-height: 1.4; }
.layout-preview { min-width: 0; height: 100%; }
.settings-grid {
  display: grid;
  grid-template-columns: minmax(0, 1.45fr) minmax(210px, .55fr);
  gap: 18px;
}
.feature-settings {
  padding-left: 18px;
  border-left: 1px solid #ececf0;
}

.capabilities h3 {
  margin: 0 0 12px;
  font-size: 14px;
  font-weight: 600;
  color: #1d1d1f;
}
.output-device { display: grid; gap: 7px; }
.output-device label { color: #1d1d1f; font-size: 14px; font-weight: 600; }
.output-device select { width: 100%; padding: 9px 10px; border: 1px solid #d2d2d7; border-radius: 8px; background: #fff; color: #1d1d1f; }
.device-status { display: grid; gap: 4px; padding: 10px 12px; border-radius: 9px; background: #f5f5f7; color: #6e6e73; font-size: 12px; line-height: 1.45; }
.device-status strong { color: #1d1d1f; font-size: 13px; }
.device-status.ready { background: #edf8f0; color: #187a31; }
.device-status.warning { background: #fff7e8; color: #9a6700; }
.device-status button { justify-self: start; margin-top: 4px; padding: 6px 9px; border: 1px solid #d6b45f; border-radius: 7px; background: #fff; color: #7a5200; cursor: pointer; }
.device-status button:disabled { cursor: default; opacity: .6; }
.error { margin: 0; color: #b42318; font-size: 13px; line-height: 1.5; }
.model-note { margin: 8px 0 0; padding: 9px 11px; border-radius: 9px; background: #eef8fc; color: #31596b; font-size: 11px; line-height: 1.45; }
.model-note.warning { background: #fff7e8; color: #7a5200; }
.hdmi-note { margin: 7px 0 0; color: #6e6e73; font-size: 10px; line-height: 1.45; }
.encoded-playback-route { display: flex; align-items: center; justify-content: space-between; gap: 14px; margin-top: 9px; padding: 11px 12px; border: 1px solid #a99edb; border-radius: 10px; background: #f3f0ff; color: #4c427c; }
.encoded-playback-route div { display: grid; gap: 3px; }
.encoded-playback-route strong { font-size: 11px; }
.encoded-playback-route span { font-size: 9px; line-height: 1.45; }
.encoded-playback-route button { flex: none; padding: 7px 9px; border: 1px solid #7665bd; border-radius: 7px; background: #fff; color: #55449d; font-size: 9px; font-weight: 650; cursor: pointer; }
.encoded-playback-route button:hover { background: #eae5ff; }
.encoded-diagnostics { display: grid; gap: 10px; margin-top: 10px; padding: 12px; border: 1px solid #c8d9ee; border-radius: 11px; background: #f6f9fd; }
.encoded-heading { display: flex; align-items: flex-start; justify-content: space-between; gap: 12px; }
.encoded-heading div { display: grid; gap: 3px; }
.encoded-heading strong { color: #15395f; font-size: 12px; }
.encoded-heading span { color: #58718b; font-size: 9px; line-height: 1.4; }
.encoded-heading button,
.encoder-row button { flex: none; padding: 7px 9px; border: 1px solid #8aafd5; border-radius: 7px; background: #fff; color: #174f83; font-size: 10px; cursor: pointer; }
.encoded-heading button:disabled,
.encoder-row button:disabled { cursor: default; opacity: .55; }
.encoded-message { margin: 0; color: #47627d; font-size: 10px; line-height: 1.45; }
.encoded-status-grid { display: grid; grid-template-columns: repeat(3, 1fr); gap: 6px; }
.encoded-status-grid div { display: grid; gap: 2px; padding: 7px 8px; border-radius: 7px; background: #fff3e1; color: #855a16; }
.encoded-status-grid div.pass { background: #eaf7ee; color: #246a3a; }
.encoded-status-grid span { font-size: 8px; }
.encoded-status-grid strong { font-size: 9px; }
.physical-formats { display: grid; gap: 4px; }
.diagnostic-label { color: #58718b; font-size: 9px; font-weight: 600; }
.physical-format-row { display: grid; grid-template-columns: 46px 1fr auto auto; gap: 7px; align-items: center; padding: 5px 7px; border-radius: 6px; background: rgba(255, 255, 255, .8); color: #58718b; font-size: 8px; }
.physical-format-row code { color: #15395f; font-size: 9px; font-weight: 700; }
.encoder-list { display: grid; gap: 6px; }
.encoder-row { display: grid; grid-template-columns: 1fr auto; gap: 5px 10px; align-items: center; padding: 8px; border-radius: 8px; background: #fff; }
.encoder-row > div { display: grid; gap: 2px; }
.encoder-row .encoder-actions { display: flex; flex-wrap: wrap; justify-content: flex-end; gap: 5px; }
.encoder-row strong { color: #1d1d1f; font-size: 10px; }
.encoder-row span { color: #6e6e73; font-size: 8px; }
.encoder-row .receiver-test-button { border-color: #b78a38; color: #7a5200; }
.encoder-row .self-test-result,
.encoder-row .self-test-error { grid-column: 1 / -1; font-size: 9px; line-height: 1.4; }
.encoder-row .self-test-result { color: #246a3a; }
.encoder-row .self-test-error { color: #b42318; }
.receiver-safety-panel,
.receiver-result-panel { display: grid; gap: 7px; padding: 10px; border: 1px solid #d6b45f; border-radius: 9px; background: #fff8e8; color: #704b08; }
.receiver-safety-panel strong,
.receiver-result-panel strong { font-size: 11px; }
.receiver-safety-panel p,
.receiver-result-panel p { margin: 0; font-size: 9px; line-height: 1.5; }
.receiver-safety-panel label { display: flex; align-items: flex-start; gap: 7px; font-size: 9px; line-height: 1.4; }
.receiver-safety-panel button,
.receiver-result-panel button { justify-self: start; padding: 7px 9px; border: 1px solid #b78a38; border-radius: 7px; background: #fff; color: #704b08; font-size: 9px; cursor: pointer; }
.receiver-safety-panel button:disabled,
.receiver-result-panel button:disabled { cursor: default; opacity: .55; }
.receiver-result-panel { border-color: #8ab99a; background: #eff9f2; color: #245b35; }
.receiver-result-panel > span { font-size: 8px; }
.receiver-result-panel > div { display: flex; flex-wrap: wrap; gap: 6px; }
.receiver-result-panel .receiver-failed-button { border-color: #d1a09b; color: #943b31; }
.receiver-observation { margin: 0; padding: 8px 9px; border-radius: 7px; background: #fff0ee; color: #943b31; font-size: 9px; line-height: 1.4; }
.receiver-observation.pass { background: #eaf7ee; color: #246a3a; }
.encoded-safety { margin: 0; padding-top: 7px; border-top: 1px solid #dbe6f2; color: #855a16; font-size: 9px; line-height: 1.45; }

.checkbox-item {
  display: flex;
  align-items: center;
  gap: 10px;
  margin-bottom: 10px;
  cursor: pointer;
  font-size: 13px;
  color: #1d1d1f;
}

.eq-bands {
  display: grid;
  gap: 5px;
  margin-top: 10px;
  font-size: 12px;
}
.eq-bands select { width: 100%; }

@media (max-width: 720px) {
  .selection-overview,
  .settings-grid,
  .listening-mode {
    grid-template-columns: 1fr;
  }
  .encoded-status-grid { grid-template-columns: 1fr; }
  .physical-format-row { grid-template-columns: 46px 1fr auto; }
  .physical-format-row span:last-child { grid-column: 2 / -1; }
  .mode-options { grid-template-columns: 1fr; }
  .encoded-playback-route { align-items: stretch; flex-direction: column; }
  .encoded-playback-route button { align-self: flex-start; }
  .device-grid {
    grid-template-columns: repeat(2, 1fr);
  }
  .feature-settings {
    padding-top: 16px;
    padding-left: 0;
    border-top: 1px solid #ececf0;
    border-left: 0;
  }
}
</style>
