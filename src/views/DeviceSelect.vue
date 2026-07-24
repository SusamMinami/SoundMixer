<template>
  <WizardLayout
    title="选择你的音响类型"
    :current-step="1"
    :total-steps="8"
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
            <small v-if="!device.measurable || device.id === '5.1'">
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
        <div class="settings-grid">
          <div class="output-settings">
            <div v-if="selectedType !== 'bluetooth-phone'" class="output-device">
              <label for="outputDevice">扫频输出设备</label>
              <select id="outputDevice" v-model="config.outputDeviceId">
                <option v-for="device in outputDevices" :key="device.id" :value="device.id">
                  {{ device.name }}{{ device.is_default ? '（系统默认）' : '' }} · {{ formatSampleRate(device.sample_rate) }}
                </option>
              </select>
              <div
                v-if="selectedOutputDevice"
                class="device-status"
                :class="{
                  ready: selectedOutputDevice.apo_enabled === true,
                  warning: selectedOutputDevice.apo_enabled === false,
                }"
              >
                <strong>
                  {{ selectedOutputDevice.channels }} 声道 · {{ formatSampleRate(selectedOutputDevice.sample_rate) }}
                </strong>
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
              </div>
              <p v-if="deviceError" class="error">{{ deviceError }}</p>
            </div>
            <p v-else class="error">
              手机直连蓝牙音响还缺少手机端扫频播放与时钟同步，当前不会进入测量。
            </p>
            <p
              v-if="selectedType === '5.1'"
              class="model-note"
              :class="{ warning: (selectedOutputDevice?.channels ?? 0) < 6 }"
            >
              {{
                (selectedOutputDevice?.channels ?? 0) >= 6
                  ? '将按六个离散声道执行五点测量，共 30 次扫频。'
                  : '所选输出设备不足 6 个离散声道，请选择 HDMI 或多声道 USB 声卡。'
              }}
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
import {
  getOutputDevices,
  openApoDeviceSelector,
  type AudioOutputDevice,
} from '../services/backend'
import {
  ambientNoiseProfile,
  calibrationResult,
  config,
  measurementResults,
  measurementSession,
  type DeviceType,
} from '../stores/tuning'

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
const selectedLayout = computed<SpeakerLayoutId>(
  () => layoutForDeviceType(selectedType.value),
)
const canProceed = computed(
  () => !!selectedType.value
    && selectedOption.value?.measurable === true
    && !!config.outputDeviceId
    && (
      selectedType.value !== '5.1'
      || (selectedOutputDevice.value?.channels ?? 0) >= 6
    ),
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
  measurementSession.value = null
  ambientNoiseProfile.value = null
  measurementResults.value = []
  calibrationResult.value = null
  router.push('/connect')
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
  .settings-grid {
    grid-template-columns: 1fr;
  }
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
