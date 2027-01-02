<template>
  <div class="dashboard" :class="{ 'upmix-open': upmixExpanded }">
    <header class="top-layer">
      <section class="panel-surface output-panel top-field" aria-label="输出设备" :title="outputDetailTitle">
        <svg class="field-icon" viewBox="0 0 24 24" aria-hidden="true" focusable="false">
          <path d="M3 7.5h5L17 2a1.5 1.5 0 0 1 2.3 1.3v17.4A1.5 1.5 0 0 1 17 22l-9-5.5H3Z" />
        </svg>
        <label class="sr-only" for="welcome-output">输出设备</label>
        <div class="inline-select">
          <select
            id="welcome-output"
            v-model="selectedOutputId"
            :disabled="dashboardBusy || upmixSessionActive || !outputs.length"
            :title="outputDetailTitle"
          >
            <option v-if="!outputs.length" value="">
              {{ dashboardBusy ? '正在读取输出设备…' : '没有检测到输出设备' }}
            </option>
            <option v-for="output in outputs" :key="output.id" :value="output.id">
              {{ output.name }}
            </option>
          </select>
          <svg class="select-arrow" viewBox="0 0 16 16" aria-hidden="true" focusable="false">
            <path d="M2.2 4.9 8 11.8l5.8-6.9" />
          </svg>
        </div>
        <button
          v-if="!selectedOutput && !dashboardBusy"
          type="button"
          class="text-button"
          @click="refreshDashboard"
        >
          重新选择
        </button>
      </section>

      <div class="decoder-field top-field" :title="layoutTitle">
        <label class="sr-only" for="speaker-layout">音响布局</label>
        <div class="inline-select">
          <select
            id="speaker-layout"
            v-model="layoutChoice"
            :disabled="!selectedOutput || upmixSessionActive"
            :title="layoutTitle"
            @change="saveLayout"
          >
            <option value="auto">自动 · {{ automaticLayout }}</option>
            <option v-for="layout in availableLayouts" :key="layout.id" :value="layout.id">{{ layout.label }}</option>
          </select>
          <svg class="select-arrow" viewBox="0 0 16 16" aria-hidden="true" focusable="false">
            <path d="M2.2 4.9 8 11.8l5.8-6.9" />
          </svg>
        </div>
      </div>

      <section class="panel-surface status-panel top-field" aria-label="当前状态" :title="correctionDetailTitle">
        <span class="state-pill" :class="correctionStateTone">
          <svg class="state-dot" viewBox="0 0 12 12" aria-hidden="true" focusable="false">
            <circle cx="6" cy="6" r="5.5" />
          </svg>
          <span>{{ correctionStateLabel }}</span>
        </span>
        <button
          type="button"
          v-if="eqStatus?.configured && !upmixSessionActive && !encodedSurround"
          class="mini-btn"
          :disabled="correctionToggleDisabled"
          :title="toggleCorrectionTitle"
          :aria-label="correctionEnabled ? '暂时旁路系统校正' : '恢复系统校正'"
          @click="toggleCorrection"
        >
          {{ correctionEnabled ? '旁路校正' : '恢复校正' }}
        </button>
      </section>

      <button
        type="button"
        class="panel-surface upmix-trigger"
        :class="{ active: upmixExpanded, running: upmixSessionActive }"
        :aria-expanded="upmixExpanded"
        aria-controls="welcome-upmix-drawer"
        :title="upmixTitle"
        @click="toggleUpmix"
      >
        <span class="upmix-label">上混</span>
        <svg class="chevron" :class="{ open: upmixExpanded }" viewBox="0 0 16 16" aria-hidden="true" focusable="false">
          <path d="M2.2 4.9 8 11.8l5.8-6.9" />
        </svg>
      </button>
    </header>

    <aside
      id="welcome-upmix-drawer"
      class="panel-surface upmix-drawer"
      :class="{ open: upmixExpanded }"
      :aria-hidden="upmixExpanded ? undefined : 'true'"
      :inert="!upmixExpanded"
      aria-label="立体声上混"
    >
      <div class="drawer-scroll">
        <UpmixControlPanel
          ref="upmixPanel"
          :selected-output="selectedOutput"
          :outputs="outputs"
          :profiles="profiles"
          :preferred-profile-id="selectedProfileId"
          :physical-layout="layoutChoice"
          :pro-enabled="isPro"
          @preview-layout="previewLayout = $event"
          @changed="handleUpmixChanged"
          @edit-profile="openProfile"
          @status-change="upmixRuntimeStatus = $event"
          @active-change="upmixSessionActive = $event"
        />
      </div>
    </aside>

    <footer class="bottom-layer">
      <div v-if="selectedOutput && !dashboardError && sceneCaption" class="scene-caption" role="status" :title="sceneCaption">
        {{ sceneCaption }}
      </div>
      <div v-if="dashboardError" class="panel-surface error-banner" role="alert" :title="dashboardError">
        <span>{{ dashboardError }}</span>
        <button v-if="retryAction" type="button" class="text-button" @click="retryLastAction">
          重试
        </button>
      </div>

      <div class="dock-grid">
        <section class="panel-surface profile-dock" aria-label="房间校正方案">
          <div class="profile-row">
            <span class="dock-label">当前方案</span>
            <label class="sr-only" for="welcome-profile">房间校正方案</label>
            <div class="inline-select profile-select">
              <select
                id="welcome-profile"
                v-model="selectedProfileId"
                :disabled="profileSelectDisabled"
                :title="profileSelectTitle"
                @change="applySelectedProfile"
              >
                <option v-if="!profilesForOutput.length" value="">
                  {{ dashboardBusy ? '正在读取方案…' : '此输出还没有方案' }}
                </option>
                <option v-else-if="!activeProfileForOutput" value="">
                  请选择校正方案
                </option>
                <option
                  v-for="profile in profilesForOutput"
                  :key="profile.id"
                  :value="profile.id"
                >
                  {{ profile.name }}
                </option>
              </select>
              <svg class="select-arrow" viewBox="0 0 16 16" aria-hidden="true" focusable="false">
                <path d="M2.2 4.9 8 11.8l5.8-6.9" />
              </svg>
            </div>
            <span v-if="selectedProfile" class="listening-mode">
              {{ selectedProfile.listening_mode === 'whole-room' ? '全屋覆盖' : '固定听音位' }}
            </span>
          </div>
        </section>

        <section class="panel-surface action-dock" aria-label="测量操作">
          <div class="measure-actions">
            <button
              v-if="hasResumableMeasurement"
              type="button"
              class="btn btn-secondary resume-btn"
              :disabled="dashboardBusy || !!profileBusy || upmixSessionActive"
              :title="resumeMeasurementTitle"
              :aria-label="resumeMeasurementTitle"
              @click="resumeMeasurement"
            >
              继续测量
            </button>
            <button
              v-if="selectedProfile && selectedProfile.device_type !== '5.0'"
              type="button"
              class="btn btn-secondary adjust-profile-btn"
              :disabled="dashboardBusy || !!profileBusy || upmixSessionActive"
              @click="openProfile(selectedProfile.id)"
            >
              调整方案
            </button>
            <button
              v-if="hdmiSweepAvailable"
              type="button"
              class="btn btn-primary"
              :disabled="dashboardBusy || !!profileBusy || upmixSessionActive"
              @click="openHdmiSweep"
            >
              <svg class="btn-icon" viewBox="0 0 24 24" aria-hidden="true" focusable="false">
                <path d="M12 2.8v18.4M2.8 12h18.4" />
              </svg>
              <span>新建测量</span>
            </button>
            <button
              v-else
              type="button"
              class="btn btn-primary"
              :disabled="dashboardBusy || !!profileBusy || upmixSessionActive || measurementDeviceType === null"
              :title="measurementDeviceType === null ? '5.0 暂不支持正式校正' : undefined"
              @click="startMeasurement"
            >
              <svg class="btn-icon" viewBox="0 0 24 24" aria-hidden="true" focusable="false">
                <path d="M12 2.8v18.4M2.8 12h18.4" />
              </svg>
              <span>{{ measurementDeviceType === null ? '5.0 正式校正暂不支持' : '新建测量' }}</span>
            </button>
          </div>
        </section>
      </div>
    </footer>
  </div>
</template>

<script setup lang="ts">
import { useLocalControl } from '../services/localControl'
import { formalMeasurementDeviceType } from '../models/workflow'
import { computed, nextTick, onMounted, onUnmounted, ref, watch } from 'vue'
import { useRouter } from 'vue-router'
import UpmixControlPanel from '../components/UpmixControlPanel.vue'
import { layoutForDeviceType, speakerLayouts, type SpeakerLayoutId } from '../models/speakerLayouts'
import { readLayout, rememberLayout, type LayoutChoice } from '../models/playbackLayout'
import {
  applySavedProfile,
  getEqStatus,
  getOutputDevices,
  listSavedProfiles,
  loadSavedProfile,
  setCorrectionEnabled,
  type AudioOutputDevice,
  type EqBackendStatus,
  type SavedProfile,
  type SavedProfileSummary,
  type UpmixMode,
} from '../services/backend'
import {
  hasMeasurementAccess,
  isPro,
} from '../stores/account'
import { platformCapabilities } from '../stores/platform'
import { placementHints } from '../stores/placement'
import { getRoomScan } from '../stores/roomScan'
import { useSpeakerScene, workspaceOutput } from '../stores/speakerScene'
import {
  activeProfileId,
  activeProfileName,
  calibrationResult,
  config,
  correctionEnabled,
  distanceCompensation,
  failedMeasurements,
  hasResumableMeasurement,
  restoreMeasurementSession,
  loadedProfileId,
  loadedProfileName,
  measurementRecordResults,
  measurementRecoveryUpdatedAt,
  restoreGraphicEqBands,
  subwooferIntegration,
} from '../stores/tuning'

const router = useRouter()
const outputs = ref<AudioOutputDevice[]>([])
const profiles = ref<SavedProfileSummary[]>([])
const selectedOutputId = ref('')
const selectedProfileId = ref('')
const eqStatus = ref<EqBackendStatus | null>(null)
const dashboardBusy = ref(false)
const profileBusy = ref('')
const dashboardError = ref('')
const retryAction = ref<(() => void) | null>(null)
const upmixRuntimeStatus = ref('')
const upmixSessionActive = ref(false)
const upmixExpanded = ref(false)

const selectedOutput = computed(() => outputs.value.find(
  (output) => output.id === selectedOutputId.value,
) ?? null)
// 3.5 mm / analog stereo outputs only expose 2.0 and 2.1 layout choices.
// Multichannel layouts are offered only when the output is HDMI or USB.
const expandedLayoutsAvailable = computed(() => {
  const output = selectedOutput.value
  return !!output && (output.is_hdmi || output.is_usb)
})
const availableLayouts = computed(() => {
  const ids: SpeakerLayoutId[] = expandedLayoutsAvailable.value
    ? ['2.0', '2.1', '4.0', '5.0', '5.1']
    : ['2.0', '2.1']
  return ids.map((id) => speakerLayouts[id])
})
function isLayoutAllowed(choice: LayoutChoice): choice is SpeakerLayoutId {
  return choice !== 'auto' && availableLayouts.value.some((layout) => layout.id === choice)
}
const profilesForOutput = computed(() => profiles.value.filter(
  (profile) => profile.output_device_id === selectedOutputId.value,
))
const selectedProfile = computed(() => profilesForOutput.value.find(
  (profile) => profile.id === selectedProfileId.value,
) ?? null)
const activeProfileForOutput = computed(() => profilesForOutput.value.find(
  (profile) => profile.active,
) ?? null)
const sceneProfile = computed(
  () => selectedProfile.value ?? activeProfileForOutput.value,
)
const upmixPanel = ref<InstanceType<typeof UpmixControlPanel> | null>(null)
const layoutChoice = ref<LayoutChoice>('auto')
const previewLayout = ref<SpeakerLayoutId | null>(null)
const playingLayout = computed(() => upmixPanel.value?.playingLayout ?? null)
const baseAutomaticLayout = computed<SpeakerLayoutId>(() => {
  if (!selectedOutput.value && config.deviceType) return layoutForDeviceType(config.deviceType)
  if (playingLayout.value) return playingLayout.value
  if (previewLayout.value) return previewLayout.value
  const panel = upmixPanel.value
  if (upmixExpanded.value && panel && panel.transport !== 'unavailable') return panel.targetLayout
  if (sceneProfile.value) return layoutForDeviceType(sceneProfile.value.device_type)
  const channels = selectedOutput.value?.channels
  if (channels === 4) return '4.0'
  if (channels === 5) return '5.0'
  if (channels === 6 || (panel?.transport === 'encoded' && panel.transportReady)) return '5.1'
  return '2.0'
})
const automaticLayout = computed<SpeakerLayoutId>(() => {
  const layout = baseAutomaticLayout.value
  return isLayoutAllowed(layout) ? layout : '2.0'
})
const displayedLayout = computed<SpeakerLayoutId>(() => (
  layoutChoice.value === 'auto' || !isLayoutAllowed(layoutChoice.value)
    ? automaticLayout.value
    : layoutChoice.value
))
const stereoHdmi = computed(() => platformCapabilities.platform === 'macos'
  && !!selectedOutput.value?.is_hdmi && selectedOutput.value.channels === 2)
const encodedSurround = computed(() => stereoHdmi.value
  && (displayedLayout.value === '5.0' || displayedLayout.value === '5.1'))
const inactiveChannels = computed(() => {
  // Show routing for stereo input, not a live level meter or a claim about the AVR's bass management.
  const layout = displayedLayout.value
  if (layout === '2.0' || layout === '2.1') return []
  const routed = new Set(speakerLayouts[playingLayout.value ?? '2.0'].speakers.map(s => s.id))
  return speakerLayouts[layout].speakers.filter(s => !routed.has(s.id)).map(s => s.id)
})
const sceneCaption = computed(() => {
  const layout = displayedLayout.value
  const panel = upmixPanel.value
  const target = playingLayout.value ?? previewLayout.value ?? (upmixExpanded.value ? panel?.targetLayout : null)
  if (encodedSurround.value && !playingLayout.value) return 'HDMI 双声道 · 点击音箱可单独试听 · 日常播放请启用上混'
  if (layout === '5.0' && target === '5.1') return playingLayout.value
    ? '5.1 上混输出 · 5.0 音箱布局' : '5.0 布局 · 5.1 上混待启用'
  if (target && target !== layout && layoutChoice.value !== 'auto') {
    return '音响布局 ' + layout + ' · 上混' + (playingLayout.value ? '输出 ' : '目标 ') + target + ' · 可选择自动布局跟随'
  }
  if (playingLayout.value) return layout + ' 上混已开启' + (layout === '5.1' && !panel?.lfeEnabled ? ' · 未单独提取 LFE' : '')
  if (inactiveChannels.value.length) return layout + ' 布局 · 立体声输入 · 半透明音箱待启用'
  return ''
})
function saveLayout() {
  rememberLayout(selectedOutputId.value, layoutChoice.value)
  if (selectedProfile.value?.device_type === '5.0' && layoutChoice.value !== '5.0') {
    selectedProfileId.value = activeProfileForOutput.value?.id ?? ''
  }
  if (stereoHdmi.value && (layoutChoice.value === '5.0' || layoutChoice.value === '5.1')) {
    upmixExpanded.value = true
    upmixPanel.value?.prepareSurround()
  }
  previewLayout.value = null
}
watch([selectedOutputId, expandedLayoutsAvailable], ([id]) => {
  workspaceOutput.value = id
  const remembered = readLayout(id)
  layoutChoice.value = isLayoutAllowed(remembered) ? remembered : 'auto'
  previewLayout.value = null
}, { flush: 'sync' })
watch(selectedProfileId, () => { previewLayout.value = null })
const measurementDeviceType = computed(() => formalMeasurementDeviceType(
  layoutChoice.value,
  displayedLayout.value,
  selectedOutput.value?.channels,
  sceneProfile.value?.device_type === 'bluetooth-pc',
  !!selectedOutput.value,
))
const hdmiSweepAvailable = computed(() => (
  platformCapabilities.platform === 'macos'
  && !!selectedOutput.value?.is_hdmi
  && displayedLayout.value === '5.0'
))
const recoveredRecordCount = computed(
  () => Object.keys(measurementRecordResults.value).length,
)
const correctionStateLabel = computed(() => {
  if (profileBusy.value) return '正在应用方案'
  if (dashboardBusy.value && !eqStatus.value) return '正在读取状态'
  if (!selectedOutputId.value) return '等待输出'
  if (playingLayout.value) return '上混已开启'
  if (encodedSurround.value) return '上混待启用'
  if (!eqStatus.value?.installed) return '系统校正不可用'
  if (!eqStatus.value.configured) return '尚未校正'
  return correctionEnabled.value ? '校正已开启' : '已旁路'
})
const correctionStateTone = computed(() => {
  if (profileBusy.value) return 'waiting'
  if ((dashboardBusy.value && !eqStatus.value) || !selectedOutputId.value) return 'waiting'
  if (playingLayout.value) return 'active'
  if (encodedSurround.value) return 'waiting'
  if (!eqStatus.value?.installed) return 'unavailable'
  if (!eqStatus.value.configured) return 'waiting'
  return correctionEnabled.value ? 'active' : 'bypassed'
})
const upmixStatus = computed(() => {
  if (upmixRuntimeStatus.value) return upmixRuntimeStatus.value
  if (!platformCapabilities.supports_system_upmix) return `${platformCapabilities.display_name} 暂不支持`
  if (!selectedProfile.value || selectedProfile.value.channel_count < 4) return '纯上混可用'
  return selectedProfile.value.upmix_config
    ? formatUpmixMode(selectedProfile.value.upmix_config.mode)
    : '可配置'
})
const outputDetailTitle = computed(() => {
  const output = selectedOutput.value
  if (!output) return dashboardBusy.value ? '正在读取输出设备' : '没有检测到输出设备'
  const connection = output.is_hdmi ? 'HDMI' : output.is_usb ? 'USB' : '模拟 / 内置'
  return [
    `${output.name}${output.is_default ? '（系统默认）' : ''}`,
    `PCM ${output.channels} 声道 · ${formatSampleRate(output.sample_rate)}`,
    `连接：${connection}`,
  ].join('\n')
})
const layoutTitle = computed(() => {
  const selected = layoutChoice.value === 'auto'
    ? `自动 · ${automaticLayout.value}`
    : displayedLayout.value
  return `音响布局：${selected}\n按实际接线选择电视或解码器后方的音箱，不改变系统 PCM 输出格式。`
})
const profileSelectTitle = computed(() => {
  const name = selectedProfile.value?.name ?? '未选择方案'
  if (!isPro.value) return `${name} · 切换方案需要专业版权限`
  if (!platformCapabilities.supports_system_eq_apply) {
    return `${name} · ${platformCapabilities.display_name} 暂不支持应用房间校正`
  }
  if (profileBusy.value) return `正在应用「${name}」…`
  if (dashboardBusy.value) return '正在读取方案，请稍候'
  if (upmixSessionActive.value) return '请先停止上混，再切换房间校正方案'
  if (stereoHdmi.value) return name + ' · 环绕方案随上混启用'
  const status = activeProfileForOutput.value?.id === selectedProfileId.value
    ? '当前生效'
    : '选择后将立即应用'
  return `${name} · ${status}`
})
const profileSelectDisabled = computed(() => (
  dashboardBusy.value
  || !!profileBusy.value
  || !isPro.value
  || upmixSessionActive.value
  || !platformCapabilities.supports_system_eq_apply
  || !profilesForOutput.value.length
))
const correctionToggleDisabled = computed(() => (
  dashboardBusy.value
  || upmixSessionActive.value
  || !isPro.value
  || !eqStatus.value?.configured
  || !platformCapabilities.supports_system_eq_toggle
))
const correctionDetailTitle = computed(() => {
  if (profileBusy.value) {
    return `正在应用「${selectedProfile.value?.name ?? ''}」，完成后生效`
  }
  const profile = activeProfileForOutput.value
  if (!profile) return '尚无校正方案'
  const mode = profile.listening_mode === 'whole-room' ? '全屋覆盖' : '固定听音位'
  return `${profile.name} · ${profile.channel_count} 声道 · ${mode}\n${correctionStateLabel.value}`
})
const toggleCorrectionTitle = computed(() => {
  if (!isPro.value) return '旁路系统校正需要专业版权限'
  if (!platformCapabilities.supports_system_eq_toggle) return `${platformCapabilities.display_name} 暂不支持系统校正开关`
  if (upmixSessionActive.value) return '请先停止上混，再切换系统校正'
  if (dashboardBusy.value) return '正在处理，请稍候'
  if (!eqStatus.value?.configured) return '请先应用一个房间校正方案'
  return correctionEnabled.value ? '暂时旁路系统校正，不删除当前方案' : '重新开启当前方案的房间校正'
})
const upmixTitle = computed(() => (
  `上混：${upmixStatus.value} · 点击${upmixExpanded.value ? '收起' : '展开'}设置`
))
const resumeMeasurementTitle = computed(() => {
  const parts = [`继续未完成测量：已恢复 ${recoveredRecordCount.value} 条记录`]
  if (failedMeasurements.value.length) parts.push(`${failedMeasurements.value.length} 条待重测`)
  if (measurementRecoveryUpdatedAt.value) {
    parts.push(formatDate(measurementRecoveryUpdatedAt.value))
  }
  return parts.join(' · ')
})

useSpeakerScene(() => ({
  layout: displayedLayout.value,
  liveAudition: !!playingLayout.value,
  hdmiAudition: encodedSurround.value && !playingLayout.value,
  auditionOutputDeviceId: selectedOutputId.value || null,
  inactiveChannels: inactiveChannels.value,
  // Loading a profile would replace the backend correction. Only reuse an
  // already loaded, matching measurement while previewing the room at home.
  placementHints: loadedProfileId.value && sceneProfile.value?.id === loadedProfileId.value
    && config.outputDeviceId === selectedOutputId.value
    && displayedLayout.value === layoutForDeviceType(config.deviceType)
    && getRoomScan(selectedOutputId.value, displayedLayout.value)
    ? placementHints.value : [],
}))

function toggleUpmix() {
  upmixExpanded.value = !upmixExpanded.value
}

function errorMessage(error: unknown) {
  return error instanceof Error ? error.message : String(error)
}

function setDashboardError(error: unknown, retry?: (() => void) | null) {
  dashboardError.value = errorMessage(error)
  retryAction.value = retry === undefined
    ? () => { void refreshDashboard() }
    : retry
}

function retryLastAction() {
  const action = retryAction.value
  retryAction.value = null
  action?.()
}

async function handleUpmixChanged() {
  try {
    await refreshEqStatus()
    if (dashboardError.value) {
      dashboardError.value = ''
      retryAction.value = null
    }
  } catch (error) {
    setDashboardError(error, () => { void retryEqStatus() })
  }
}

async function refreshDashboard() {
  dashboardBusy.value = true
  dashboardError.value = ''
  retryAction.value = null
  try {
    const nextOutputs = await getOutputDevices()
    const nextProfiles = hasMeasurementAccess.value
      ? await listSavedProfiles()
      : []
    outputs.value = nextOutputs
    profiles.value = nextProfiles
    const active = nextProfiles.find((profile) => profile.active)
    activeProfileId.value = active?.id ?? null
    activeProfileName.value = active?.name ?? ''
    // Refocusing the window after a CLI request must not switch an explicitly
    // selected HDMI output back to the last saved stereo profile.
    const preferredOutput = (
      nextOutputs.find(output => output.id === (selectedOutputId.value || workspaceOutput.value))?.id
      || active?.output_device_id
      || config.outputDeviceId
      || nextOutputs.find((output) => output.is_default)?.id
      || nextOutputs[0]?.id
      || ''
    )
    selectedOutputId.value = nextOutputs.some((output) => output.id === preferredOutput)
      ? preferredOutput
      : nextOutputs[0]?.id ?? ''
    selectDefaultProfile()
    await refreshEqStatus()
  } catch (error) {
    setDashboardError(error, () => { void refreshDashboard() })
  } finally {
    dashboardBusy.value = false
  }
}

function selectDefaultProfile() {
  const options = profilesForOutput.value
  if (options.some((profile) => profile.id === selectedProfileId.value)) return
  selectedProfileId.value = options.find((profile) => profile.active)?.id ?? ''
}

async function refreshEqStatus() {
  if (!selectedOutputId.value) {
    eqStatus.value = null
    correctionEnabled.value = false
    return
  }
  const output = selectedOutputId.value
  const status = await getEqStatus(output)
  if (output !== selectedOutputId.value) return
  eqStatus.value = status
  correctionEnabled.value = eqStatus.value.enabled
}

async function retryEqStatus() {
  try {
    await refreshEqStatus()
    dashboardError.value = ''
    retryAction.value = null
  } catch (error) {
    setDashboardError(error, () => { void retryEqStatus() })
  }
}

function restoreProfileState(profile: SavedProfile, activated: boolean) {
  calibrationResult.value = profile.correction
  distanceCompensation.value = profile.correction.distance_compensation ?? null
  subwooferIntegration.value = null
  config.outputDeviceId = profile.output_device_id
  config.listeningMode = profile.listening_mode
  config.useMixedPhase = profile.correction.fir_channels.length > 0
  restoreGraphicEqBands(profile.user_eq)
  if (['wired', 'bluetooth-pc', 'bluetooth-phone', '2.1', '4.0', '5.1'].includes(profile.device_type)) {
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
  if (activated) {
    activeProfileId.value = profile.id
    activeProfileName.value = profile.name
  }
}

function markProfileActive(profile: SavedProfile | SavedProfileSummary) {
  profiles.value = profiles.value.map((candidate) => (
    candidate.output_device_id === profile.output_device_id
      ? { ...candidate, active: candidate.id === profile.id }
      : candidate
  ))
}

async function openProfile(id: string) {
  profileBusy.value = id
  dashboardError.value = ''
  retryAction.value = null
  try {
    restoreProfileState(await loadSavedProfile(id), false)
    await router.push('/complete')
  } catch (error) {
    setDashboardError(error, () => { void openProfile(id) })
  } finally {
    profileBusy.value = ''
  }
}

async function activateProfile(id: string) {
  const restoreConfirmedSelection = () => {
    selectedProfileId.value = activeProfileForOutput.value?.id ?? ''
  }
  // 用户主动确认下拉选择后才进入这里；初始化与设备切换只负责回显当前方案。
  if (!id || profileBusy.value || dashboardBusy.value || upmixSessionActive.value) {
    restoreConfirmedSelection()
    return
  }
  if (!isPro.value) {
    restoreConfirmedSelection()
    setDashboardError(new Error('应用方案需要专业版权限'), null)
    return
  }
  if (!platformCapabilities.supports_system_eq_apply) {
    restoreConfirmedSelection()
    setDashboardError(new Error(`${platformCapabilities.display_name} 暂不支持应用房间校正`), null)
    return
  }
  const target = profiles.value.find((profile) => (
    profile.id === id && profile.output_device_id === selectedOutputId.value
  ))
  if (!target) {
    restoreConfirmedSelection()
    setDashboardError(new Error('找不到要应用的房间校正方案'), null)
    return
  }

  if (stereoHdmi.value && (target.device_type === '5.0' || target.channel_count === 6)) {
    layoutChoice.value = target.device_type === '5.0' ? '5.0' : '5.1'
    selectedProfileId.value = id
    dashboardError.value = ''
    retryAction.value = null
    saveLayout()
    return
  }

  const previousActive = activeProfileForOutput.value
    ? { ...activeProfileForOutput.value }
    : null
  const previousEnabled = correctionEnabled.value
  const previousEqStatus = eqStatus.value ? { ...eqStatus.value } : null
  let backendChanged = false

  profileBusy.value = id
  dashboardError.value = ''
  retryAction.value = null
  try {
    await applySavedProfile(id)
    backendChanged = true
    const profile = await loadSavedProfile(id)
    restoreProfileState(profile, true)
    selectedOutputId.value = profile.output_device_id
    selectedProfileId.value = profile.id
    markProfileActive(profile)
    correctionEnabled.value = true
    if (eqStatus.value) {
      eqStatus.value = { ...eqStatus.value, configured: true, enabled: true }
    }
    try {
      await refreshEqStatus()
    } catch (refreshError) {
      // The backend has confirmed the new profile. Keep that truth visible and
      // only retry the read, never the apply command.
      setDashboardError(
        new Error(`已应用「${profile.name}」，但状态刷新失败：${errorMessage(refreshError)}`),
        () => { void retryEqStatus() },
      )
    }
  } catch (error) {
    let rollbackError: unknown = null
    if (backendChanged && previousActive) {
      try {
        // Restore both the backend activation and the local tuning snapshot.
        await applySavedProfile(previousActive.id)
        const restored = await loadSavedProfile(previousActive.id)
        if (!previousEnabled) await setCorrectionEnabled(false)
        restoreProfileState(restored, true)
        markProfileActive(restored)
        selectedProfileId.value = restored.id
        selectedOutputId.value = restored.output_device_id
        eqStatus.value = previousEqStatus
          ? await getEqStatus(restored.output_device_id)
          : null
        correctionEnabled.value = eqStatus.value ? eqStatus.value.enabled : previousEnabled
      } catch (restoreError) {
        rollbackError = restoreError
        selectedProfileId.value = previousActive.id
        eqStatus.value = previousEqStatus
        correctionEnabled.value = previousEnabled
      }
    } else {
      // A rejected apply leaves the confirmed profile in place. Drop the
      // unconfirmed selection so the dock never looks successfully applied.
      selectedProfileId.value = previousActive?.id ?? ''
      try {
        await refreshEqStatus()
      } catch {
        eqStatus.value = previousEqStatus
        correctionEnabled.value = previousEnabled
      }
    }
    const reason = errorMessage(error)
    const message = rollbackError
      ? `应用失败：${reason}；恢复上一方案也失败：${errorMessage(rollbackError)}`
      : backendChanged && previousActive
        ? `应用失败，已恢复「${previousActive.name}」：${reason}`
        : reason
    setDashboardError(new Error(message), () => {
      selectedProfileId.value = id
      void activateProfile(id)
    })
  } finally {
    profileBusy.value = ''
  }
}

async function applySelectedProfile() {
  const requestedId = selectedProfileId.value
  // 让原生下拉先提交本次用户选择，再执行同步的权限/能力校验回退，
  // 这样 Vue 能观察到选择变化并把被拒绝的选项还原到界面。
  await nextTick()
  await activateProfile(requestedId)
}

async function toggleCorrection() {
  if (dashboardBusy.value || upmixSessionActive.value) return
  if (!isPro.value) {
    setDashboardError(new Error('旁路系统校正需要专业版权限'), null)
    return
  }
  if (!platformCapabilities.supports_system_eq_toggle) {
    setDashboardError(new Error(`${platformCapabilities.display_name} 暂不支持系统校正开关`), null)
    return
  }
  if (!eqStatus.value?.configured) return

  const previous = correctionEnabled.value
  const next = !previous
  dashboardBusy.value = true
  dashboardError.value = ''
  retryAction.value = null
  try {
    await setCorrectionEnabled(next)
    correctionEnabled.value = next
    if (eqStatus.value) eqStatus.value = { ...eqStatus.value, enabled: next }
    try {
      await refreshEqStatus()
    } catch (refreshError) {
      // The toggle was confirmed. Retrying here only refreshes status and
      // cannot accidentally switch correction back to its previous state.
      setDashboardError(
        new Error(`已${next ? '重新开启' : '旁路'}校正，但状态刷新失败：${errorMessage(refreshError)}`),
        () => { void retryEqStatus() },
      )
    }
  } catch (error) {
    correctionEnabled.value = previous
    if (eqStatus.value) eqStatus.value = { ...eqStatus.value, enabled: previous }
    try {
      await refreshEqStatus()
    } catch {
      correctionEnabled.value = previous
      if (eqStatus.value) eqStatus.value = { ...eqStatus.value, enabled: previous }
    }
    setDashboardError(error, () => { void toggleCorrection() })
  } finally {
    dashboardBusy.value = false
  }
}

watch(selectedOutputId, async () => {
  selectDefaultProfile()
  try {
    await refreshEqStatus()
  } catch (error) {
    setDashboardError(error, () => { void retryEqStatus() })
  }
})

const startMeasurement = () => {
  if (measurementDeviceType.value === null) return
  return router.push({
    path: '/device',
    query: {
      output: selectedOutputId.value,
      type: measurementDeviceType.value,
    },
  })
}
const openHdmiSweep = () => router.push({
  path: '/connect',
  query: { hdmi: selectedOutputId.value },
})
async function resumeMeasurement() {
  dashboardBusy.value = true
  dashboardError.value = ''
  retryAction.value = null
  try {
    // Opening a saved profile can change the active device and listening mode.
    if (!await restoreMeasurementSession()) throw new Error('未找到可继续的测量记录')
    await router.push({ path: '/connect', query: { resume: '1' } })
  } catch (error) {
    setDashboardError(error, resumeMeasurement)
  } finally {
    dashboardBusy.value = false
  }
}
const formatDate = (timestamp: number) => new Date(timestamp * 1000).toLocaleDateString()
const formatSampleRate = (sampleRate: number) => (
  sampleRate % 1_000 === 0
    ? `${sampleRate / 1_000} kHz`
    : `${(sampleRate / 1_000).toFixed(1)} kHz`
)
const formatUpmixMode = (mode: UpmixMode) => ({
  music: '音乐',
  cinema: '电影',
  ambient: '氛围',
}[mode])

onMounted(() => {
  window.addEventListener('focus', refreshDashboard)
  void refreshDashboard()
})
onUnmounted(() => window.removeEventListener('focus', refreshDashboard))

useLocalControl({
  'upmix.prepare': async ({ device, preset, cuts, source }) => {
    if (dashboardBusy.value || profileBusy.value || upmixSessionActive.value || !outputs.value.some(o => o.id === device))
      throw new Error('首页忙碌或输出不可用')
    selectedOutputId.value = device
    await nextTick()
    if (!upmixPanel.value || selectedOutputId.value !== device) throw new Error('上混面板未就绪')
    return upmixPanel.value.prepareAudition(device, preset, JSON.parse(cuts), source)
  },
})
</script>


<style scoped>
.dashboard {
  --ink: #10263e;
  --ink-soft: #29445f;
  --muted: #5f748a;
  --accent: #0067b8;
  --accent-strong: #005895;
  --accent-pressed: #004a7d;
  --accent-soft: #e8f2fb;
  --surface: rgba(247, 249, 254, .94);
  --line: rgba(199, 214, 232, .78);
  --line-strong: #b7c9da;
  --danger: #a12b22;
  --warning: #8a4b08;
  --success: #159957;
  --bar-height: 54px;
  --top-bar-height: var(--titlebar-height, 34px);
  --header-background: var(--titlebar-background);
  --header-border: var(--titlebar-border);
  --header-ink: #0d1f33;
  --header-ink-soft: #29445f;
  --header-muted: #5f748a;
  --header-icon: #365574;
  --header-accent: #0067d9;
  --bar-top: 0px;
  --bar-bottom: 0px;
  --bar-font: clamp(13px, 1.46vw, 20px);
  --dock-label-font: clamp(13px, 1.75vw, 24px);
  --dock-button-font: clamp(13px, 1.58vw, 22px);
  --bar-pad: clamp(12px, 1.15vw, 16px);
  position: relative;
  display: flow-root;
  width: 100%;
  height: 100%;
  color: var(--ink);
  font-family: "Segoe UI Variable Text", "Segoe UI", "PingFang SC", "Hiragino Sans GB", "Microsoft YaHei UI", sans-serif;
  font-variant-numeric: tabular-nums;
  -webkit-font-smoothing: antialiased;
  pointer-events: none;
}
.panel-surface { pointer-events: auto; min-width: 0; }
.dashboard button:disabled { cursor: not-allowed; opacity: .44; }

.top-layer {
  display: flex;
  align-items: stretch;
  width: 100%;
  height: var(--top-bar-height);
  margin: var(--bar-top) 0 0;
  padding: 0 var(--home-tools-space, 104px) 0 max(var(--bar-pad), var(--titlebar-safe-left, 0px));
  overflow: hidden;
  border: 0;
  border-bottom: 1px solid var(--header-border);
  border-radius: 0;
  background: var(--header-background);
  box-shadow: none;
  color: var(--header-ink);
}
.top-layer > * { min-width: 0; min-height: 0; }
.top-field { height: 100%; }
.output-panel {
  display: flex;
  flex: 0 1 238px;
  align-items: center;
  gap: clamp(8px, 1.45vw, 20px);
  min-width: 0;
  padding: 0;
  box-sizing: border-box;
}
.field-icon {
  flex: none;
  width: clamp(20px, 1.8vw, 24px);
  height: clamp(20px, 1.8vw, 24px);
  fill: none;
  stroke: var(--header-icon);
  stroke-width: 1.8;
  stroke-linecap: round;
  stroke-linejoin: round;
}
.decoder-field {
  display: flex;
  flex: 0 1 238px;
  align-items: center;
  min-width: 0;
  padding: 0;
  box-sizing: border-box;
  color: var(--header-ink-soft);
  pointer-events: auto;
}
.decoder-field .inline-select { margin: 0 clamp(8px, .9vw, 12px); }
.inline-select {
  position: relative;
  display: flex;
  flex: 1 1 auto;
  align-items: center;
  min-width: 0;
}
.inline-select select {
  width: 100%;
  height: 38px;
  min-height: 38px;
  margin: 0;
  padding: 0 22px 0 0;
  overflow: hidden;
  appearance: none;
  -webkit-appearance: none;
  border: 0;
  border-radius: 0;
  outline: 0;
  background: transparent;
  box-shadow: none;
  color: var(--ink);
  font-family: inherit;
  font-size: var(--bar-font);
  font-weight: 600;
  line-height: 1.25;
  text-overflow: ellipsis;
  white-space: nowrap;
  cursor: pointer;
  transition: color .15s ease;
}
.decoder-field select { color: var(--header-ink-soft); font-weight: 500; }
.top-layer .inline-select select {
  height: 100%;
  min-height: 0;
  color: var(--header-ink);
}
.top-layer .decoder-field .inline-select select { color: var(--header-ink-soft); }
.top-layer .inline-select select:hover:not(:disabled) { color: var(--header-accent); }
.inline-select select:focus-visible {
  outline: 2px solid var(--header-accent);
  outline-offset: 1px;
}
.inline-select select:disabled {
  color: #74889c;
  cursor: not-allowed;
  opacity: .72;
}
.select-arrow {
  position: absolute;
  top: 50%;
  right: 5px;
  flex: none;
  width: 18px;
  height: 18px;
  fill: none;
  stroke: var(--header-icon);
  stroke-width: 1.8;
  stroke-linecap: round;
  stroke-linejoin: round;
  pointer-events: none;
  transform: translateY(-50%);
}
.inline-select:has(select:disabled) .select-arrow { opacity: .45; }

/*
 * 全局 html[data-platform] .workspace select 会填充实色。首页三个内联
 * 下拉只保留文字与自绘箭头，因此用父级作用域提高优先级，且不波及
 * UpmixControlPanel 等子组件内的下拉。
 */
.dashboard .top-layer .inline-select select,
.dashboard .bottom-layer .inline-select select {
  border: 0;
  border-radius: 0;
  background: transparent;
  box-shadow: none;
  color: var(--ink);
}
.dashboard .top-layer .decoder-field .inline-select select {
  color: var(--header-ink-soft);
}

.status-panel {
  display: flex;
  flex: 0 1 286px;
  align-items: center;
  gap: clamp(12px, 2.7vw, 38px);
  min-width: 190px;
  padding: 0 clamp(8px, .9vw, 12px);
}
.state-pill {
  display: inline-flex;
  flex: none;
  align-items: center;
  gap: clamp(5px, .5vw, 7px);
  color: var(--header-muted);
  font-size: var(--bar-font);
  font-weight: 500;
  line-height: 1.2;
  white-space: nowrap;
}
.state-pill .state-dot {
  display: block;
  flex: none;
  width: clamp(12px, .98vw, 14px);
  height: clamp(12px, .98vw, 14px);
  fill: currentColor;
}
.state-pill.active { color: var(--accent); }
.state-pill.active .state-dot {
  color: var(--success);
}
.state-pill.waiting .state-dot { color: #7b8fa6; }
.state-pill.bypassed { color: var(--ink-soft); }
.state-pill.unavailable { color: var(--warning); }
.mini-btn,
.text-button {
  border: 0;
  border-radius: 0;
  background: transparent;
  color: var(--accent);
  font-family: inherit;
  font-weight: 600;
  white-space: nowrap;
}
.mini-btn {
  display: inline-flex;
  flex: none;
  align-items: center;
  justify-content: center;
  height: 100%;
  padding: 0 clamp(5px, .55vw, 8px);
  font-size: var(--bar-font);
  font-weight: 500;
  line-height: 1;
  transition: background-color .15s ease, color .15s ease;
}
.mini-btn:hover:not(:disabled) { background: var(--accent-soft); color: var(--accent-strong); }
.output-panel > .text-button {
  flex: none;
  padding: 3px 5px;
  font-size: clamp(12px, .95vw, 14px);
  line-height: 1.4;
  transition: background-color .15s ease, color .15s ease;
}
.text-button:hover:not(:disabled) { color: var(--accent-strong); }

.top-layer > .upmix-trigger {
  display: flex;
  flex: 0 0 104px;
  align-items: center;
  justify-content: flex-start;
  margin-left: auto;
  gap: clamp(7px, .65vw, 9px);
  height: 100%;
  padding: 0 10px 0 clamp(10px, 1vw, 14px);
  border: 0;
  border-radius: 0;
  background: transparent;
  color: var(--accent);
  font-family: inherit;
  font-size: var(--bar-font);
  font-weight: 500;
  line-height: 1.2;
  text-align: left;
  white-space: nowrap;
  transition: background-color .16s ease, color .16s ease;
}
.top-layer > .upmix-trigger:hover { background: #edf5fd; color: var(--accent-strong); }
.top-layer > .upmix-trigger.active {
  background: transparent;
  color: var(--header-accent);
}
.top-layer .inline-select select {
  min-height: 0;
  height: var(--top-bar-height);
}
.top-layer > .upmix-trigger:focus-visible {
  outline-offset: -3px;
}
.upmix-label { display: block; }
.chevron {
  display: block;
  flex: none;
  width: 18px;
  height: 18px;
  fill: none;
  stroke: currentColor;
  stroke-width: 1.8;
  stroke-linecap: round;
  stroke-linejoin: round;
  transform: rotate(-90deg);
  transition: transform .2s ease;
}
.chevron.open { transform: rotate(0deg); }

.upmix-drawer {
  position: absolute;
  top: var(--top-bar-height);
  right: 0;
  bottom: var(--bar-height);
  z-index: 10;
  width: var(--drawer-width);
  max-height: none;
  padding: 0;
  overflow-x: hidden;
  overflow-y: auto;
  overscroll-behavior: contain;
  border: 0;
  border-left: 1px solid rgba(199, 214, 232, .9);
  border-radius: 0;
  background: #fbfcff;
  scrollbar-width: thin;
  scrollbar-color: #c3d2e2 transparent;
  pointer-events: none;
  visibility: hidden;
  transform: translate3d(calc(100% + 12px), 0, 0);
  transition:
    transform var(--home-motion-duration, 360ms) var(--home-motion-ease, cubic-bezier(.22, .61, .36, 1)),
    visibility 0s linear var(--home-motion-duration, 360ms);
  will-change: transform;
}
.upmix-drawer.open {
  visibility: visible;
  pointer-events: auto;
  transform: translate3d(0, 0, 0);
  transition:
    transform var(--home-motion-duration, 360ms) var(--home-motion-ease, cubic-bezier(.22, .61, .36, 1)),
    visibility 0s linear 0s;
}

@media (max-width: 860px) {
  .output-panel { gap: 8px; }
  .decoder-field .inline-select { margin-inline: 6px; }
  .status-panel {
    flex-basis: 160px;
    min-width: 160px;
    gap: 4px;
    padding-inline: 4px;
    overflow: hidden;
  }
  .status-panel .mini-btn { padding-inline: 2px; }
  .top-layer > .upmix-trigger {
    flex-basis: 92px;
    gap: 6px;
    padding-inline: 8px;
  }
}
.upmix-drawer::-webkit-scrollbar { width: 8px; }
.upmix-drawer::-webkit-scrollbar-thumb {
  border: 2px solid transparent;
  border-radius: 0;
  background: #c6d4e1;
  background-clip: padding-box;
}
.drawer-scroll {
  min-width: 0;
  padding: clamp(15px, 1.35vw, 18px) clamp(16px, 1.9vw, 26px) 16px;
}

.bottom-layer {
  position: absolute;
  right: 0;
  bottom: 0;
  left: 0;
  height: var(--bar-height);
  width: 100%;
  min-width: 0;
  transform: none;
}
.scene-caption {
  position: absolute;
  bottom: calc(100% + 64px);
  left: 50%;
  z-index: 4;
  display: block;
  width: fit-content;
  max-width: calc(100% - 32px);
  margin: 0;
  padding: 1px 0;
  overflow: hidden;
  border-radius: 0;
  background: transparent;
  color: #315579;
  font-size: clamp(16px, 1.46vw, 20px);
  font-weight: 500;
  line-height: 1.5;
  text-align: center;
  text-overflow: ellipsis;
  white-space: nowrap;
  transform: translateX(-50%);
  transition:
    left var(--home-motion-duration, 360ms) var(--home-motion-ease, cubic-bezier(.22, .61, .36, 1)),
    bottom var(--home-motion-duration, 360ms) var(--home-motion-ease, cubic-bezier(.22, .61, .36, 1));
}
.dashboard.upmix-open .scene-caption {
  /* 展开后收拢到音箱下沿与底栏之间，左侧场景缩放时仍不压住箱体。 */
  bottom: calc(100% + 72px);
  max-width: calc(100% - var(--drawer-width) - 16px);
  left: calc(50% - var(--drawer-width) / 2);
}
.dock-grid {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: clamp(8px, 1vw, 16px);
  width: 100%;
  height: 100%;
  min-width: 0;
  padding: 0 var(--bar-pad);
  overflow: hidden;
  border: 0;
  border-top: 1px solid rgba(190, 205, 224, .72);
  border-radius: 0;
  background: var(--surface);
  box-shadow: none;
  pointer-events: auto;
}
.profile-dock,
.action-dock {
  min-width: 0;
  border: 0;
  background: transparent;
}
.profile-dock { flex: 1 1 auto; }
.action-dock {
  display: flex;
  flex: none;
  align-items: center;
  justify-content: flex-end;
}
.profile-row,
.measure-actions {
  display: flex;
  align-items: center;
  min-width: 0;
}
.profile-row {
  height: 100%;
  justify-content: flex-start;
  gap: clamp(4px, .58vw, 8px);
}
.dock-label,
.listening-mode {
  flex: none;
  color: var(--muted);
  font-size: var(--dock-label-font);
  font-weight: 500;
  line-height: 1.2;
  white-space: nowrap;
}
.profile-select {
  flex: 0 1 auto;
  width: auto;
  max-width: min(180px, 22vw);
}
.profile-select select {
  width: auto;
  max-width: 100%;
  color: var(--ink);
  font-size: var(--dock-label-font);
  font-weight: 600;
}
.measure-actions {
  justify-content: flex-end;
  gap: clamp(5px, .65vw, 10px);
}
.btn {
  display: inline-flex;
  flex: none;
  align-items: center;
  justify-content: center;
  gap: clamp(4px, .45vw, 6px);
  height: clamp(34px, 3.55vw, 48px);
  min-height: 0;
  padding: 0 clamp(9px, .95vw, 15px);
  border: 1px solid transparent;
  border-radius: 0;
  font-family: inherit;
  font-size: var(--dock-button-font);
  font-weight: 600;
  line-height: 1.2;
  white-space: nowrap;
  transition: background-color .16s ease, border-color .16s ease, color .16s ease;
}
.btn-icon {
  flex: none;
  width: clamp(16px, 1.3vw, 18px);
  height: clamp(16px, 1.3vw, 18px);
  fill: none;
  stroke: currentColor;
  stroke-width: 1.9;
  stroke-linecap: round;
  stroke-linejoin: round;
}
.bottom-layer .btn-primary {
  border-color: var(--accent);
  background: var(--accent);
  color: #fff;
}
.bottom-layer .btn-primary:hover:not(:disabled) {
  border-color: var(--accent-strong);
  background: var(--accent-strong);
}
.bottom-layer .btn-primary:active:not(:disabled) { background: var(--accent-pressed); }
.bottom-layer .btn-secondary {
  border-color: rgba(0, 103, 184, .52);
  background: rgba(235, 245, 255, .78);
  color: var(--accent);
}
.bottom-layer .btn-secondary:hover:not(:disabled) {
  border-color: var(--accent);
  background: var(--accent-soft);
  color: var(--accent-strong);
}

.error-banner {
  position: absolute;
  bottom: calc(100% + 64px);
  left: 50%;
  z-index: 6;
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
  width: min(680px, 100%);
  margin: 0;
  padding: 8px 12px;
  border: 1px solid #ecc7c3;
  border-left: 3px solid #b83b32;
  border-radius: 0;
  background: rgba(253, 246, 245, .97);
  color: var(--danger);
  font-size: clamp(12px, 1vw, 14px);
  line-height: 1.45;
  transform: translateX(-50%);
}
.dashboard.upmix-open .error-banner {
  bottom: calc(100% + 72px);
  max-width: calc(100% - var(--drawer-width) - 16px);
  left: calc(50% - var(--drawer-width) / 2);
  width: min(640px, calc(100% - var(--drawer-width) - 24px));
}
.error-banner > span {
  flex: 1 1 auto;
  min-width: 0;
  overflow-wrap: anywhere;
}
.error-banner .text-button {
  flex: none;
  padding: 4px 7px;
  color: var(--danger);
  font-size: clamp(12px, .95vw, 14px);
  line-height: 1.4;
}
.error-banner .text-button:hover:not(:disabled) { background: #f8e3e0; color: var(--danger); }
.sr-only {
  position: absolute;
  width: 1px;
  height: 1px;
  overflow: hidden;
  clip-path: inset(50%);
  white-space: nowrap;
}

@media (max-width: 960px) {
  .dashboard {
    --dock-label-font: 13px;
    --dock-button-font: 13px;
  }
  .profile-select { max-width: min(164px, 21vw); }
}
@media (prefers-reduced-motion: reduce) {
  .dashboard *,
  .dashboard *::before,
  .dashboard *::after { transition: none !important; }
}
</style>
