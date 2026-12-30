<template>
  <div class="complete-page" :class="{ 'is-response-view': activeTab === 'response' }">
    <header class="app-header">
      <button
        type="button"
        class="back-button"
        :disabled="profileSwitching"
        @click="requestBack"
      >
        <svg viewBox="0 0 24 24" aria-hidden="true">
          <path d="M20 12H4" />
          <path d="m10.5 5.5-6.5 6.5 6.5 6.5" />
        </svg>
        <span>{{ backLabel }}</span>
      </button>

      <div class="profile-field">
        <span class="profile-label">当前方案</span>
        <label class="profile-select">
          <span class="sr-only">切换当前编辑方案</span>
          <select
            :value="selectedProfileValue"
            :disabled="profileSwitching"
            aria-label="当前方案"
            @change="requestProfileChange"
          >
            <option
              v-for="option in profileOptions"
              :key="option.id"
              :value="option.id"
            >
              {{ option.name }}
            </option>
          </select>
          <svg class="select-chevron" viewBox="0 0 24 24" aria-hidden="true">
            <path d="m5 9 7 7 7-7" />
          </svg>
        </label>
      </div>

      <div class="device-display" :title="fullDeviceLabel">
        <span>{{ deviceLabel }}</span>
      </div>
    </header>

    <nav class="view-tabs" aria-label="方案视图">
      <div class="tab-list" role="tablist" aria-label="调整方案">
        <button
          id="equalizer-tab"
          type="button"
          role="tab"
          class="tab-button"
          :class="{ active: activeTab === 'equalizer' }"
          :aria-selected="activeTab === 'equalizer'"
          aria-controls="equalizer-panel"
          @click="activateTab('equalizer')"
        >
          均衡器
        </button>
        <button
          id="response-tab"
          type="button"
          role="tab"
          class="tab-button"
          :class="{ active: activeTab === 'response' }"
          :aria-selected="activeTab === 'response'"
          aria-controls="response-panel"
          @click="activateTab('response')"
        >
          频响曲线
        </button>
      </div>

      <div class="tab-actions" :class="{ 'show-view-selector': activeTab === 'response' }">
        <label class="tab-select channel-select">
          <span class="sr-only">查看声道</span>
          <select v-model="selectedChannelId" aria-label="查看声道">
            <option value="all">全部声道</option>
            <option
              v-for="channel in channelOptions"
              :key="channel.id"
              :value="channel.id"
            >
              {{ channel.label }}
            </option>
          </select>
          <svg class="select-chevron" viewBox="0 0 24 24" aria-hidden="true">
            <path d="m5 9 7 7 7-7" />
          </svg>
        </label>

        <label v-if="activeTab === 'response'" class="tab-select response-view-select">
          <span class="sr-only">频响显示方式</span>
          <select v-model="responseView" aria-label="频响显示方式">
            <option value="response">频率响应</option>
            <option value="waterfall">时间衰减</option>
          </select>
          <svg class="select-chevron" viewBox="0 0 24 24" aria-hidden="true">
            <path d="m5 9 7 7 7-7" />
          </svg>
        </label>
      </div>
    </nav>

    <div
      v-show="activeTab === 'equalizer'"
      id="equalizer-panel"
      class="equalizer-workspace"
      role="tabpanel"
      aria-labelledby="equalizer-tab"
    >
      <main class="equalizer-stage">
        <GraphicEqualizer
          v-if="calibrationResult && isPro"
          :key="equalizerEditorKey"
          ref="equalizer"
          v-model="config.customCurve"
          class="equalizer-component"
          :result="calibrationResult"
          :channel-id="selectedChannelId"
        />
        <div v-else class="stage-empty">
          <template v-if="!isPro">
            <strong>均衡器微调为专业版功能</strong>
            <span>升级后可调整 32 段用户音色并保存到方案。</span>
            <button type="button" class="text-action" @click="router.push('/account')">
              查看专业版
            </button>
          </template>
          <template v-else>
            <strong>尚未生成可编辑的校正方案</strong>
            <span>完成测量并生成校正后，可在这里微调各频段。</span>
          </template>
        </div>
      </main>

      <footer class="equalizer-dock" aria-label="均衡器调整">
        <div class="band-readout" aria-live="polite">
          <strong>{{ currentFrequencyLabel }}</strong>
        </div>

        <div class="gain-stepper">
          <button
            type="button"
            class="stepper-button"
            :disabled="!equalizer"
            :aria-label="`降低 ${currentFrequencyLabel} 0.5 dB`"
            @click="adjustCurrentGain(-0.5)"
          >
            <svg viewBox="0 0 24 24" aria-hidden="true">
              <path d="M4 12h16" />
            </svg>
          </button>
          <output class="gain-value" aria-live="polite">{{ formattedGain }}</output>
          <button
            type="button"
            class="stepper-button"
            :disabled="!equalizer"
            :aria-label="`提高 ${currentFrequencyLabel} 0.5 dB`"
            @click="adjustCurrentGain(0.5)"
          >
            <svg viewBox="0 0 24 24" aria-hidden="true">
              <path d="M12 4v16M4 12h16" />
            </svg>
          </button>
        </div>

        <button
          type="button"
          class="dock-button undo-button"
          :disabled="!equalizer || !canUndo"
          @click="undoEqualizer"
        >
          <svg viewBox="0 0 24 24" aria-hidden="true">
            <path d="M9 14 4 9l5-5" />
            <path d="M4 9h10.5a5.5 5.5 0 0 1 0 11H11" />
          </svg>
          <span>撤销</span>
        </button>

        <button
          type="button"
          class="dock-button reset-button"
          :disabled="!equalizer"
          @click="resetEqualizer"
        >
          <svg viewBox="0 0 24 24" aria-hidden="true">
            <path d="M3 12a9 9 0 1 0 9-9 9.75 9.75 0 0 0-6.74 2.74L3 8" />
            <path d="M3 3v5h5" />
          </svg>
          <span>重置</span>
        </button>

        <button
          type="button"
          class="save-button"
          :disabled="saveDisabled"
          @click="openSaveDialog"
        >
          保存
        </button>
      </footer>
    </div>

    <section
      v-show="activeTab === 'response'"
      id="response-panel"
      class="response-workspace"
      role="tabpanel"
      aria-labelledby="response-tab"
    >
      <div class="response-stage">
        <div class="response-scroll">
          <div class="response-viewport">
            <AcousticResultChart
              v-if="calibrationResult"
              class="response-chart"
              :result="calibrationResult"
              :measurements="chartMeasurements"
              :verification-results="verificationResults"
              :compact="true"
              :channel-id="selectedChannelId"
              :view="responseView"
            />
            <div v-else class="stage-empty">
              <strong>暂无可显示的频响结果</strong>
              <span>完成测量并生成校正后，可在这里查看频率响应和时间衰减。</span>
            </div>
          </div>

          <div class="response-more">
            <div class="tools-surface">
              <section class="tools-head">
                <div>
                  <span class="eyebrow">更多工具</span>
                  <h2>测量、应用与上混</h2>
                  <p>保留现有测量与系统应用功能，保存仍可通过右下角按钮完成。</p>
                </div>
                <div class="tools-actions">
                  <button
                    type="button"
                    class="btn btn-secondary"
                    :disabled="profileSwitching || busy"
                    @click="requestNewMeasurement"
                  >
                    新建测量
                  </button>
                  <button
                    v-if="!isPro"
                    type="button"
                    class="btn btn-primary"
                    @click="router.push('/account')"
                  >
                    升级专业版
                  </button>
                  <button
                    v-else-if="applied && editingActiveProfile"
                    type="button"
                    class="btn btn-secondary"
                    :disabled="
                      busy
                      || verificationBusy
                      || !platformCapabilities.supports_system_eq_toggle
                    "
                    @click="toggleAB"
                  >
                    {{ correctionEnabled ? 'A：试听原始声音' : 'B：试听校正声音' }}
                  </button>
                  <button
                    v-else-if="platformCapabilities.supports_system_eq_apply"
                    type="button"
                    class="btn btn-primary"
                    :disabled="busy || verificationBusy || !systemEqReady"
                    @click="apply"
                  >
                    {{ busy ? '正在应用…' : '应用到系统' }}
                  </button>
                </div>
              </section>

              <div
                v-if="
                  isPro
                  && eqStatus?.backend === 'equalizer-apo'
                  && eqStatus.device_apo_enabled !== true
                "
                class="apo-warning"
              >
                <div>
                  <strong>Windows 系统 EQ 尚未就绪</strong>
                  <span>{{ eqStatus?.message || '正在检查所选输出设备' }}</span>
                </div>
                <button
                  v-if="eqStatus?.installed"
                  type="button"
                  class="btn btn-secondary"
                  :disabled="busy"
                  @click="openSelector"
                >
                  打开 Device Selector
                </button>
                <button type="button" class="btn btn-secondary" :disabled="busy" @click="refreshEqStatus">
                  重新检查
                </button>
              </div>

              <section v-if="hasMultichannelLayout" class="tools-section upmix-settings">
                <div class="section-header">
                  <div>
                    <span class="eyebrow">2.0 → {{ config.deviceType }} 上混</span>
                    <h2>立体声环绕上混</h2>
                    <p>频域分解中心与环境声，原生多声道内容自动旁路。</p>
                  </div>
                  <label v-if="platformCapabilities.supports_system_upmix" class="switch-row">
                    <input v-model="config.upmixEnabled" type="checkbox">
                    <span>{{ config.upmixEnabled ? '保存上混参数' : '不保存' }}</span>
                  </label>
                </div>
                <div v-if="!platformCapabilities.supports_system_upmix" class="upmix-unavailable">
                  <strong>当前平台暂不支持系统级上混</strong>
                  <span>当前音频后端无法提供四声道或六声道实时输出。</span>
                </div>
                <template v-else-if="config.upmixEnabled">
                  <div class="upmix-modes">
                    <button
                      v-for="mode in upmixModes"
                      :key="mode.id"
                      type="button"
                      :class="{ active: config.upmixMode === mode.id }"
                      @click="selectUpmixMode(mode.id)"
                    >
                      <strong>{{ mode.name }}</strong>
                      <span>{{ mode.description }}</span>
                    </button>
                  </div>
                  <div class="upmix-controls">
                    <label v-if="config.deviceType === '5.1'">
                      <span>中置提取 <strong>{{ config.upmixCenterGain.toFixed(1) }} dB</strong></span>
                      <input v-model.number="config.upmixCenterGain" type="range" min="-9" max="0" step="0.5">
                    </label>
                    <label>
                      <span>环绕环境声 <strong>{{ config.upmixSurroundGain.toFixed(1) }} dB</strong></span>
                      <input v-model.number="config.upmixSurroundGain" type="range" min="-12" max="-1" step="0.5">
                    </label>
                    <label>
                      <span>环境分离强度 <strong>{{ Math.round(config.upmixAmbience * 100) }}%</strong></span>
                      <input v-model.number="config.upmixAmbience" type="range" min="0.2" max="1" step="0.05">
                    </label>
                    <label v-if="config.deviceType === '5.1'" class="lfe-option">
                      <input v-model="config.upmixLfeEnabled" type="checkbox">
                      <span>生成保守 LFE（默认由功放 bass management 处理）</span>
                    </label>
                    <label class="lfe-option" :title="config.upmixMode !== 'cinema' ? '音乐、氛围模式可启用高频修复' : '电影模式禁用高频修复，音乐、氛围偏好保留'">
                      <input
                        type="checkbox"
                        :checked="config.upmixMode !== 'cinema' && config.upmixHfRestoreEnabled"
                        :disabled="config.upmixMode === 'cinema'"
                        @change="setUpmixHfRestorePreference"
                      >
                      <span>{{ config.upmixMode !== 'cinema' ? '按需高频修复' : '高频修复（音乐、氛围可用）' }}</span>
                    </label>
                  </div>
                  <div class="upmix-validation">
                    <button
                      type="button"
                      class="btn btn-secondary"
                      :disabled="previewingUpmix"
                      @click="validateUpmix"
                    >
                      {{ previewingUpmix ? '正在自检…' : '运行算法自检' }}
                    </button>
                    <button
                      v-if="isPro"
                      type="button"
                      class="btn btn-primary"
                      :disabled="saveDisabled"
                      @click="openSaveDialog"
                    >
                      保存并应用上混
                    </button>
                    <span v-if="upmixPreview">
                      {{ upmixPreview.latency_samples }} 样本延迟 · 下混相对误差
                      {{ upmixPreview.downmix_error_db.toFixed(1) }} dB
                    </span>
                  </div>
                </template>
              </section>

              <section
                v-if="
                  isPro
                  && calibrationResult
                  && platformCapabilities.supports_post_correction_verification
                  && measurementSession
                  && hasMatchingMeasurementSession
                "
                class="tools-section verification-section"
              >
                <VerificationPanel
                  :ready="applied && correctionEnabled && editingActiveProfile"
                  @busy="verificationBusy = $event"
                />
              </section>
            </div>
          </div>
        </div>

        <button
          type="button"
          class="save-button floating-save"
          :disabled="saveDisabled"
          @click="openSaveDialog"
        >
          保存
        </button>
      </div>
    </section>

    <div v-if="errorMessage" class="page-error" role="alert">
      <span>{{ errorMessage }}</span>
      <button type="button" aria-label="关闭错误提示" @click="errorMessage = ''">关闭</button>
    </div>

    <ProfileSaveDialog
      v-if="saveDialogOpen"
      @close="closeSaveDialog"
      @saved="handleProfileSaved"
    />

    <Teleport to="body">
      <div
        v-if="pendingAction"
        class="confirm-layer"
        @mousedown.self="cancelPendingAction"
      >
        <section
          class="confirm-dialog"
          role="alertdialog"
          aria-modal="true"
          aria-labelledby="unsaved-title"
          aria-describedby="unsaved-description"
        >
          <span class="eyebrow">尚未保存</span>
          <h2 id="unsaved-title">{{ pendingCopy.title }}</h2>
          <p id="unsaved-description">{{ pendingCopy.description }}</p>
          <div class="confirm-actions">
            <button
              ref="confirmCancelButton"
              type="button"
              class="confirm-cancel"
              @click="cancelPendingAction"
            >
              继续编辑
            </button>
            <button
              type="button"
              class="confirm-discard"
              @click="confirmPendingAction"
            >
              {{ pendingCopy.confirm }}
            </button>
          </div>
        </section>
      </div>
    </Teleport>
  </div>
</template>

<script setup lang="ts">
import { computed, nextTick, onMounted, onUnmounted, ref, watch } from 'vue'
import { useRouter } from 'vue-router'
import AcousticResultChart from '../components/AcousticResultChart.vue'
import GraphicEqualizer from '../components/GraphicEqualizer.vue'
import ProfileSaveDialog from '../components/ProfileSaveDialog.vue'
import VerificationPanel from '../components/VerificationPanel.vue'
import {
  applyCorrection,
  getEqStatus,
  getOutputDevices,
  listSavedProfiles,
  loadSavedProfile,
  openApoDeviceSelector,
  previewUpmix,
  setCorrectionEnabled,
  type AudioOutputDevice,
  type EqBackendStatus,
  type SavedProfile,
  type SavedProfileSummary,
  type UpmixMode,
  type UpmixPreview,
} from '../services/backend'
import { isPro } from '../stores/account'
import { platformCapabilities } from '../stores/platform'
import {
  activeProfileId,
  activeProfileName,
  calibrationResult,
  config,
  correctionEnabled,
  currentGraphicEqBands,
  currentUpmixConfig,
  distanceCompensation,
  loadedProfileId,
  loadedProfileName,
  measurementSession,
  measurementResults,
  restoreGraphicEqBands,
  verificationResults,
} from '../stores/tuning'

type CompleteTab = 'equalizer' | 'response'
type ResponseView = 'response' | 'waterfall'
type PendingAction =
  | { kind: 'profile'; id: string }
  | { kind: 'back' }
  | { kind: 'new-measurement' }

interface EqualizerExpose {
  frequencyLabel: string
  gain: number
  canUndo: boolean
  adjust: (delta: number) => void
  undo: () => void
  reset: () => void
}

const DRAFT_PROFILE_ID = '__current__'
const router = useRouter()
const activeTab = ref<CompleteTab>('equalizer')
const responseView = ref<ResponseView>('response')
const selectedChannelId = ref('all')
const equalizer = ref<EqualizerExpose | null>(null)
const equalizerKeySeed = ref(0)
const baselineCurve = ref<number[]>([])
const baselineUpmix = ref('')
const profiles = ref<SavedProfileSummary[]>([])
const outputs = ref<AudioOutputDevice[]>([])
const profileSwitching = ref(false)
const saveDialogOpen = ref(false)
const pendingAction = ref<PendingAction | null>(null)
const confirmCancelButton = ref<HTMLButtonElement | null>(null)
const eqStatus = ref<EqBackendStatus | null>(null)
const applied = ref(false)
const busy = ref(false)
const previewingUpmix = ref(false)
const verificationBusy = ref(false)
const errorMessage = ref('')
const selectedOutputName = ref('')
const selectedOutputSampleRate = ref(48_000)
const upmixPreview = ref<UpmixPreview | null>(null)

const backLabel = computed(() => loadedProfileId.value ? '返回首页' : '返回微调')
const selectedProfileValue = computed(() => loadedProfileId.value ?? DRAFT_PROFILE_ID)
const profileOptions = computed(() => {
  const options = profiles.value.map((profile) => ({
    id: profile.id,
    name: profile.name,
  }))
  if (loadedProfileId.value) {
    if (!options.some((option) => option.id === loadedProfileId.value)) {
      options.unshift({
        id: loadedProfileId.value,
        name: loadedProfileName.value || '当前方案',
      })
    }
  } else {
    options.unshift({
      id: DRAFT_PROFILE_ID,
      name: loadedProfileName.value || '当前校正',
    })
  }
  return options
})

const channelOptions = computed(() => (
  calibrationResult.value?.channel_results.map((channel) => ({
    id: channel.id,
    label: channel.label,
  })) ?? []
))
const equalizerEditorKey = computed(() => (
  `${loadedProfileId.value ?? 'draft'}:${equalizerKeySeed.value}`
))
const currentFrequencyLabel = computed(() => (
  equalizer.value?.frequencyLabel || '20 Hz'
))
const currentGain = computed(() => {
  const value = equalizer.value?.gain
  return typeof value === 'number' && Number.isFinite(value) ? value : 0
})
const formattedGain = computed(() => formatGain(currentGain.value))
const canUndo = computed(() => Boolean(equalizer.value?.canUndo))
const isDirty = computed(() => {
  const curveChanged = baselineCurve.value.length > 0 && config.customCurve.some(
    (value, index) => Math.abs(value - (baselineCurve.value[index] ?? 0)) >= 0.05,
  )
  return curveChanged || upmixSignature() !== baselineUpmix.value
})
const saveDisabled = computed(() => (
  !calibrationResult.value
  || !isPro.value
  || profileSwitching.value
  || busy.value
))
const editingActiveProfile = computed(() => (
  !loadedProfileId.value || loadedProfileId.value === activeProfileId.value
))
const systemEqReady = computed(() => {
  if (!platformCapabilities.supports_system_eq_apply || !eqStatus.value?.installed) return false
  return eqStatus.value.backend === 'equalizer-apo'
    ? eqStatus.value.device_apo_enabled === true
    : true
})
const hasMatchingMeasurementSession = computed(() => (
  !!calibrationResult.value
  && calibrationResult.value.session_id === measurementSession.value?.id
))
const chartMeasurements = computed(() => (
  hasMatchingMeasurementSession.value ? measurementResults.value : []
))
const deviceTypeLabel = computed(() => {
  switch (config.deviceType) {
    case '5.1':
    case '4.0':
    case '2.1':
      return config.deviceType
    case 'wired':
      return '2.0'
    case 'bluetooth-pc':
    case 'bluetooth-phone':
      return '蓝牙'
    default:
      return ''
  }
})
const fullDeviceLabel = computed(() => (
  selectedOutputName.value
  || profiles.value.find((profile) => profile.id === loadedProfileId.value)?.output_device_name
  || config.outputDeviceId
  || '未选择设备'
))
const deviceLabel = computed(() => {
  const base = fullDeviceLabel.value
  const layout = deviceTypeLabel.value
  if (!layout) return base
  if (base.toLowerCase().endsWith(layout.toLowerCase())) return base
  return `${base} · ${layout}`
})
const hasMultichannelLayout = computed(
  () => config.deviceType === '4.0' || config.deviceType === '5.1',
)
const upmixModes = computed<Array<{ id: UpmixMode; name: string; description: string }>>(() => [
  { id: 'music', name: '音乐', description: '前声场稳定，环绕只承载自然环境信息' },
  {
    id: 'cinema',
    name: '电影',
    description: config.deviceType === '5.1'
      ? '更强中置锚定与对白定位'
      : '保留虚拟中心，适度增强后方包围',
  },
  { id: 'ambient', name: '氛围', description: '弱化甜点位，让房间覆盖更均匀' },
])
const pendingCopy = computed(() => {
  const action = pendingAction.value
  if (action?.kind === 'profile') {
    const target = profileOptions.value.find((option) => option.id === action.id)
    return {
      title: '切换方案？',
      description: `切换到“${target?.name || '其他方案'}”会丢弃当前尚未保存的调整。方案本身不会被修改。`,
      confirm: '放弃并切换',
    }
  }
  if (action?.kind === 'new-measurement') {
    return {
      title: '开始新建测量？',
      description: '当前均衡器或上混调整尚未保存，新建测量后这些调整将丢失。',
      confirm: '放弃并继续',
    }
  }
  return {
    title: '离开此页？',
    description: '当前均衡器或上混调整尚未保存，离开后这些调整将丢失。',
    confirm: '放弃并离开',
  }
})

function readableError(error: unknown, fallback: string): string {
  if (error instanceof Error && error.message.trim()) return error.message
  if (typeof error === 'string' && error.trim()) return error
  return fallback
}

function formatGain(value: number): string {
  const normalized = Math.abs(value) < 0.05 ? 0 : value
  return `${normalized > 0 ? '+' : ''}${normalized.toFixed(1)} dB`
}

function upmixSignature(): string {
  return JSON.stringify([
    config.upmixEnabled,
    config.upmixMode,
    config.upmixCenterGain,
    config.upmixSurroundGain,
    config.upmixAmbience,
    config.upmixLfeEnabled,
    config.upmixHfRestoreEnabled,
  ])
}

function captureSavedSnapshot() {
  baselineCurve.value = config.customCurve.slice()
  baselineUpmix.value = upmixSignature()
}

function syncActiveProfileFromList(list: SavedProfileSummary[]) {
  const active = list.find((profile) => profile.active)
  activeProfileId.value = active?.id ?? activeProfileId.value
  activeProfileName.value = active?.name ?? activeProfileName.value
}

async function refreshProfiles(): Promise<SavedProfileSummary[]> {
  try {
    const next = await listSavedProfiles()
    profiles.value = next
    syncActiveProfileFromList(next)
    const current = next.find((profile) => profile.id === loadedProfileId.value)
    if (current && !selectedOutputName.value) {
      selectedOutputName.value = current.output_device_name
    }
    return next
  } catch {
    return profiles.value
  }
}

async function loadOutputDeviceInfo() {
  try {
    const devices = await getOutputDevices()
    outputs.value = devices
    const selected = devices.find((device) => device.id === config.outputDeviceId)
    if (selected) {
      selectedOutputName.value = selected.name
      selectedOutputSampleRate.value = selected.sample_rate || 48_000
    }
  } catch {
    outputs.value = []
    selectedOutputSampleRate.value = 48_000
  }
}

async function initializeEqStatus() {
  if (!isPro.value || !config.outputDeviceId) return
  try {
    eqStatus.value = await getEqStatus(config.outputDeviceId)
    correctionEnabled.value = eqStatus.value.enabled && systemEqReady.value
    applied.value = eqStatus.value.configured
      && systemEqReady.value
      && editingActiveProfile.value
  } catch {
    eqStatus.value = null
    applied.value = false
  }
}

function restoreProfileState(profile: SavedProfile) {
  calibrationResult.value = profile.correction
  distanceCompensation.value = profile.correction.distance_compensation ?? null
  verificationResults.value = []
  upmixPreview.value = null
  config.outputDeviceId = profile.output_device_id
  config.listeningMode = profile.listening_mode
  config.useMixedPhase = profile.correction.fir_channels.length > 0
  restoreGraphicEqBands(profile.user_eq)
  if (
    ['wired', 'bluetooth-pc', 'bluetooth-phone', '2.1', '4.0', '5.1']
      .includes(profile.device_type)
  ) {
    config.deviceType = profile.device_type as typeof config.deviceType
  }
  if (profile.upmix_config) {
    config.upmixEnabled = true
    config.upmixMode = profile.upmix_config.mode
    config.upmixCenterGain = profile.upmix_config.center_gain_db
    config.upmixSurroundGain = profile.upmix_config.surround_gain_db
    config.upmixAmbience = profile.upmix_config.ambience
    config.upmixLfeEnabled = profile.upmix_config.lfe_enabled
    config.upmixHfRestoreEnabled = profile.upmix_config.hf_restore_enabled ?? false
  } else {
    config.upmixEnabled = false
  }
  loadedProfileId.value = profile.id
  loadedProfileName.value = profile.name
  selectedOutputName.value = profile.output_device_name || selectedOutputName.value
  const output = outputs.value.find((device) => device.id === profile.output_device_id)
  selectedOutputSampleRate.value = output?.sample_rate || 48_000
  selectedChannelId.value = 'all'
  eqStatus.value = null
  applied.value = false
  captureSavedSnapshot()
  equalizerKeySeed.value += 1
}

async function switchProfile(profileId: string) {
  if (profileSwitching.value) return
  profileSwitching.value = true
  errorMessage.value = ''
  try {
    const profile = await loadSavedProfile(profileId)
    restoreProfileState(profile)
    await initializeEqStatus()
  } catch (error) {
    errorMessage.value = readableError(error, '无法读取该方案')
  } finally {
    profileSwitching.value = false
  }
}

function requestProfileChange(event: Event) {
  const select = event.target as HTMLSelectElement
  const nextId = select.value
  select.value = selectedProfileValue.value
  if (!nextId || nextId === selectedProfileValue.value || nextId === DRAFT_PROFILE_ID) return
  if (isDirty.value) {
    pendingAction.value = { kind: 'profile', id: nextId }
    return
  }
  void switchProfile(nextId)
}

function performBack() {
  void router.push(loadedProfileId.value ? '/' : '/curve')
}

function requestBack() {
  if (isDirty.value) {
    pendingAction.value = { kind: 'back' }
    return
  }
  performBack()
}

function performNewMeasurement() {
  const query: Record<string, string> = {}
  if (config.outputDeviceId) query.output = config.outputDeviceId
  if (config.deviceType) query.type = config.deviceType
  void router.push({ path: '/device', query })
}

function requestNewMeasurement() {
  if (isDirty.value) {
    pendingAction.value = { kind: 'new-measurement' }
    return
  }
  performNewMeasurement()
}

function cancelPendingAction() {
  pendingAction.value = null
}

async function confirmPendingAction() {
  const action = pendingAction.value
  pendingAction.value = null
  if (!action) return
  if (action.kind === 'profile') {
    await switchProfile(action.id)
  } else if (action.kind === 'new-measurement') {
    performNewMeasurement()
  } else {
    performBack()
  }
}

async function activateTab(tab: CompleteTab) {
  if (activeTab.value === tab) return
  activeTab.value = tab
  await nextTick()
  // Both panels stay mounted so the equalizer keeps its band and history.
  // Re-showing a panel gives canvas-based children a chance to remeasure.
  requestAnimationFrame(() => window.dispatchEvent(new Event('resize')))
}

function adjustCurrentGain(delta: number) {
  equalizer.value?.adjust(delta)
}

function undoEqualizer() {
  equalizer.value?.undo()
}

function resetEqualizer() {
  equalizer.value?.reset()
}

function openSaveDialog() {
  if (saveDisabled.value) return
  errorMessage.value = ''
  saveDialogOpen.value = true
}

function closeSaveDialog() {
  saveDialogOpen.value = false
}

async function handleProfileSaved(activate: boolean) {
  saveDialogOpen.value = false
  errorMessage.value = ''
  captureSavedSnapshot()
  if (activate) {
    correctionEnabled.value = true
    applied.value = true
    activeProfileId.value = loadedProfileId.value
    activeProfileName.value = loadedProfileName.value
  } else {
    applied.value = false
  }
  await refreshProfiles()
  if (activate) {
    activeProfileId.value = loadedProfileId.value
    activeProfileName.value = loadedProfileName.value
    const active = profiles.value.find((profile) => profile.id === loadedProfileId.value)
    if (active) {
      activeProfileName.value = active.name
    }
    try {
      eqStatus.value = await getEqStatus(config.outputDeviceId)
    } catch {
      // Activation already succeeded; a transient status refresh must not close the saved state.
    }
  }
}

function effectiveUpmixConfig() {
  return platformCapabilities.supports_system_upmix
    ? currentUpmixConfig(selectedOutputSampleRate.value)
    : null
}

async function apply() {
  busy.value = true
  errorMessage.value = ''
  try {
    await applyCorrection(
      loadedProfileName.value || '当前音响',
      config.outputDeviceId,
      effectiveUpmixConfig(),
      currentGraphicEqBands(),
    )
    correctionEnabled.value = true
    applied.value = true
    eqStatus.value = await getEqStatus(config.outputDeviceId)
  } catch (error) {
    errorMessage.value = readableError(error, '无法应用当前校正')
  } finally {
    busy.value = false
  }
}

function setUpmixHfRestorePreference(event: Event) {
  if (config.upmixMode === 'cinema') return
  config.upmixHfRestoreEnabled = (event.target as HTMLInputElement).checked
}

function selectUpmixMode(mode: UpmixMode) {
  config.upmixMode = mode
  const defaults = {
    music: { center: -3, surround: -6, ambience: 0.62 },
    cinema: { center: 0, surround: -5, ambience: 0.55 },
    ambient: { center: -6, surround: -3, ambience: 0.82 },
  }[mode]
  config.upmixCenterGain = defaults.center
  config.upmixSurroundGain = defaults.surround
  config.upmixAmbience = defaults.ambience
  upmixPreview.value = null
}

async function validateUpmix() {
  const upmixConfig = effectiveUpmixConfig()
  if (!upmixConfig) return
  previewingUpmix.value = true
  errorMessage.value = ''
  try {
    const frames = upmixConfig.sample_rate * 2
    const stereo: number[] = []
    for (let index = 0; index < frames; index++) {
      const time = index / upmixConfig.sample_rate
      const center = Math.sin(Math.PI * 2 * 440 * time) * 0.12
      const left = Math.sin(Math.PI * 2 * 659.25 * time) * 0.06
      const right = Math.sin(Math.PI * 2 * 783.99 * time) * 0.05
      stereo.push(center + left, center + right)
    }
    upmixPreview.value = await previewUpmix(upmixConfig, stereo)
  } catch (error) {
    errorMessage.value = readableError(error, '上混算法自检失败')
  } finally {
    previewingUpmix.value = false
  }
}

async function refreshEqStatus() {
  busy.value = true
  errorMessage.value = ''
  try {
    eqStatus.value = await getEqStatus(config.outputDeviceId)
    correctionEnabled.value = eqStatus.value.enabled && systemEqReady.value
    applied.value = eqStatus.value.configured
      && systemEqReady.value
      && editingActiveProfile.value
  } catch (error) {
    errorMessage.value = readableError(error, '无法读取系统 EQ 状态')
  } finally {
    busy.value = false
  }
}

async function openSelector() {
  busy.value = true
  errorMessage.value = ''
  try {
    await openApoDeviceSelector()
  } catch (error) {
    errorMessage.value = readableError(error, '无法打开 Device Selector')
  } finally {
    busy.value = false
  }
}

async function toggleAB() {
  busy.value = true
  errorMessage.value = ''
  try {
    const next = !correctionEnabled.value
    await setCorrectionEnabled(next)
    correctionEnabled.value = next
  } catch (error) {
    errorMessage.value = readableError(error, '无法切换试听状态')
  } finally {
    busy.value = false
  }
}

function handleGlobalKeydown(event: KeyboardEvent) {
  if (event.key === 'Escape' && pendingAction.value) {
    event.preventDefault()
    pendingAction.value = null
  }
}

watch(pendingAction, async (action) => {
  if (!action) return
  await nextTick()
  confirmCancelButton.value?.focus()
})

watch(channelOptions, (options) => {
  if (
    selectedChannelId.value !== 'all'
    && !options.some((option) => option.id === selectedChannelId.value)
  ) {
    selectedChannelId.value = 'all'
  }
})

onMounted(async () => {
  captureSavedSnapshot()
  window.addEventListener('keydown', handleGlobalKeydown)
  await Promise.allSettled([
    refreshProfiles(),
    loadOutputDeviceInfo(),
    initializeEqStatus(),
  ])
})

onUnmounted(() => {
  window.removeEventListener('keydown', handleGlobalKeydown)
})
</script>

<style scoped>
.complete-page {
  --ink: #050d17;
  --ink-soft: #30364a;
  --muted: #5f6b7f;
  --line: #d2ddeb;
  --line-strong: #b9c8da;
  --accent: #0057fb;
  position: relative;
  display: flex;
  flex-direction: column;
  width: 100%;
  height: 100%;
  min-width: 0;
  min-height: 0;
  overflow: hidden;
  background:
    radial-gradient(ellipse 58% 58% at 53% 61%, rgba(220, 234, 253, .74), transparent 72%),
    linear-gradient(103deg, #fcfdfe 0%, #f8fafe 30%, #f0f5fd 66%, #f4f8fe 100%);
  color: var(--ink);
  font-family: -apple-system, BlinkMacSystemFont, "SF Pro Text", "PingFang SC",
    "Hiragino Sans GB", "Microsoft YaHei UI", sans-serif;
  font-variant-numeric: tabular-nums;
  -webkit-font-smoothing: antialiased;
}

.sr-only {
  position: absolute;
  width: 1px;
  height: 1px;
  overflow: hidden;
  clip-path: inset(50%);
  white-space: nowrap;
}

.app-header {
  position: relative;
  z-index: 4;
  display: flex;
  flex: none;
  align-items: center;
  height: 72px;
  padding: 0 31px 0 27px;
  border-bottom: 1px solid var(--line);
  background: linear-gradient(
    96deg,
    rgba(252, 253, 255, .95) 0%,
    rgba(247, 249, 254, .9) 32%,
    rgba(244, 248, 254, .92) 100%
  );
  box-shadow: 0 1px 0 rgba(255, 255, 255, .72);
}

.back-button {
  display: inline-flex;
  flex: none;
  align-items: center;
  justify-content: center;
  width: 177px;
  height: 45px;
  gap: 12px;
  padding: 0 2px 2px 0;
  border: 1px solid #d1d9e5;
  border-radius: 14px;
  background: linear-gradient(180deg, #fbfcfe 0%, #f6f8fd 100%);
  box-shadow: 0 1px 2px rgba(25, 55, 90, .03);
  color: #050a12;
  font-size: 22px;
  font-weight: 600;
  letter-spacing: 0;
  transition: border-color .15s ease, background-color .15s ease, color .15s ease;
}

.back-button svg {
  width: 30px;
  height: 30px;
  fill: none;
  stroke: currentColor;
  stroke-width: 2;
  stroke-linecap: round;
  stroke-linejoin: round;
}

.back-button:hover:not(:disabled) {
  border-color: #9db4cf;
  background: #f7faff;
  color: #004bd6;
}

.back-button:disabled {
  cursor: wait;
  opacity: .55;
}

.profile-field {
  display: flex;
  align-items: center;
  min-width: 0;
  gap: 25px;
  margin-left: 65px;
}

.profile-label {
  flex: none;
  color: #30364a;
  font-size: 20px;
  font-weight: 500;
  line-height: 1.2;
}

.profile-select {
  position: relative;
  display: flex;
  align-items: center;
  width: 146px;
  min-width: 0;
}

.profile-select select {
  appearance: none;
  -webkit-appearance: none;
  width: 100%;
  height: 48px;
  min-height: 48px;
  padding: 0 30px 4px 0;
  overflow: hidden;
  border: 0;
  border-radius: 0;
  background: transparent;
  box-shadow: none;
  color: #050a12;
  cursor: pointer;
  font: inherit;
  font-size: 24px;
  font-weight: 700;
  letter-spacing: 0;
  text-overflow: ellipsis;
  white-space: nowrap;
}

html[data-platform] .complete-page .profile-select select {
  border: 0;
  border-radius: 0;
  background: transparent;
  box-shadow: none;
  color: #050a12;
}

.profile-select select:disabled {
  cursor: wait;
  opacity: .62;
}

.select-chevron {
  position: absolute;
  top: 50%;
  right: 8px;
  width: 24px;
  height: 24px;
  fill: none;
  stroke: #050a12;
  stroke-width: 2.2;
  stroke-linecap: round;
  stroke-linejoin: round;
  pointer-events: none;
  transform: translateY(-50%);
}

.device-display {
  min-width: 0;
  max-width: 270px;
  margin-left: auto;
  overflow: hidden;
  color: #3a4055;
  font-size: 23px;
  font-weight: 500;
  line-height: 1.3;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.view-tabs {
  position: relative;
  z-index: 3;
  display: flex;
  flex: none;
  align-items: center;
  height: 79px;
  padding: 0 24px 0 25px;
  border-bottom: 1px solid #d0dcea;
  background: linear-gradient(
    97deg,
    rgba(253, 254, 255, .95) 0%,
    rgba(247, 250, 254, .86) 34%,
    rgba(239, 245, 253, .92) 72%,
    rgba(243, 247, 253, .94) 100%
  );
  box-shadow: 0 1px 0 rgba(255, 255, 255, .68);
}

.tab-list {
  display: flex;
  align-self: stretch;
  align-items: stretch;
  gap: 34px;
}

.tab-button {
  position: relative;
  display: flex;
  align-self: stretch;
  align-items: center;
  justify-content: center;
  width: 109px;
  padding: 5px 2px 0 0;
  border: 0;
  background: transparent;
  color: #30364a;
  font-size: 26px;
  font-weight: 500;
  letter-spacing: 0;
  line-height: 1.2;
  white-space: nowrap;
  transition: color .15s ease;
}

.tab-button:nth-child(2) {
  width: 128px;
}

.tab-button:hover {
  color: #004bd6;
}

.tab-button.active {
  color: #0055fb;
  font-weight: 600;
}

.tab-button.active::after {
  position: absolute;
  right: 0;
  bottom: 1px;
  left: 0;
  height: 6px;
  border-radius: 3px;
  background: linear-gradient(90deg, #004ffa 0%, #0058fd 55%, #0053fc 100%);
  content: "";
}

.tab-actions {
  display: flex;
  align-self: stretch;
  align-items: center;
  gap: 20px;
  margin-left: auto;
  padding-top: 10px;
}

.tab-select {
  position: relative;
  display: block;
  flex: none;
}

.tab-select select {
  appearance: none;
  -webkit-appearance: none;
  width: 205px;
  height: 48px;
  padding: 0 44px 4px 27px;
  overflow: hidden;
  border: 1px solid #c9d2e2;
  border-radius: 14px;
  background: linear-gradient(180deg, #f4f7fc 0%, #edf2fa 100%);
  box-shadow:
    0 1px 2px rgba(29, 61, 101, .04),
    inset 0 1px 0 rgba(255, 255, 255, .72);
  color: #050a12;
  cursor: pointer;
  font: inherit;
  font-size: 22px;
  font-weight: 600;
  letter-spacing: 0;
  text-overflow: ellipsis;
  white-space: nowrap;
  transition: border-color .15s ease, background-color .15s ease;
}

html[data-platform] .complete-page .tab-select select {
  border: 1px solid #c9d2e2;
  border-radius: 14px;
  background: linear-gradient(180deg, #f4f7fc 0%, #edf2fa 100%);
  box-shadow:
    0 1px 2px rgba(29, 61, 101, .04),
    inset 0 1px 0 rgba(255, 255, 255, .72);
  color: #050a12;
}

.tab-select:hover select {
  border-color: #9eb2ca;
  background: linear-gradient(180deg, #fbfcff 0%, #f1f6fd 100%);
}

.tab-select .select-chevron {
  right: 13px;
  width: 24px;
  height: 24px;
}

.tab-actions.show-view-selector .channel-select select {
  width: 192px;
  padding-left: 28px;
}

.response-view-select select {
  width: 181px;
  padding-left: 29px;
}

.equalizer-workspace {
  display: flex;
  flex: 1;
  flex-direction: column;
  min-width: 0;
  min-height: 0;
}

.equalizer-stage {
  display: flex;
  flex: 1 1 auto;
  min-width: 0;
  min-height: 0;
  overflow: hidden;
  background:
    radial-gradient(ellipse 52% 60% at 55% 62%, rgba(218, 233, 253, .8), transparent 72%),
    linear-gradient(105deg, #fcfdff 0%, #f6f9fe 31%, #eff5fd 69%, #f3f8fe 100%);
}

.equalizer-component {
  flex: 1 1 auto;
  width: 100%;
  min-width: 0;
  min-height: 0;
  height: 100%;
}

.stage-empty {
  display: grid;
  flex: 1;
  min-width: 0;
  min-height: 0;
  place-content: center;
  justify-items: center;
  gap: 8px;
  padding: 28px;
  color: var(--muted);
  text-align: center;
}

.stage-empty strong {
  color: var(--ink);
  font-size: 18px;
}

.stage-empty span {
  max-width: 380px;
  font-size: 13px;
  line-height: 1.55;
}

.text-action {
  margin-top: 4px;
  padding: 7px 12px;
  border: 1px solid #bfd0e3;
  border-radius: 10px;
  background: #fff;
  color: #075cff;
  font-size: 13px;
  font-weight: 600;
}

.equalizer-dock {
  position: relative;
  z-index: 3;
  display: flex;
  flex: none;
  align-items: center;
  height: 110px;
  padding: 0 23px 12px 36px;
  border-top: 1px solid #d1dcea;
  background: linear-gradient(100deg, #fcfdff 0%, #f8fafd 56%, #f5f8fd 100%);
  box-shadow: 0 -1px 0 rgba(255, 255, 255, .76);
}

.band-readout {
  display: flex;
  flex: none;
  align-items: center;
  width: 90px;
  margin-right: 13px;
  color: #050a12;
  font-size: 22px;
  font-weight: 600;
  letter-spacing: 0;
  white-space: nowrap;
}

.gain-stepper {
  display: grid;
  flex: none;
  grid-template-columns: 55px minmax(0, 1fr) 55px;
  align-items: center;
  width: 246px;
  height: 50px;
  margin-top: 2px;
  overflow: hidden;
  border: 1px solid #c2cbda;
  border-radius: 14px;
  background: linear-gradient(180deg, #fcfcfe 0%, #f3f6fb 100%);
  box-shadow: 0 1px 2px rgba(29, 61, 101, .04);
}

.stepper-button {
  display: grid;
  align-self: stretch;
  padding: 0;
  border: 0;
  background: transparent;
  color: #060c15;
  place-items: center;
  transition: background-color .15s ease, color .15s ease;
}

.stepper-button:first-child {
  border-right: 1px solid #c6cedc;
}

.stepper-button:last-child {
  border-left: 1px solid #c6cedc;
}

.stepper-button:hover:not(:disabled) {
  background: rgba(0, 87, 251, .065);
  color: #0055fb;
}

.stepper-button:disabled {
  cursor: not-allowed;
  opacity: .35;
}

.stepper-button svg,
.dock-button svg {
  fill: none;
  stroke: currentColor;
  stroke-linecap: round;
  stroke-linejoin: round;
}

.stepper-button svg {
  width: 20px;
  height: 20px;
  stroke-width: 2.4;
}

.gain-value {
  display: grid;
  height: 100%;
  padding: 0 0 2px 6px;
  color: #050a12;
  font-size: 22px;
  font-weight: 600;
  letter-spacing: 0;
  place-items: center;
  white-space: nowrap;
}

.dock-button {
  display: inline-flex;
  flex: none;
  align-items: center;
  justify-content: center;
  height: 46px;
  gap: 8px;
  padding: 0 0 2px;
  border: 1px solid #c2cbda;
  border-radius: 14px;
  background: linear-gradient(180deg, #fbfcff 0%, #f1f5fb 100%);
  box-shadow: 0 1px 2px rgba(29, 61, 101, .04);
  margin-bottom: 2px;
  color: #050a12;
  font-size: 20px;
  font-weight: 500;
  letter-spacing: 0;
  white-space: nowrap;
  transition: border-color .15s ease, background-color .15s ease, color .15s ease;
}

.dock-button svg {
  width: 28px;
  height: 28px;
  stroke-width: 2;
}

.dock-button:hover:not(:disabled) {
  border-color: #9fb4cc;
  background: linear-gradient(180deg, #ffffff 0%, #f4f8fd 100%);
  color: #0055fb;
}

.dock-button:disabled {
  cursor: not-allowed;
  opacity: .38;
}

.undo-button {
  width: 117px;
  margin-left: auto;
}

.reset-button {
  width: 116px;
  margin-left: 28px;
}

.save-button {
  display: inline-grid;
  flex: none;
  width: 158px;
  height: 60px;
  margin-left: 30px;
  padding: 0 0 2px 3px;
  border: 1px solid rgba(0, 62, 218, .2);
  border-radius: 16px;
  background: linear-gradient(180deg, #055cfe 0%, #0355fc 56%, #004cfa 100%);
  box-shadow:
    0 2px 4px rgba(0, 74, 224, .15),
    inset 0 1px 0 rgba(255, 255, 255, .18);
  color: #fff;
  font-size: 27px;
  font-weight: 600;
  letter-spacing: 0;
  line-height: 1;
  place-items: center;
  transition: filter .15s ease, box-shadow .15s ease;
}

.save-button:hover:not(:disabled) {
  filter: brightness(1.035);
  box-shadow:
    0 3px 7px rgba(0, 74, 224, .2),
    inset 0 1px 0 rgba(255, 255, 255, .2);
}

.save-button:disabled {
  cursor: not-allowed;
  filter: saturate(.55);
  opacity: .45;
  box-shadow: none;
}

.response-workspace {
  display: flex;
  flex: 1;
  min-width: 0;
  min-height: 0;
}

.response-stage {
  position: relative;
  display: flex;
  flex: 1;
  min-width: 0;
  min-height: 0;
}

.response-scroll {
  width: 100%;
  height: 100%;
  min-width: 0;
  min-height: 0;
  overflow-x: hidden;
  overflow-y: auto;
  scrollbar-color: #b9c9da transparent;
  scrollbar-width: thin;
  background:
    radial-gradient(ellipse 48% 52% at 52% 55%, rgba(224, 235, 252, .72), transparent 73%),
    linear-gradient(102deg, #fbfcfe 0%, #f5f8fe 32%, #eff5fd 70%, #f4f8fe 100%);
}

.response-viewport {
  display: flex;
  width: 100%;
  height: 100%;
  min-width: 0;
  min-height: 0;
}

.response-chart {
  flex: 1 1 auto;
  width: 100%;
  height: 100%;
  min-width: 0;
  min-height: 0;
}

.floating-save {
  position: absolute;
  z-index: 6;
  right: 23px;
  bottom: 31px;
  margin-left: 0;
}

.response-more {
  padding: 24px 34px 86px;
  border-top: 1px solid #d4dfed;
  background:
    radial-gradient(ellipse 54% 50% at 57% 36%, rgba(219, 234, 253, .52), transparent 76%),
    linear-gradient(105deg, #fbfcfe 0%, #f5f9fe 48%, #f3f7fd 100%);
}

.tools-surface {
  display: grid;
  width: min(1040px, 100%);
  margin: 0 auto;
  gap: 14px;
}

.tools-head {
  display: flex;
  align-items: flex-start;
  justify-content: space-between;
  gap: 20px;
  padding: 4px 0 10px;
  border-bottom: 1px solid #cfdbeb;
}

.tools-head .eyebrow,
.confirm-dialog .eyebrow {
  color: #075cff;
  font-size: 11px;
  font-weight: 700;
  letter-spacing: .06em;
}

.tools-head h2 {
  margin: 5px 0 4px;
  color: var(--ink);
  font-size: 20px;
  font-weight: 650;
  letter-spacing: 0;
}

.tools-head p {
  margin: 0;
  color: var(--muted);
  font-size: 12px;
  line-height: 1.5;
}

.tools-actions {
  display: flex;
  flex: none;
  flex-wrap: wrap;
  justify-content: flex-end;
  gap: 8px;
}

.tools-section,
.apo-warning {
  padding: 18px;
  border: 1px solid #cbd7e6;
  border-radius: 12px;
  background: rgba(252, 253, 255, .84);
  box-shadow: 0 1px 2px rgba(29, 61, 101, .035);
}

.apo-warning {
  display: flex;
  align-items: center;
  gap: 10px;
  border-color: #e3c993;
  background: #fff8ea;
  color: #724c09;
}

.apo-warning > div {
  flex: 1;
  min-width: 0;
}

.apo-warning strong,
.apo-warning span {
  display: block;
}

.apo-warning span {
  margin-top: 3px;
  font-size: 12px;
  line-height: 1.45;
}

.section-header {
  display: flex;
  align-items: flex-start;
  justify-content: space-between;
  gap: 18px;
}

.section-header h2 {
  margin: 5px 0 3px;
  font-size: 18px;
  font-weight: 650;
  letter-spacing: 0;
}

.section-header p {
  margin: 0;
  color: var(--muted);
  font-size: 12px;
  line-height: 1.45;
}

.switch-row {
  display: flex;
  align-items: center;
  gap: 7px;
  color: #425b74;
  font-size: 12px;
  white-space: nowrap;
}

.upmix-unavailable {
  display: grid;
  gap: 4px;
  margin-top: 14px;
  padding: 12px;
  border: 1px solid #cbd9e8;
  border-radius: 10px;
  background: #edf5fb;
  color: #31546e;
}

.upmix-unavailable strong {
  font-size: 13px;
}

.upmix-unavailable span {
  font-size: 11px;
  line-height: 1.5;
}

.upmix-modes {
  display: grid;
  grid-template-columns: repeat(3, minmax(0, 1fr));
  gap: 8px;
  margin-top: 14px;
}

.upmix-modes button {
  padding: 11px 12px;
  border: 1px solid #cbd7e5;
  border-radius: 10px;
  background: #fff;
  color: #243c55;
  text-align: left;
}

.upmix-modes button:hover {
  border-color: #88a9ce;
}

.upmix-modes button.active {
  border-color: #0a64c8;
  background: #e9f3ff;
  box-shadow: inset 3px 0 0 #0a64c8;
}

.upmix-modes strong,
.upmix-modes span {
  display: block;
}

.upmix-modes strong {
  font-size: 12px;
}

.upmix-modes span {
  margin-top: 3px;
  color: #64788d;
  font-size: 10px;
  line-height: 1.4;
}

.upmix-controls {
  display: grid;
  grid-template-columns: repeat(3, minmax(0, 1fr));
  gap: 14px;
  margin-top: 15px;
}

.upmix-controls label > span {
  display: flex;
  justify-content: space-between;
  gap: 8px;
  color: #576d83;
  font-size: 11px;
}

.upmix-controls label > span strong {
  color: #203a55;
}

.upmix-controls input[type="range"] {
  width: 100%;
  margin-top: 8px;
}

.upmix-controls .lfe-option {
  display: flex;
  grid-column: 1 / -1;
  align-items: center;
  gap: 8px;
}

.upmix-validation {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 10px;
  margin-top: 14px;
  color: #136b47;
  font-size: 11px;
}

.verification-section :deep(.verification-panel) {
  margin: 0;
  border: 0;
  background: transparent;
  box-shadow: none;
}

.page-error {
  position: absolute;
  z-index: 30;
  top: 80px;
  left: 50%;
  display: flex;
  align-items: center;
  gap: 12px;
  max-width: min(620px, calc(100% - 32px));
  padding: 9px 12px 9px 14px;
  border: 1px solid #e2b8b4;
  border-radius: 10px;
  background: #fff4f2;
  box-shadow: 0 6px 18px rgba(120, 35, 25, .12);
  color: #9e2b22;
  font-size: 12px;
  transform: translateX(-50%);
}

.page-error span {
  min-width: 0;
  overflow-wrap: anywhere;
}

.page-error button {
  flex: none;
  padding: 3px 7px;
  border: 1px solid #dcb1ad;
  border-radius: 6px;
  background: #fff;
  color: #8b241d;
  font-size: 11px;
}

.confirm-layer {
  position: fixed;
  z-index: 120;
  inset: 0;
  display: grid;
  padding: 20px;
  background: rgba(18, 37, 58, .28);
  backdrop-filter: blur(2px);
  place-items: center;
}

.confirm-dialog {
  width: min(420px, 100%);
  padding: 22px;
  border: 1px solid #aebfd3;
  border-top: 3px solid #0a64c8;
  border-radius: 8px;
  background: #fff;
  box-shadow: 0 18px 46px rgba(16, 42, 67, .22);
  color: var(--ink);
}

.confirm-dialog h2 {
  margin: 6px 0 8px;
  color: #142d47;
  font-size: 19px;
  font-weight: 650;
  letter-spacing: 0;
}

.confirm-dialog p {
  margin: 0;
  color: #526a82;
  font-size: 13px;
  line-height: 1.6;
}

.confirm-actions {
  display: flex;
  justify-content: flex-end;
  gap: 8px;
  margin-top: 20px;
}

.confirm-cancel,
.confirm-discard {
  min-height: 36px;
  padding: 7px 14px;
  border: 1px solid #b8c8da;
  border-radius: 7px;
  font-size: 13px;
  font-weight: 600;
}

.confirm-cancel {
  background: #fff;
  color: #243c55;
}

.confirm-discard {
  border-color: #a93d34;
  background: #b44238;
  color: #fff;
}

.confirm-cancel:hover {
  border-color: #819bb7;
  background: #f3f7fc;
}

.confirm-discard:hover {
  background: #9d352d;
}

@media (max-width: 900px) {
  .app-header {
    padding-right: 22px;
    padding-left: 20px;
  }

  .back-button {
    width: 160px;
    gap: 9px;
    font-size: 20px;
  }

  .back-button svg {
    width: 26px;
    height: 26px;
  }

  .profile-field {
    gap: 16px;
    margin-left: 32px;
  }

  .profile-label {
    font-size: 18px;
  }

  .profile-select {
    width: 136px;
  }

  .profile-select select {
    font-size: 21px;
  }

  .device-display {
    max-width: 200px;
    font-size: 18px;
  }

  .view-tabs {
    padding-right: 18px;
    padding-left: 18px;
  }

  .tab-list {
    gap: 24px;
  }

  .tab-actions {
    gap: 14px;
  }

  .tab-actions.show-view-selector .channel-select select {
    width: 176px;
  }

  .response-view-select select {
    width: 164px;
  }

  .equalizer-dock {
    height: 92px;
    padding: 0 16px 8px 20px;
  }

  .band-readout {
    width: 80px;
    margin-right: 8px;
    font-size: 18px;
  }

  .gain-stepper {
    grid-template-columns: 46px minmax(0, 1fr) 46px;
    width: 210px;
    height: 46px;
  }

  .gain-value {
    font-size: 18px;
  }

  .dock-button {
    gap: 8px;
    height: 42px;
    font-size: 17px;
  }

  .dock-button svg {
    width: 19px;
    height: 19px;
  }

  .undo-button {
    width: 96px;
  }

  .reset-button {
    width: 96px;
    margin-left: 12px;
  }

  .save-button {
    width: 118px;
    height: 48px;
    margin-left: 12px;
    font-size: 21px;
  }

  .floating-save {
    right: 16px;
    bottom: 20px;
    margin-left: 0;
  }

  .response-more {
    padding: 20px 20px 76px;
  }

  .tools-head {
    align-items: stretch;
    flex-direction: column;
  }

  .tools-actions {
    justify-content: flex-start;
  }

  .upmix-modes,
  .upmix-controls {
    grid-template-columns: 1fr;
  }
}

@media (max-height: 760px) {
  .app-header {
    height: 62px;
  }

  .back-button {
    width: 160px;
    height: 40px;
    gap: 9px;
    font-size: 19px;
  }

  .back-button svg {
    width: 26px;
    height: 26px;
  }

  .profile-field {
    gap: 16px;
  }

  .profile-label {
    font-size: 18px;
  }

  .profile-select {
    width: 136px;
  }

  .profile-select select {
    height: 40px;
    min-height: 40px;
    font-size: 21px;
  }

  .device-display {
    font-size: 18px;
  }

  .view-tabs {
    height: 66px;
  }

  .tab-button {
    font-size: 22px;
    padding-top: 3px;
  }

  .tab-button.active::after {
    height: 5px;
  }

  .tab-actions {
    padding-top: 5px;
  }

  .tab-select select {
    height: 42px;
    padding-left: 24px;
    font-size: 19px;
  }

  .tab-select .select-chevron {
    right: 12px;
    width: 20px;
    height: 20px;
  }

  .tab-actions.show-view-selector .channel-select select {
    width: 180px;
  }

  .response-view-select select {
    width: 170px;
  }

  .equalizer-dock {
    height: 86px;
    padding-bottom: 8px;
  }

  .band-readout {
    width: 82px;
    margin-right: 12px;
    font-size: 18px;
  }

  .gain-stepper {
    grid-template-columns: 48px minmax(0, 1fr) 48px;
    width: 220px;
    height: 44px;
  }

  .gain-value {
    font-size: 18px;
  }

  .dock-button {
    gap: 9px;
    height: 42px;
    font-size: 17px;
  }

  .dock-button svg {
    width: 19px;
    height: 19px;
  }

  .undo-button {
    width: 104px;
  }

  .reset-button {
    width: 104px;
    margin-left: 16px;
  }

  .save-button {
    width: 128px;
    height: 46px;
    margin-left: 16px;
    font-size: 21px;
  }

  .floating-save {
    bottom: 18px;
  }
}

@media (prefers-reduced-motion: reduce) {
  .back-button,
  .tab-button,
  .tab-select select,
  .stepper-button,
  .dock-button,
  .save-button {
    transition: none;
  }
}
</style>
