<template>
  <WizardLayout
    title="新建测量"
    variant="device-first"
    :current-step="1"
    :total-steps="wizardTotalSteps(selectedType, config.listeningMode)"
    :can-proceed="canProceed"
    @next="next"
    @back="back"
  >
    <template #footer-leading>
      <div class="footer-output-state" :class="footerOutputState.tone" role="status">
        <svg
          v-if="footerOutputState.tone === 'ready'"
          viewBox="0 0 20 20"
          aria-hidden="true"
        >
          <circle cx="10" cy="10" r="10" />
          <path d="m6.2 10.1 2.5 2.5 5.1-5.3" />
        </svg>
        <svg
          v-else-if="footerOutputState.tone !== 'waiting'"
          viewBox="0 0 20 20"
          aria-hidden="true"
        >
          <circle cx="10" cy="10" r="8.5" />
          <path d="M10 5.8v5.1M10 14.2h.01" />
        </svg>
        <span>{{ footerOutputState.text }}</span>
      </div>
    </template>

    <template #scene-caption>
      <template v-if="selectedOption">
        {{ selectedOption.name }} · {{ listeningModeLabel }}
      </template>
    </template>

    <div class="device-select">
      <h1 class="device-heading">音响与听音位</h1>

      <template v-if="selectedType !== 'bluetooth-phone'">
        <section class="device-field-row">
          <label class="field-label" for="outputDevice">输出设备</label>
          <div class="field-body">
            <select
              id="outputDevice"
              v-model="config.outputDeviceId"
              :disabled="runningReceiverTest || armingReceiverTest !== null || !outputDevices.length"
            >
              <option v-if="!outputDevices.length" value="" disabled>
                {{ deviceError ? '无可用输出设备' : '正在检测输出设备…' }}
              </option>
              <option v-for="device in outputDevices" :key="device.id" :value="device.id">
                {{ device.name }}{{ device.is_default ? '（系统默认）' : '' }}
              </option>
            </select>
            <div
              v-if="selectedOutputDevice"
              class="output-format-status"
              :class="{ warning: !outputLayoutReady }"
              :title="outputLayoutMessage"
            >
              PCM {{ formatChannels(selectedOutputDevice.channels) }} ·
              {{ formatSampleRate(selectedOutputDevice.sample_rate) }}
            </div>
            <p v-if="deviceError" class="error" role="alert">{{ deviceError }}</p>
          </div>
        </section>
      </template>

      <p v-else class="error inline-error" role="alert">
        手机直连蓝牙音响还缺少手机端扫频播放与时钟同步，当前不会进入测量。
      </p>

      <div
        v-if="blockingOutputMessage"
        class="blocking-notice"
        role="alert"
      >
        <strong>当前输出无法完成逐声道测量</strong>
        <span>{{ blockingOutputMessage }}</span>
      </div>

      <div
        v-if="encodedPlaybackCandidate && !outputLayoutReady"
        class="encoded-playback-route"
      >
        <div>
          <strong>可继续测试源码上混</strong>
          <span>
            返回首页选择同一 HDMI，低音量确认后可测试 AC-3/DTS 实时上混；
            逐声道测量仍受当前输出限制。
          </span>
        </div>
        <button type="button" @click="returnToUpmix">返回首页测试上混</button>
      </div>

      <section class="device-field-row device-type-row">
        <label class="field-label" for="deviceType">音响类型</label>
        <div class="field-body">
          <select
            id="deviceType"
            v-model="selectedType"
            :disabled="runningReceiverTest || armingReceiverTest !== null"
          >
            <option
              v-for="device in availableDeviceTypes"
              :key="device.id"
              :value="device.id"
            >
              {{ device.name }}{{ !device.measurable ? ' · 暂不可用' : '' }}
            </option>
          </select>
        </div>
      </section>

      <p v-if="selectedType === 'bluetooth-phone'" class="error inline-error" role="alert">
        当前音响类型暂不支持桌面扫频，请改用电脑蓝牙或有线输出。
      </p>

      <section v-if="selectedType" class="listening-section">
        <div class="mode-row">
          <span id="listeningModeLabel" class="field-label">听音用途</span>
          <div class="mode-options" role="group" aria-labelledby="listeningModeLabel">
            <button
              type="button"
              :class="{ active: config.listeningMode === 'fixed-position' }"
              :aria-pressed="config.listeningMode === 'fixed-position'"
              @click="config.listeningMode = 'fixed-position'"
            >
              固定听音位
            </button>
            <button
              type="button"
              :class="{ active: config.listeningMode === 'whole-room' }"
              :aria-pressed="config.listeningMode === 'whole-room'"
              @click="config.listeningMode = 'whole-room'"
            >
              全屋背景音乐
            </button>
          </div>
        </div>
        <p class="mode-description">{{ listeningModeDescription }}</p>
      </section>

      <section class="preference-list" aria-label="音响附加功能">
        <div class="preference-item">
          <label for="hasKnobs">高低音旋钮</label>
          <input
            id="hasKnobs"
            v-model="config.hasKnobs"
            class="switch-input"
            type="checkbox"
            role="switch"
          />
        </div>

        <div class="preference-item">
          <label for="hasApp">官方调音 App</label>
          <input
            id="hasApp"
            v-model="config.hasOfficialApp"
            class="switch-input"
            type="checkbox"
            role="switch"
          />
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
      </section>

      <section class="advanced-settings">
        <button
          id="advancedAudioToggle"
          type="button"
          class="advanced-toggle"
          :aria-expanded="advancedOpen"
          aria-controls="advancedAudioPanel"
          @click="toggleAdvancedSettings"
        >
          <span>高级音频设置</span>
          <svg
            viewBox="0 0 20 20"
            aria-hidden="true"
            :class="{ open: advancedOpen }"
          >
            <path d="m5.5 7.5 4.5 4.5 4.5-4.5" />
          </svg>
        </button>

        <div
          v-show="advancedOpen"
          id="advancedAudioPanel"
          class="advanced-panel"
          aria-labelledby="advancedAudioToggle"
        >
          <section v-if="selectedOutputDevice" class="advanced-group">
            <h2>输出与兼容性</h2>
            <div
              class="device-status"
              :class="{
                ready: platformCapabilities.supports_device_selector
                  && selectedOutputDevice.apo_enabled === true,
                warning: platformCapabilities.supports_device_selector
                  && selectedOutputDevice.apo_enabled === false,
              }"
            >
              <strong>
                {{ outputStatusTitle }}：{{ formatChannels(selectedOutputDevice.channels) }} ·
                {{ formatSampleRate(selectedOutputDevice.sample_rate) }}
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
            <p v-if="encodedPlaybackCandidate" class="hdmi-note">
              日常上混走 AC-3/DTS 源码；逐声道测量要求系统提供 4/6 声道 PCM。
            </p>
            <p v-if="selectedType === '2.1'" class="model-note">
              模拟 2.1 仍为两声道输出；音量测试后将增加三次低音炮整合测量，
              并给出分频、相位与音量建议。
            </p>
          </section>

          <section v-if="showEncodedDiagnostics" class="encoded-diagnostics">
            <div class="encoded-heading">
              <div>
                <strong>AC-3 / DTS 源码能力</strong>
                <span>停止上混后，可独立测试六声道源码输出。</span>
              </div>
              <button
                type="button"
                :disabled="checkingEncodedAudio"
                @click="checkEncodedAudio"
              >
                {{ checkingEncodedAudio ? '正在检查…' : '重新检查' }}
              </button>
            </div>

            <p v-if="encodedDiagnosticError" class="error" role="alert">
              {{ encodedDiagnosticError }}
            </p>

            <template v-if="encodedCapabilities && encoderAvailability">
              <p class="encoded-message">{{ encodedCapabilities.message }}</p>
              <div class="encoded-status-grid">
                <div :class="{
                  pass: encodedCapabilities.supports_ac3_transport,
                  warning: !encodedCapabilities.supports_ac3_transport,
                }">
                  <span>
                    {{ platformCapabilities.platform === 'windows'
                      ? 'WASAPI IEC 61937 AC-3 独占传输'
                      : 'Core Audio AC-3 传输' }}
                  </span>
                  <strong>
                    {{ encodedCapabilities.supports_ac3_transport ? '已枚举到' : '未枚举到' }}
                  </strong>
                </div>
                <div :class="{
                  pass: encodedCapabilities.supports_dts_transport,
                  warning: !encodedCapabilities.supports_dts_transport,
                }">
                  <span>DTS Core 传输</span>
                  <strong>
                    {{ encodedCapabilities.supports_dts_transport ? '可尝试 · 依赖功放' : '无候选格式' }}
                  </strong>
                </div>
                <div :class="{
                  pass: encoderAvailability.ffmpeg_available,
                  warning: !encoderAvailability.ffmpeg_available,
                }">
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
                  <code>{{ format.format_id.trim() || format.format_id_hex || '—' }}</code>
                  <span>{{ formatSampleRateRange(format.sample_rate_min, format.sample_rate_max) }}</span>
                  <span>{{ format.channels_per_frame || '动态' }} 声道</span>
                  <span v-if="format.is_current">当前格式</span>
                </div>
              </div>
              <p v-else class="encoded-message">未检测到相关物理格式。</p>

              <p class="encoded-message">{{ encoderAvailability.message }}</p>
              <div v-if="encoderAvailability.codecs.length" class="encoder-list">
                <div
                  v-for="codec in encoderAvailability.codecs"
                  :key="codec.codec"
                  class="encoder-row"
                >
                  <div>
                    <strong>{{ codec.codec_name }}</strong>
                    <span>
                      {{ codec.encoder }} · {{ formatBitrate(codec.nominal_bitrate_kbps) }}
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
                      独立诊断：HDMI 5.0 扫频
                    </button>
                  </div>
                  <span
                    v-if="encodedSelfTests[codec.codec]"
                    class="self-test-result"
                  >
                    通过 · {{ encodedSelfTests[codec.codec]!.encoded_frames }} 帧 ·
                    {{ formatBitrate(encodedSelfTests[codec.codec]!.average_bitrate_kbps) }} ·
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
              <p v-else class="encoded-message">未检测到可用编码器。</p>
              <div v-if="armedReceiverTest" class="receiver-safety-panel" role="alert">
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
              <div
                v-if="receiverTestReport && !receiverObservation"
                class="receiver-result-panel"
                role="status"
              >
                <strong>
                  {{ receiverTestReport.codec_name }} 已发送，
                  {{ platformCapabilities.platform === 'windows'
                    ? 'HDMI 独占模式已释放'
                    : 'PCM 格式与 hog mode 已恢复' }}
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
                已记录：{{ receiverObservation.codec === 'ac3'
                  ? 'AC-3'
                  : receiverObservation.codec === 'eac3'
                    ? 'Dolby Digital Plus'
                    : 'DTS Core' }}
                {{ receiverObservation.receiver_locked ? '所测声道解码正确' : '未正确解码' }}
              </p>
              <p class="encoded-safety">
                源码能力不影响本页“下一步”，逐声道测量仍需 PCM。
                日常上混请返回首页启动；停止或连续欠载时自动恢复 PCM。
              </p>
            </template>
          </section>
        </div>
      </section>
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
const advancedOpen = ref(false)
const selectedOutputDevice = computed(
  () => outputDevices.value.find((device) => device.id === config.outputDeviceId) ?? null,
)
const selectedOption = computed(
  () => deviceTypes.find((device) => device.id === selectedType.value) ?? null,
)
const listeningModeLabel = computed(
  () => config.listeningMode === 'whole-room' ? '全屋背景音乐' : '固定听音位',
)
const listeningModeDescription = computed(() => (
  config.listeningMode === 'whole-room'
    ? '在常用区域走动；粉红噪声空间平均，仅生成 PEQ。'
    : '围绕主听音位测量 7 个位置，支持相位校正。'
))
// 3.5 mm / analog stereo outputs only support 2.0 and 2.1 speaker layouts;
// multichannel layouts require an HDMI or USB output.
const expandedLayoutsAllowed = computed(() => {
  const device = selectedOutputDevice.value
  if (!device) return true
  return device.is_hdmi || device.is_usb
})
const availableDeviceTypes = computed(() => deviceTypes.filter((device) => (
  expandedLayoutsAllowed.value
  || (device.id !== '4.0' && device.id !== '5.1')
  // Keep an already selected multichannel system visible and blocked if the
  // output cannot address it. Never silently change it to a stereo system.
  || device.id === selectedType.value
)))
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
    || (expandedLayoutsAllowed.value && (selectedOutputDevice.value?.channels ?? 0) === requiredOutputChannels.value),
)
const outputStatusTitle = computed(() => (
  platformCapabilities.platform === 'windows'
    ? 'Windows 当前混音'
    : 'Core Audio 当前输出'
))
const outputLayoutMessage = computed(() => {
  if (isDiscreteSurround.value && !expandedLayoutsAllowed.value) {
    return '所选音响系统需要 HDMI 或 USB 多声道输出，当前设备无法逐声道测量。请更换输出设备或明确选择其他音响系统。'
  }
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
const blockingOutputMessage = computed(() => (
  selectedOutputDevice.value && isDiscreteSurround.value && !outputLayoutReady.value
    ? outputLayoutMessage.value
    : ''
))
const footerOutputState = computed<{
  tone: 'waiting' | 'ready' | 'warning' | 'error'
  text: string
}>(() => {
  if (selectedType.value === 'bluetooth-phone') {
    return { tone: 'warning', text: '当前音响类型暂不支持桌面测量' }
  }
  if (deviceError.value) {
    return { tone: 'error', text: '输出设备不可用' }
  }
  const device = selectedOutputDevice.value
  if (!device) {
    return { tone: 'waiting', text: '正在检测输出设备' }
  }
  if (!Number.isFinite(device.channels)) {
    return { tone: 'warning', text: '仅检测到 — 声道输出' }
  }
  if (isDiscreteSurround.value && !outputLayoutReady.value) {
    return { tone: 'warning', text: `仅检测到 ${device.channels} 声道输出` }
  }
  return { tone: 'ready', text: `已检测到 ${device.channels} 声道输出` }
})
const advancedActive = computed(() => (
  armingReceiverTest.value !== null
  || armedReceiverTest.value !== null
  || runningReceiverTest.value
  || runningEncodedSelfTest.value !== null
  || receiverSafetyConfirmed.value
  || recordingReceiverObservation.value
  || (receiverTestReport.value !== null && receiverObservation.value === null)
))

function formatSampleRate(sampleRate: number | null | undefined) {
  if (!Number.isFinite(sampleRate) || (sampleRate as number) <= 0) return '—'
  const rate = sampleRate as number
  return rate % 1000 === 0
    ? `${rate / 1000} kHz`
    : `${(rate / 1000).toFixed(1)} kHz`
}

function formatChannels(channels: number | null | undefined) {
  return Number.isFinite(channels) && (channels as number) >= 0
    ? `${channels} 声道`
    : '—'
}

function formatBitrate(kbps: number | null | undefined) {
  return Number.isFinite(kbps) && (kbps as number) >= 0
    ? `${(kbps as number).toFixed(1)} kbps`
    : '—'
}

function formatSampleRateRange(
  minimum: number | null | undefined,
  maximum: number | null | undefined,
) {
  if (!Number.isFinite(minimum) || !Number.isFinite(maximum)) return '—'
  const min = minimum as number
  const max = maximum as number
  if (min <= 0 && max <= 0) return '动态采样率'
  if (Math.abs(min - max) < 0.5) return formatSampleRate(max)
  return `${formatSampleRate(min)}–${formatSampleRate(max)}`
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

function toggleAdvancedSettings() {
  if (advancedOpen.value && advancedActive.value) return
  advancedOpen.value = !advancedOpen.value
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
watch(advancedActive, (active) => {
  if (active) advancedOpen.value = true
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
  --device-line: #e1e8f0;
  --device-line-soft: #e8eef5;
  --device-muted: #526a82;
  width: 100%;
  max-width: 100%;
  color: var(--metro-text, #102a43);
}

.device-select button:focus-visible,
.device-select select:focus-visible,
.switch-input:focus-visible {
  outline: 2px solid var(--metro-accent, #0a64c8);
  outline-offset: 2px;
}

.device-heading {
  margin: 0 0 26px;
  color: var(--metro-text, #102a43);
  font-size: 22px;
  font-weight: 650;
  line-height: 1.25;
  letter-spacing: 0;
}

.field-label {
  color: var(--metro-text, #102a43);
  font-size: 14px;
  font-weight: 600;
  line-height: 32px;
  white-space: nowrap;
}

.device-field-row {
  display: grid;
  grid-template-columns: 84px minmax(0, 1fr);
  column-gap: 8px;
  align-items: start;
  min-width: 0;
  padding: 0 0 10px;
  border-bottom: 1px solid var(--device-line);
}

.device-type-row {
  padding-top: 20px;
  padding-bottom: 18px;
}

.field-body {
  display: grid;
  min-width: 0;
  gap: 5px;
}

.is-device-first-step .device-select select {
  width: 100%;
  min-width: 0;
  min-height: 32px;
  height: 32px;
  padding: 4px 16px 4px 9px;
  border: 1px solid var(--metro-border, #c5d2e0);
  border-radius: 0;
  background-color: var(--metro-surface, #fff);
  color: var(--metro-text, #102a43);
  font-size: 13px;
  line-height: 1.2;
}

.is-device-first-step .device-select select:hover:not(:disabled) {
  border-color: var(--metro-border-strong, #8ea5bc);
}

.is-device-first-step .device-select select:disabled {
  cursor: not-allowed;
  opacity: 0.62;
}

.output-format-status {
  display: flex;
  align-items: center;
  gap: 6px;
  min-width: 0;
  padding-left: 2px;
  color: var(--device-muted);
  font-size: 11.5px;
  line-height: 1.35;
  white-space: nowrap;
}

.output-format-status::before {
  width: 6px;
  height: 6px;
  flex: none;
  border-radius: 50%;
  background: #8ea5bc;
  content: "";
}

.output-format-status.warning {
  color: #80550a;
}

.output-format-status.warning::before {
  background: #c88a12;
}

.device-select .error {
  margin: 0;
  color: #b42318;
  font-size: 11.5px;
  line-height: 1.45;
  overflow-wrap: anywhere;
}

.device-select .inline-error {
  margin: 10px 0 0;
  padding: 8px 9px;
  border-left: 3px solid #b42318;
  border-radius: 0;
  background: #fff3f1;
}

.blocking-notice {
  display: grid;
  gap: 3px;
  margin-top: 10px;
  padding: 9px 10px;
  border-left: 3px solid #b42318;
  border-radius: 0;
  background: #fff5f3;
  color: #81271e;
  font-size: 11px;
  line-height: 1.45;
}

.blocking-notice strong {
  color: #8f2118;
  font-size: 11.5px;
  font-weight: 650;
}

.blocking-notice + .device-type-row,
.encoded-playback-route + .device-type-row {
  margin-top: 12px;
}

.encoded-playback-route {
  display: grid;
  gap: 6px;
  margin-top: 10px;
  padding: 9px 10px;
  border-left: 3px solid var(--metro-accent, #0a64c8);
  border-radius: 0;
  background: #f1f7fd;
  color: #294f72;
  font-size: 11px;
  line-height: 1.45;
}

.encoded-playback-route div {
  display: grid;
  gap: 2px;
}

.encoded-playback-route strong {
  font-size: 11.5px;
  line-height: 1.4;
}

.encoded-playback-route span {
  font-size: 10.5px;
  line-height: 1.45;
}

.encoded-playback-route button {
  justify-self: start;
  min-height: 28px;
  padding: 4px 8px;
  border: 1px solid var(--metro-border-strong, #8ea5bc);
  border-radius: 0;
  background: var(--metro-surface, #fff);
  color: var(--metro-accent, #0a64c8);
  cursor: pointer;
  font-size: 11px;
  font-weight: 600;
}

.encoded-playback-route button:hover {
  border-color: var(--metro-accent, #0a64c8);
  background: #e8f2fc;
}

.listening-section {
  padding: 19px 0 17px;
  border-bottom: 1px solid var(--device-line);
}

.mode-row {
  display: grid;
  grid-template-columns: 78px minmax(0, 1fr);
  column-gap: 0;
  align-items: center;
  min-width: 0;
}

.device-select .mode-options {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  min-width: 0;
  overflow: hidden;
  border: 1px solid var(--metro-border-strong, #8ea5bc);
  border-radius: 0;
  background: var(--metro-border-strong, #8ea5bc);
}

.device-select .mode-options button {
  min-width: 0;
  min-height: 30px;
  height: 30px;
  padding: 4px 5px;
  border: 0;
  border-radius: 0;
  background: #fff;
  box-shadow: none;
  color: #263f57;
  font-size: 12px;
  font-weight: 600;
  line-height: 1.2;
  text-align: center;
  white-space: nowrap;
}

.device-select .mode-options button + button {
  border-left: 1px solid #cbd8e6;
}

.device-select .mode-options button:hover:not(.active) {
  background: #f1f6fb;
}

.device-select .mode-options button.active,
.device-select .mode-options button.active:hover {
  background: var(--metro-accent, #0a64c8);
  box-shadow: none;
  color: #fff;
}

.device-select .mode-options button:focus-visible {
  position: relative;
  z-index: 1;
  outline-offset: -2px;
}

.mode-description {
  margin: 8px 0 0;
  color: var(--device-muted);
  font-size: 11.5px;
  line-height: 1.45;
}

.preference-list {
  border-bottom: 1px solid var(--device-line);
}

.preference-item {
  display: flex;
  min-height: 52px;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
  border-bottom: 1px solid var(--device-line-soft);
}

.preference-item:has(+ .eq-bands) {
  border-bottom: 0;
}

.preference-item label {
  color: var(--metro-text, #102a43);
  cursor: pointer;
  font-size: 14px;
  font-weight: 600;
  line-height: 1.35;
}

.switch-input {
  position: relative;
  width: 40px;
  height: 22px;
  flex: none;
  margin: 0;
  border: 1px solid var(--metro-border-strong, #8ea5bc);
  border-radius: 0;
  appearance: none;
  -webkit-appearance: none;
  background: #e5ebf1;
  cursor: pointer;
  transition: background-color 150ms ease, border-color 150ms ease;
}

.switch-input::after {
  position: absolute;
  top: 2px;
  left: 2px;
  width: 16px;
  height: 16px;
  border: 1px solid #aebfd0;
  border-radius: 0;
  background: var(--metro-surface, #fff);
  content: "";
  transition: transform 150ms ease, border-color 150ms ease;
}

.switch-input:checked {
  border-color: var(--metro-accent, #0a64c8);
  background: var(--metro-accent, #0a64c8);
}

.switch-input:checked::after {
  border-color: transparent;
  transform: translateX(18px);
}

.switch-input:disabled {
  cursor: not-allowed;
  opacity: 0.55;
}

.device-select .eq-bands {
  display: grid;
  grid-template-columns: 84px minmax(0, 1fr);
  gap: 8px;
  align-items: center;
  margin: 0;
  padding: 2px 0 11px;
  border-bottom: 1px solid var(--device-line-soft);
  color: var(--metro-text, #102a43);
  font-size: 11.5px;
}

.is-device-first-step .device-select .eq-bands select {
  min-height: 30px;
  height: 30px;
  font-size: 11.5px;
}

.advanced-settings {
  min-width: 0;
}

.advanced-toggle {
  display: flex;
  width: 100%;
  min-height: 52px;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
  padding: 0;
  border: 0;
  border-radius: 0;
  background: transparent;
  color: var(--metro-text, #102a43);
  font-size: 13.5px;
  font-weight: 600;
  text-align: left;
}

.advanced-toggle:hover {
  color: var(--metro-accent, #0a64c8);
}

.advanced-toggle svg {
  width: 16px;
  height: 16px;
  flex: none;
  fill: none;
  stroke: currentColor;
  stroke-linecap: round;
  stroke-linejoin: round;
  stroke-width: 1.7;
  transition: transform 160ms ease;
}

.advanced-toggle svg.open {
  transform: rotate(180deg);
}

.advanced-panel {
  display: grid;
  min-width: 0;
  gap: 14px;
  padding: 4px 0 6px;
  border-top: 1px solid var(--device-line);
}

.advanced-group {
  display: grid;
  min-width: 0;
  gap: 8px;
}

.advanced-group h2 {
  margin: 3px 0 0;
  color: #294761;
  font-size: 12px;
  font-weight: 650;
  line-height: 1.35;
}

.device-status {
  display: grid;
  min-width: 0;
  gap: 4px;
  padding: 8px 10px;
  border-left: 3px solid #9db0c3;
  border-radius: 0;
  background: #f3f7fb;
  color: var(--device-muted);
  font-size: 11px;
  line-height: 1.45;
  overflow-wrap: anywhere;
}

.device-status strong {
  color: var(--metro-text, #102a43);
  font-size: 11.5px;
  line-height: 1.4;
}

.device-status.ready {
  border-left-color: #9db0c3;
  background: #f3f7fb;
  color: var(--device-muted);
}

.device-status.warning {
  border-left-color: #b97900;
  background: #fff7e8;
  color: #795207;
}

.device-status button {
  justify-self: start;
  min-height: 28px;
  margin-top: 3px;
  padding: 4px 8px;
  border: 1px solid #c2a15f;
  border-radius: 0;
  background: var(--metro-surface, #fff);
  color: #795207;
  cursor: pointer;
  font-size: 11px;
}

.device-status button:disabled {
  cursor: default;
  opacity: 0.6;
}

.model-note {
  margin: 0;
  color: var(--device-muted);
  font-size: 11px;
  line-height: 1.5;
}

.model-note.warning {
  color: #795207;
}

.hdmi-note {
  margin: 0;
  color: var(--device-muted);
  font-size: 11px;
  line-height: 1.5;
}

.encoded-diagnostics {
  display: grid;
  min-width: 0;
  gap: 9px;
  padding-top: 10px;
  border-top: 1px solid var(--device-line);
}

.encoded-heading {
  display: flex;
  align-items: flex-start;
  justify-content: space-between;
  gap: 8px;
  flex-wrap: wrap;
}

.encoded-heading div {
  display: grid;
  flex: 1 1 100%;
  gap: 2px;
}

.encoded-heading strong {
  color: #173b60;
  font-size: 12px;
}

.encoded-heading span {
  color: var(--device-muted);
  font-size: 11px;
  line-height: 1.45;
}

.encoded-heading button,
.encoder-row button {
  flex: none;
  min-height: 28px;
  padding: 4px 8px;
  border: 1px solid #adc0d5;
  border-radius: 0;
  background: var(--metro-surface, #fff);
  color: #174f83;
  cursor: pointer;
  font-size: 11px;
}

.encoded-heading button:hover:not(:disabled),
.encoder-row button:hover:not(:disabled) {
  border-color: var(--metro-accent, #0a64c8);
  background: #edf5fc;
}

.encoded-heading button:disabled,
.encoder-row button:disabled {
  cursor: default;
  opacity: 0.55;
}

.encoded-message {
  margin: 0;
  color: var(--device-muted);
  font-size: 11px;
  line-height: 1.5;
}

.encoded-status-grid {
  display: grid;
}

.encoded-status-grid div {
  display: flex;
  align-items: baseline;
  justify-content: space-between;
  gap: 8px;
  padding: 6px 0;
  border-bottom: 1px solid var(--device-line-soft);
  background: transparent;
  color: var(--metro-text, #102a43);
}

.encoded-status-grid div:last-child {
  border-bottom: 0;
}

.encoded-status-grid span,
.encoded-status-grid strong {
  font-size: 11px;
  line-height: 1.4;
}

.encoded-status-grid span {
  color: var(--device-muted);
}

.encoded-status-grid strong {
  flex: none;
  text-align: right;
  font-weight: 600;
}

.encoded-status-grid div.warning strong {
  color: #80550a;
}

.physical-formats {
  display: grid;
  gap: 0;
}

.diagnostic-label {
  padding-bottom: 4px;
  color: var(--device-muted);
  font-size: 11px;
  font-weight: 600;
}

.physical-format-row {
  display: grid;
  grid-template-columns: 56px minmax(0, 1fr);
  gap: 2px 8px;
  align-items: center;
  padding: 6px 0;
  border-bottom: 1px solid var(--device-line-soft);
  background: transparent;
  color: var(--device-muted);
  font-size: 10.5px;
  line-height: 1.4;
  overflow-wrap: anywhere;
}

.physical-format-row code {
  color: #173b60;
  font-size: 10.5px;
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
  gap: 7px;
  align-items: center;
  padding: 9px 0;
  border-bottom: 1px solid var(--device-line-soft);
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
  font-size: 11.5px;
}

.encoder-row span {
  color: var(--device-muted);
  font-size: 10.5px;
  line-height: 1.4;
}

.encoder-row .receiver-test-button {
  border-color: #c8aa72;
  color: #795207;
}

.encoder-row .self-test-result,
.encoder-row .self-test-error {
  grid-column: 1 / -1;
  font-size: 10.5px;
  line-height: 1.45;
}

.encoder-row .self-test-result {
  color: var(--device-muted);
}

.encoder-row .self-test-error {
  color: #b42318;
}

.receiver-safety-panel,
.receiver-result-panel {
  display: grid;
  gap: 7px;
  padding: 9px 10px 10px 12px;
  border-left: 3px solid #b97900;
  border-radius: 0;
  background: #fff7e8;
  color: #704b08;
}

.receiver-safety-panel strong,
.receiver-result-panel strong {
  font-size: 11.5px;
  line-height: 1.4;
}

.receiver-safety-panel p,
.receiver-result-panel p {
  margin: 0;
  font-size: 11px;
  line-height: 1.5;
}

.receiver-safety-panel label {
  display: flex;
  align-items: flex-start;
  gap: 7px;
  font-size: 11px;
  line-height: 1.45;
}

.receiver-safety-panel input[type="checkbox"] {
  margin-top: 2px;
  accent-color: #b97900;
}

.receiver-safety-panel button,
.receiver-result-panel button {
  justify-self: start;
  min-height: 30px;
  padding: 5px 9px;
  border: 1px solid #b97900;
  border-radius: 0;
  background: var(--metro-surface, #fff);
  color: #704b08;
  cursor: pointer;
  font-size: 11px;
  font-weight: 600;
}

.receiver-safety-panel button:disabled,
.receiver-result-panel button:disabled {
  cursor: default;
  opacity: 0.55;
}

.receiver-result-panel {
  border-left-color: #8da5bc;
  background: #f3f7fb;
  color: #294f72;
}

.receiver-result-panel > span {
  font-size: 10.5px;
}

.receiver-result-panel > div {
  display: flex;
  flex-wrap: wrap;
  gap: 6px;
}

.receiver-result-panel button {
  border-color: #adc0d5;
  color: #174f83;
}

.receiver-result-panel .receiver-failed-button {
  border-color: #d5b2ad;
  color: #8d352b;
}

.receiver-observation {
  margin: 0;
  padding: 7px 9px;
  border-left: 3px solid #c86a5d;
  border-radius: 0;
  background: #fff3f1;
  color: #8d352b;
  font-size: 11px;
  line-height: 1.45;
}

.receiver-observation.pass {
  border-left-color: #9db0c3;
  background: #f3f7fb;
  color: var(--device-muted);
}

.encoded-safety {
  margin: 0;
  padding-top: 8px;
  border-top: 1px solid var(--device-line);
  color: #795207;
  font-size: 11px;
  line-height: 1.5;
}

.footer-output-state {
  display: flex;
  min-width: 0;
  align-items: center;
  gap: 7px;
  color: #536a80;
  font-size: 13px;
  line-height: 1.3;
}

.footer-output-state svg {
  width: 17px;
  height: 17px;
  flex: none;
  fill: none;
  stroke: currentColor;
  stroke-linecap: round;
  stroke-linejoin: round;
  stroke-width: 1.7;
}

.footer-output-state span {
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.footer-output-state.ready {
  color: #17764b;
}

.footer-output-state.ready svg {
  width: 16px;
  height: 16px;
  color: #069d2c;
}

.footer-output-state.ready circle {
  fill: currentColor;
  stroke: none;
}

.footer-output-state.ready path {
  stroke: #fff;
}

.footer-output-state.warning {
  color: #83570a;
}

.footer-output-state.error {
  color: #b42318;
}

@media (prefers-reduced-motion: reduce) {
  .switch-input,
  .switch-input::after,
  .advanced-toggle svg {
    transition: none;
  }
}
</style>
