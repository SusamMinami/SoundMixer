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
              <span>沙发、桌面或家庭影院甜点位；五点 ESS，支持相位校正。</span>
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
              v-if="isDiscreteSurround && platformCapabilities.supports_endpoint_metadata"
              class="hdmi-note"
            >
              声道数来自 Windows/驱动协商，不代表软件已经识别到每只实体音箱；正式测量前必须逐声道试听。
              电脑经电视再到功放时，优先使用 eARC 直通，或将电脑直接接入功放的 HDMI 输入。
            </p>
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
import { computed, onMounted, ref } from 'vue'
import { useRouter } from 'vue-router'
import SpeakerLayout3D from '../components/SpeakerLayout3D.vue'
import WizardLayout from '../components/WizardLayout.vue'
import { layoutForDeviceType, type SpeakerLayoutId } from '../models/speakerLayouts'
import { wizardTotalSteps } from '../models/workflow'
import {
  getOutputDevices,
  openApoDeviceSelector,
  type AudioOutputDevice,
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
const selectedOutputDevice = computed(
  () => outputDevices.value.find((device) => device.id === config.outputDeviceId) ?? null,
)
const selectedOption = computed(
  () => deviceTypes.find((device) => device.id === selectedType.value) ?? null,
)
const isDiscreteSurround = computed(
  () => selectedType.value === '4.0' || selectedType.value === '5.1',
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
    return '当前 HDMI 链只向 Windows 回报立体声。电视可能没有把功放的多声道能力通过 EDID 转发回来。'
  }
  return platformCapabilities.platform === 'windows'
    ? `所选输出设备当前不是 ${requiredOutputChannels.value} 声道，请先在 Windows 扬声器配置中切换为对应布局。`
    : `所选 Core Audio 设备当前不是 ${requiredOutputChannels.value} 声道，请先在“音频 MIDI 设置”中配置对应布局。`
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
  .mode-options { grid-template-columns: 1fr; }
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
