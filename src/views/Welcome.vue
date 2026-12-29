<template>
  <div class="dashboard">
    <header class="top-layer">
      <section class="panel-surface output-panel" aria-label="输出设备">
        <div class="output-head">
          <label class="panel-label" for="welcome-output">输出设备</label>
          <span v-if="selectedOutput" class="output-meta">
            PCM {{ selectedOutput.channels }} 声道 · {{ formatSampleRate(selectedOutput.sample_rate) }}
          </span>
          <button
            v-else-if="!dashboardBusy"
            type="button"
            class="text-button"
            @click="refreshDashboard"
          >
            重新选择
          </button>
        </div>
        <select
          id="welcome-output"
          v-model="selectedOutputId"
          :disabled="dashboardBusy || upmixSessionActive || !outputs.length"
        >
          <option v-if="!outputs.length" value="">
            {{ dashboardBusy ? '正在读取输出设备…' : '没有检测到输出设备' }}
          </option>
          <option v-for="output in outputs" :key="output.id" :value="output.id">
            {{ output.name }}{{ output.is_default ? ' · 默认' : '' }}
          </option>
        </select>
      </section>

      <label class="decoder-field" title="按实际接线选择电视或解码器后方的音箱。此设置不改变系统 PCM 输出格式。">
        <span>音响布局</span>
        <select id="speaker-layout" v-model="layoutChoice" :disabled="!selectedOutput || upmixSessionActive" @change="saveLayout">
          <option value="auto">自动 · {{ automaticLayout }}</option>
          <option v-for="layout in availableLayouts" :key="layout.id" :value="layout.id">{{ layout.label }}</option>
        </select>
      </label>

      <section class="panel-surface status-panel" aria-label="当前状态">
        <div class="status-main">
          <div class="status-name">
            <span class="panel-label">当前方案</span>
            <strong :title="activeProfileForOutput?.name || '未启用方案'">
              {{ activeProfileForOutput?.name || '未启用方案' }}
            </strong>
          </div>
          <span class="state-pill" :class="correctionStateTone">
            <i aria-hidden="true"></i>{{ correctionStateLabel }}
          </span>
        </div>
        <div class="status-sub">
          <span
            v-if="isPreviewing"
            class="preview-label"
            :title="selectedProfile?.name"
          >
            正在预览 · {{ selectedProfile?.name }}
          </span>
          <span
            v-else-if="!dashboardBusy && !activeProfileForOutput && !selectedProfile"
            class="sample-label"
          >
            {{ selectedOutput ? '尚无校正方案' : '示例布局' }}
          </span>
          <span v-else-if="selectedProfile" class="status-meta">
            {{ selectedProfile.channel_count }} 声道 ·
            {{ selectedProfile.listening_mode === 'whole-room' ? '全屋覆盖' : '固定听音位' }}
          </span>
          <span v-else class="status-meta">选择输出后查看方案</span>
          <button
            type="button"
            class="mini-btn"
            :disabled="
              dashboardBusy
              || upmixSessionActive
              || !isPro
              || !eqStatus?.configured
              || !platformCapabilities.supports_system_eq_toggle
            "
            @click="toggleCorrection"
          >
            {{ correctionEnabled ? '暂时旁路' : '重新开启' }}
          </button>
        </div>
      </section>

      <button
        type="button"
        class="panel-surface upmix-trigger"
        :class="{ active: upmixSessionActive }"
        :aria-expanded="upmixExpanded"
        aria-controls="welcome-upmix-drawer"
        @click="toggleUpmix"
      >
        <span class="upmix-dot" aria-hidden="true"></span>
        <span class="upmix-copy">
          <small>上混</small>
          <strong>{{ upmixStatus }}</strong>
        </span>
        <span class="chevron" :class="{ open: upmixExpanded }" aria-hidden="true"></span>
      </button>
    </header>

    <aside
      v-show="upmixExpanded"
      id="welcome-upmix-drawer"
      class="panel-surface upmix-drawer"
      aria-label="立体声上混"
    >
      <div class="drawer-head">
        <strong>立体声上混</strong>
        <button
          type="button"
          class="close-button"
          aria-label="收起上混面板"
          @click="upmixExpanded = false"
        >
          ×
        </button>
      </div>
      <div class="drawer-scroll">
        <UpmixControlPanel
          ref="upmixPanel"
          :selected-output="selectedOutput"
          :outputs="outputs"
          :profiles="profiles"
          :preferred-profile-id="selectedProfileId"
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
      <div v-if="selectedOutput" class="scene-caption" role="status">{{ sceneCaption }}</div>
      <div v-if="dashboardError" class="panel-surface error-banner" role="alert">
        <span>{{ dashboardError }}</span>
        <button v-if="retryAction" type="button" class="text-button" @click="retryLastAction">
          重试
        </button>
      </div>

      <div class="dock-grid">
        <section class="panel-surface profile-dock" aria-label="房间校正方案">
          <div class="profile-row">
            <label class="sr-only" for="welcome-profile">房间校正方案</label>
            <select
              id="welcome-profile"
              v-model="selectedProfileId"
              :disabled="dashboardBusy || upmixSessionActive || !profilesForOutput.length"
            >
              <option v-if="!profilesForOutput.length" value="">
                {{ dashboardBusy ? '正在读取方案…' : '此输出还没有方案' }}
              </option>
              <option v-else-if="!activeProfileForOutput" value="">
                示例 · 2.0（未校准）
              </option>
              <option
                v-for="profile in profilesForOutput"
                :key="profile.id"
                :value="profile.id"
              >
                {{ profile.name }}{{ profile.active ? ' · 当前生效' : '' }}
              </option>
            </select>
            <button
              v-if="selectedProfile"
              type="button"
              class="btn btn-secondary"
              :disabled="dashboardBusy || !!profileBusy || upmixSessionActive"
              @click="openProfile(selectedProfile.id)"
            >调整方案</button>
            <button
              v-if="isPreviewing || (selectedProfile && !correctionEnabled)"
              type="button"
              class="btn btn-primary"
              :disabled="!selectedProfileId || !!profileBusy || !isPro || upmixSessionActive"
              @click="activateProfile(selectedProfileId)"
            >
              {{ profileBusy ? '正在应用…' : '应用方案' }}
            </button>
            <button
              v-if="isPreviewing"
              type="button"
              class="btn btn-secondary"
              :disabled="dashboardBusy || !!profileBusy || upmixSessionActive"
              @click="cancelPreview"
            >
              取消预览
            </button>
          </div>
        </section>

        <section class="panel-surface action-dock" aria-label="测量操作">
          <div v-if="hasResumableMeasurement" class="resume-row">
            <div class="resume-copy">
              <span class="panel-label">未完成测量</span>
              <span>
                已恢复 {{ recoveredRecordCount }} 条记录
                <template v-if="failedMeasurements.length">
                  · {{ failedMeasurements.length }} 条待重测
                </template>
                <template v-if="measurementRecoveryUpdatedAt">
                  · {{ formatDate(measurementRecoveryUpdatedAt) }}
                </template>
              </span>
            </div>
            <button type="button" class="btn btn-secondary compact-btn" :disabled="dashboardBusy || !!profileBusy || upmixSessionActive" @click="resumeMeasurement">
              继续测量
            </button>
          </div>

          <div class="measure-actions">
            <button type="button" class="btn btn-primary" :disabled="dashboardBusy || !!profileBusy || upmixSessionActive" @click="startMeasurement">
              新建测量
            </button>
            <button
              v-if="platformCapabilities.platform === 'macos' && selectedOutput"
              type="button"
              class="btn btn-secondary"
              :disabled="upmixSessionActive || dashboardBusy"
              @click="openHdmiSweep"
            >
              HDMI 5.0 扫频
            </button>
          </div>
        </section>
      </div>
    </footer>
  </div>
</template>

<script setup lang="ts">
import { useLocalControl } from '../services/localControl'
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
const isPreviewing = computed(() => (
  !!selectedProfile.value
  && selectedProfile.value.id !== activeProfileForOutput.value?.id
))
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
  if (layout === '5.0' && target === '5.1') return playingLayout.value
    ? '5.1 上混输出 · 5.0 音箱布局' : '5.0 布局 · 5.1 上混待启用'
  if (target && target !== layout && layoutChoice.value !== 'auto') {
    return '音响布局 ' + layout + ' · 上混' + (playingLayout.value ? '输出 ' : '目标 ') + target + ' · 可选择自动布局跟随'
  }
  if (playingLayout.value) return layout + ' 上混已开启' + (layout === '5.1' && !panel?.lfeEnabled ? ' · 未单独提取 LFE' : '')
  if (inactiveChannels.value.length) return layout + ' 布局 · 立体声输入 · 半透明音箱待启用'
  if (layout === '5.0') return '5.0 布局 · 无独立低音炮'
  return layout === '2.1' ? '2.1 布局 · 低音炮由设备分频' : '2.0 立体声'
})
function saveLayout() {
  rememberLayout(selectedOutputId.value, layoutChoice.value)
  previewLayout.value = null
}
watch([selectedOutputId, expandedLayoutsAvailable], ([id]) => {
  workspaceOutput.value = id
  const remembered = readLayout(id)
  layoutChoice.value = isLayoutAllowed(remembered) ? remembered : 'auto'
  previewLayout.value = null
}, { flush: 'sync' })
watch(selectedProfileId, () => { previewLayout.value = null })
const measurementDeviceType = computed(() => {
  const channels = selectedOutput.value?.channels
  if (channels === 4) return '4.0'
  if (channels === 6) return '5.1'
  if (displayedLayout.value === '2.1') return '2.1'
  if (sceneProfile.value?.device_type === 'bluetooth-pc') return 'bluetooth-pc'
  return selectedOutput.value ? 'wired' : ''
})
const recoveredRecordCount = computed(
  () => Object.keys(measurementRecordResults.value).length,
)
const correctionStateLabel = computed(() => {
  if (dashboardBusy.value && !eqStatus.value) return '正在读取状态'
  if (!selectedOutputId.value) return '等待输出'
  if (!eqStatus.value?.installed) return '系统校正不可用'
  if (!eqStatus.value.configured) return '等待应用'
  return correctionEnabled.value ? '校正已开启' : '已旁路'
})
const correctionStateTone = computed(() => {
  if ((dashboardBusy.value && !eqStatus.value) || !selectedOutputId.value) return 'waiting'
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

useSpeakerScene(() => ({
  layout: displayedLayout.value,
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

function cancelPreview() {
  selectedProfileId.value = activeProfileForOutput.value?.id ?? ''
}

function setDashboardError(error: unknown, retry?: () => void) {
  dashboardError.value = error instanceof Error ? error.message : String(error)
  retryAction.value = retry ?? (() => { void refreshDashboard() })
}

function retryLastAction() {
  const action = retryAction.value
  retryAction.value = null
  action?.()
}

async function handleUpmixChanged() {
  await refreshEqStatus()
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
  if (!id || !platformCapabilities.supports_system_eq_apply) return
  profileBusy.value = id
  dashboardError.value = ''
  retryAction.value = null
  try {
    await applySavedProfile(id)
    const profile = await loadSavedProfile(id)
    restoreProfileState(profile, true)
    selectedOutputId.value = profile.output_device_id
    selectedProfileId.value = profile.id
    correctionEnabled.value = true
    await refreshDashboard()
  } catch (error) {
    setDashboardError(error, () => { void activateProfile(id) })
  } finally {
    profileBusy.value = ''
  }
}

async function toggleCorrection() {
  dashboardBusy.value = true
  dashboardError.value = ''
  retryAction.value = null
  try {
    const next = !correctionEnabled.value
    await setCorrectionEnabled(next)
    correctionEnabled.value = next
    await refreshEqStatus()
  } catch (error) {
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
    setDashboardError(error, () => { void refreshEqStatus() })
  }
})

const startMeasurement = () => router.push({
  path: '/device',
  query: {
    output: selectedOutputId.value,
    type: measurementDeviceType.value,
  },
})
const openHdmiSweep = () => router.push({
  path: '/connect',
  query: { hdmi: selectedOutputId.value },
})
async function resumeMeasurement() {
  dashboardBusy.value = true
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
  --surface: rgba(247, 250, 253, .94);
  --surface-solid: #f8fbfe;
  --line: #d7e2ed;
  --line-strong: #b7c9da;
  --danger: #a12b22;
  --warning: #8a4b08;
  position: relative;
  width: 100%;
  height: 100%;
  color: var(--ink);
  font-family: "Segoe UI Variable Text", "Segoe UI", "PingFang SC", "Hiragino Sans GB", "Microsoft YaHei UI", sans-serif;
  font-variant-numeric: tabular-nums;
  -webkit-font-smoothing: antialiased;
  pointer-events: none;
}
.panel-surface { pointer-events: auto; min-width: 0; }

.top-layer {
  display: grid;
  grid-template-columns: minmax(164px, 1.15fr) minmax(112px, .68fr) minmax(190px, 1.08fr) minmax(120px, .72fr);
  align-items: stretch;
  margin: 14px 178px 0 18px;
  padding: 0;
  overflow: hidden;
  border: 1px solid var(--line);
  border-radius: 0;
  background: var(--surface);
  color: var(--ink);
}
.top-layer > * { min-width: 0; }
.top-layer > * + * { border-left: 1px solid var(--line); }
.output-panel, .status-panel, .top-layer > .decoder-field {
  padding: 10px 13px;
}
.output-panel {
  display: flex;
  flex-direction: column;
  justify-content: center;
  padding-left: 15px;
}
.status-panel {
  display: flex;
  flex-direction: column;
  justify-content: center;
}
.decoder-field {
  display: flex;
  flex-direction: column;
  justify-content: center;
  gap: 5px;
  min-width: 0;
  color: var(--ink-soft);
  pointer-events: auto;
}
.decoder-field > span {
  display: block;
  color: var(--ink-soft);
  font-size: 10.5px;
  font-weight: 600;
  line-height: 1.3;
}
.decoder-field select {
  padding: 5px 6px;
  font-size: 11px;
}

.output-head, .status-main, .status-sub, .resume-row,
.profile-row, .measure-actions, .error-banner, .drawer-head {
  display: flex;
  align-items: center;
}
.output-head, .resume-row, .error-banner, .drawer-head {
  justify-content: space-between;
  gap: 8px;
}
.output-head { gap: 6px; }
.status-main {
  align-items: flex-start;
  justify-content: space-between;
  gap: 8px;
}
.status-sub {
  justify-content: space-between;
  gap: 6px;
  min-width: 0;
  margin-top: 5px;
  color: var(--muted);
  font-size: 10.5px;
  line-height: 1.5;
}
.panel-label, .output-meta, .status-sub, .resume-copy { color: var(--muted); font-size: 11px; }
.panel-label, .state-pill, .mini-btn, .btn, .text-button, .close-button { white-space: nowrap; }
.output-meta, .status-name, .status-name strong, .status-sub span, .upmix-copy strong {
  min-width: 0;
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}
.output-head .panel-label, .status-name .panel-label {
  color: var(--ink-soft);
  font-size: 10.5px;
  font-weight: 600;
  line-height: 1.3;
}
.output-head .panel-label { flex: none; }
.output-meta {
  flex: 1 1 auto;
  color: var(--muted);
  font-size: 10px;
  line-height: 1.3;
  text-align: right;
}

.dashboard select {
  width: 100%;
  min-width: 0;
  min-height: 34px;
  padding: 5px 8px;
  border: 1px solid var(--line-strong);
  border-radius: 0;
  background-color: #fff;
  color: var(--ink);
  font-family: inherit;
  font-size: 11.5px;
  font-weight: 500;
  line-height: 1.4;
  transition: border-color .16s ease, background-color .16s ease, box-shadow .16s ease;
}
.dashboard select:hover:not(:disabled) {
  border-color: #8fa9c1;
  background-color: #fbfdff;
}
.dashboard select:focus-visible {
  border-color: var(--accent);
  outline: 2px solid var(--accent);
  outline-offset: 1px;
}
.dashboard select:disabled {
  background-color: #eef3f8;
  color: #6b7f93;
  cursor: not-allowed;
  opacity: 1;
}
.output-panel select { margin-top: 5px; }

.status-name {
  display: flex;
  flex: 1 1 auto;
  flex-direction: column;
  align-items: flex-start;
  gap: 1px;
}
.status-name strong {
  display: block;
  max-width: 100%;
  color: var(--ink);
  font-size: 14px;
  font-weight: 600;
  line-height: 1.3;
}
.state-pill {
  display: inline-flex;
  flex: none;
  align-items: center;
  gap: 6px;
  margin-top: 1px;
  color: var(--muted);
  font-size: 10.5px;
  font-weight: 600;
  line-height: 1.4;
}
.state-pill i {
  display: block;
  flex: none;
  width: 6px;
  height: 6px;
  border-radius: 0;
  background: currentColor;
}
.state-pill.waiting { color: var(--muted); }
.state-pill.active { color: var(--accent); }
.state-pill.bypassed { color: var(--ink-soft); }
.state-pill.unavailable { color: var(--warning); }
.status-sub span {
  display: block;
  flex: 1 1 auto;
}
.preview-label { color: var(--accent); font-weight: 600; }

.mini-btn, .text-button, .close-button {
  border: 0;
  border-radius: 0;
  background: transparent;
  color: var(--accent);
  font-family: inherit;
  font-weight: 600;
}
.mini-btn {
  display: inline-flex;
  flex: none;
  align-items: center;
  justify-content: center;
  height: 24px;
  padding: 0 5px;
  font-size: 10.5px;
  line-height: 1;
  transition: background-color .15s ease, color .15s ease;
}
.text-button {
  padding: 3px 6px;
  font-size: 11.5px;
  line-height: 1.4;
  transition: background-color .15s ease, color .15s ease;
}
.mini-btn:hover:not(:disabled), .text-button:hover:not(:disabled) {
  background: var(--accent-soft);
  color: var(--accent-strong);
}
.close-button {
  display: inline-grid;
  place-items: center;
  flex: none;
  width: 26px;
  height: 26px;
  padding: 0;
  color: var(--muted);
  font-size: 18px;
  line-height: 1;
  transition: background-color .15s ease, color .15s ease;
}
.close-button:hover { background: var(--accent-soft); color: var(--ink); }
.dashboard button:disabled { cursor: not-allowed; opacity: .46; }

.top-layer > .upmix-trigger {
  display: flex;
  align-items: center;
  gap: 8px;
  min-width: 0;
  padding: 10px 10px 10px 13px;
  border-top: 0;
  border-right: 0;
  border-bottom: 0;
  border-left: 1px solid var(--line);
  border-radius: 0;
  background: transparent;
  color: var(--ink);
  font-family: inherit;
  text-align: left;
  transition: background-color .16s ease, color .16s ease;
}
.top-layer > .upmix-trigger:hover { background: #edf4fa; }
.top-layer > .upmix-trigger.active {
  background: var(--accent-soft);
  color: var(--accent);
  box-shadow: inset 0 -3px 0 var(--accent);
}
.upmix-dot {
  display: block;
  flex: none;
  width: 7px;
  height: 7px;
  border-radius: 0;
  background: #9fb1c4;
  transition: background-color .16s ease;
}
.upmix-trigger.active .upmix-dot { background: var(--accent); }
.upmix-copy {
  flex: 1 1 auto;
  min-width: 0;
  font-size: 12px;
  line-height: 1.25;
}
.upmix-copy small {
  display: block;
  color: var(--muted);
  font-size: 10px;
  font-weight: 600;
  line-height: 1.25;
}
.upmix-copy strong {
  display: block;
  margin-top: 2px;
  color: var(--ink);
  font-size: 12px;
  font-weight: 600;
  line-height: 1.3;
}
.upmix-trigger.active .upmix-copy small,
.upmix-trigger.active .upmix-copy strong { color: var(--accent); }
.chevron {
  flex: none;
  width: 7px;
  height: 7px;
  border: solid currentColor;
  border-width: 0 1.5px 1.5px 0;
  transform: rotate(45deg);
  transition: transform .18s ease;
}
.chevron.open { transform: rotate(225deg); }

.upmix-drawer, .dock-grid, .error-banner {
  border: 1px solid var(--line);
  border-radius: 0;
  background: var(--surface);
}
.upmix-drawer {
  position: absolute;
  top: 106px;
  right: 18px;
  z-index: 10;
  width: var(--drawer-width);
  max-height: calc(100% - 220px);
  padding: 0;
  overflow-x: hidden;
  overflow-y: auto;
  background: rgba(248, 251, 254, .97);
  scrollbar-width: thin;
  scrollbar-color: var(--line-strong) transparent;
}
.upmix-drawer::-webkit-scrollbar { width: 8px; }
.upmix-drawer::-webkit-scrollbar-thumb {
  border: 2px solid transparent;
  border-radius: 0;
  background: #c6d4e1;
  background-clip: padding-box;
}
.drawer-head {
  position: sticky;
  top: 0;
  z-index: 2;
  padding: 10px 12px 10px 16px;
  border-bottom: 1px solid var(--line);
  background: #f1f6fb;
}
.drawer-head strong {
  color: var(--ink);
  font-size: 12px;
  font-weight: 600;
  line-height: 1.4;
}
.drawer-scroll { padding: 14px 16px 16px; }

.bottom-layer {
  position: absolute;
  bottom: 18px;
  left: 50%;
  width: min(940px, 96%);
  transform: translateX(-50%);
}
.scene-caption {
  display: block;
  width: fit-content;
  max-width: min(760px, 100%);
  margin: 0 auto 8px;
  padding: 3px 12px;
  overflow: hidden;
  border-radius: 0;
  background: rgba(247, 250, 253, .82);
  color: var(--ink-soft);
  font-size: 12px;
  font-weight: 500;
  line-height: 1.55;
  text-align: center;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.dashboard > .scene-caption {
  position: absolute;
  bottom: 84px;
  left: 50%;
  z-index: 4;
  width: auto;
  max-width: min(760px, calc(100% - 48px));
  margin: 0;
  transform: translateX(-50%);
}
.dock-grid {
  display: grid;
  grid-template-columns: minmax(0, 1fr) auto;
  align-items: center;
  gap: 14px;
  padding: 10px 12px;
  pointer-events: auto;
}
.profile-dock, .action-dock {
  min-width: 0;
  border: 0;
  background: transparent;
}
.profile-row {
  justify-content: flex-start;
  gap: 8px;
}
.profile-row select {
  flex: 1 1 160px;
  width: auto;
  min-width: 100px;
}
.btn {
  display: inline-flex;
  flex: none;
  align-items: center;
  justify-content: center;
  min-height: 36px;
  padding: 0 14px;
  border: 1px solid transparent;
  border-radius: 0;
  font-family: inherit;
  font-size: 12px;
  font-weight: 600;
  line-height: 1.2;
  transition: background-color .16s ease, border-color .16s ease, color .16s ease;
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
  border-color: var(--line-strong);
  background: #fff;
  color: var(--ink);
}
.bottom-layer .btn-secondary:hover:not(:disabled) {
  border-color: #8fb1d0;
  background: #f1f7fc;
  color: var(--accent-strong);
}
.bottom-layer .btn:disabled {
  cursor: not-allowed;
  opacity: .44;
}
.compact-btn {
  min-height: 30px;
  padding: 0 12px;
  font-size: 11.5px;
}
.action-dock {
  display: flex;
  flex-direction: column;
  align-items: stretch;
  justify-self: end;
  gap: 8px;
}
.resume-row {
  gap: 10px;
  padding-bottom: 8px;
  border-bottom: 1px solid var(--line);
}
.resume-copy { min-width: 0; }
.resume-copy .panel-label {
  display: block;
  margin-bottom: 1px;
  color: var(--ink-soft);
  font-size: 10.5px;
  font-weight: 600;
}
.resume-copy span:not(.panel-label) {
  display: block;
  max-width: 220px;
  overflow: hidden;
  color: var(--muted);
  font-size: 10.5px;
  line-height: 1.4;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.resume-row .compact-btn { align-self: center; }
.measure-actions {
  justify-content: flex-end;
  gap: 8px;
}
.error-banner {
  gap: 12px;
  margin-bottom: 8px;
  padding: 9px 12px;
  border-color: #ecc7c3;
  border-left: 3px solid #c0392b;
  background: rgba(253, 246, 245, .96);
  color: var(--danger);
  font-size: 12px;
  line-height: 1.5;
}
.error-banner > span {
  flex: 1 1 auto;
  min-width: 0;
  overflow-wrap: anywhere;
}
.error-banner .text-button {
  flex: none;
  color: var(--danger);
}
.error-banner .text-button:hover:not(:disabled) {
  background: #f8e3e0;
  color: var(--danger);
}
.sr-only { position: absolute; width: 1px; height: 1px; overflow: hidden; clip-path: inset(50%); }

@media (max-width: 860px) {
  .top-layer { margin-left: 14px; margin-right: 174px; }
  .output-panel, .status-panel, .top-layer > .decoder-field { padding-inline: 11px; }
  .output-panel { padding-left: 13px; }
  .top-layer > .upmix-trigger { padding-left: 11px; }
}
@media (prefers-reduced-motion: reduce) {
  .dashboard *, .dashboard *::before, .dashboard *::after {
    transition: none !important;
  }
}
</style>
