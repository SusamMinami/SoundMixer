<template>
  <div class="dashboard">
    <header class="topbar">
      <div>
        <span class="brand-mark" aria-hidden="true">
          <i></i><i></i><i></i><i></i>
        </span>
        <div>
          <strong>调音专家</strong>
          <span>SoundMixer Control</span>
        </div>
      </div>
    </header>

    <main>
      <div class="home-grid">
        <div class="left-column">
          <section class="control-hero">
            <div class="hero-heading">
              <div>
                <span class="eyebrow">DAILY TUNING</span>
                <h1>输出与调音</h1>
                <p>切换输出和校正方案；上混在右侧独立控制。</p>
              </div>
              <div
                class="system-state"
                :class="{ active: correctionEnabled, unavailable: !eqStatus?.installed }"
              >
                <span class="state-dot"></span>
                <div>
                  <strong>{{ systemStateTitle }}</strong>
                  <small>{{ activeProfileForOutput?.name || '没有活动方案' }}</small>
                </div>
              </div>
            </div>

            <div class="control-grid">
              <label>
                <span>输出设备</span>
                <select
                  v-model="selectedOutputId"
                  :disabled="dashboardBusy || upmixSessionActive || !outputs.length"
                >
                  <option v-if="!outputs.length" value="">没有检测到输出设备</option>
                  <option v-for="output in outputs" :key="output.id" :value="output.id">
                    {{ output.name }} · {{ output.channels }} 声道
                  </option>
                </select>
                <small v-if="selectedOutput">
                  {{ formatSampleRate(selectedOutput.sample_rate) }}
                  <template v-if="selectedOutput.is_default"> · 系统默认</template>
                </small>
              </label>

              <label>
                <span>房间校正方案</span>
                <select
                  v-model="selectedProfileId"
                  :disabled="dashboardBusy || upmixSessionActive || !profilesForOutput.length"
                >
                  <option v-if="!profilesForOutput.length" value="">此输出还没有方案</option>
                  <option
                    v-for="profile in profilesForOutput"
                    :key="profile.id"
                    :value="profile.id"
                  >
                    {{ profile.name }}{{ profile.active ? ' · 当前' : '' }}
                  </option>
                </select>
                <small v-if="selectedProfile">
                  {{ selectedProfile.channel_count }} 声道 ·
                  {{ selectedProfile.listening_mode === 'whole-room' ? '全屋覆盖' : '固定听音位' }}
                </small>
              </label>

              <div class="quick-actions">
                <button
                  class="btn btn-primary"
                  :disabled="!selectedProfileId || !!profileBusy || !isPro || upmixSessionActive"
                  @click="activateProfile(selectedProfileId)"
                >
                  {{ profileBusy ? '正在切换…' : '应用方案' }}
                </button>
                <button
                  class="btn btn-secondary"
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
            </div>

            <div class="status-strip">
              <span>
                <small>系统状态</small>
                <strong>{{ eqStatus?.configured ? '已配置' : '未应用' }}</strong>
              </span>
              <span>
                <small>用户音色</small>
                <strong>{{ activeProfileForOutput?.user_eq_enabled ? '32 段已调整' : '自动校正' }}</strong>
              </span>
              <span>
                <small>上混</small>
                <strong>{{ upmixStatus }}</strong>
              </span>
            </div>
          </section>

          <section class="panel feature-card measurement-entry">
            <div class="feature-icon measurement-icon" aria-hidden="true">
              <svg viewBox="0 0 24 24">
                <path d="M3 12h3l2.2-6 3.3 12 2.5-8 2 4h5" />
              </svg>
            </div>
            <div class="feature-copy">
            <span class="eyebrow">MEASUREMENT LAB</span>
            <h2>音响测量与校准</h2>
            <p>完成声道核对、环境底噪、距离、低音炮与多点扫频，生成针对当前输出的校正方案。</p>
            <div v-if="hasResumableMeasurement" class="recovery">
              <strong>检测到未完成测量</strong>
              <span>
                已恢复 {{ recoveredRecordCount }} 条记录
                <template v-if="failedMeasurements.length">
                  · {{ failedMeasurements.length }} 条待重测
                </template>
              </span>
              <small v-if="measurementRecoveryUpdatedAt">
                {{ formatDate(measurementRecoveryUpdatedAt) }}
              </small>
            </div>
            <div class="measurement-actions">
              <button
                v-if="hasResumableMeasurement"
                class="btn btn-primary"
                @click="resumeMeasurement"
              >
                继续上次测量
              </button>
              <button
                v-if="platformCapabilities.platform === 'macos' && selectedOutput"
                class="btn btn-secondary"
                :disabled="upmixSessionActive || dashboardBusy"
                @click="router.push({ path: '/connect', query: { hdmi: selectedOutput.id } })"
              >HDMI 5.0 手机扫频</button>
              <button class="btn btn-secondary" @click="startMeasurement">
                新建测量
              </button>
            </div>
            </div>
          </section>
        </div>

        <div class="right-column">
          <UpmixControlPanel ref="upmixPanel"
            :selected-output="selectedOutput"
            :outputs="outputs"
            :profiles="profiles"
            :preferred-profile-id="selectedProfileId"
            :pro-enabled="isPro"
            @changed="handleUpmixChanged"
            @edit-profile="openProfile"
            @status-change="upmixRuntimeStatus = $event"
            @active-change="upmixSessionActive = $event"
          />
        </div>
      </div>

      <p v-if="dashboardError" class="error" role="alert">{{ dashboardError }}</p>
    </main>
  </div>
</template>

<script setup lang="ts">
import { useLocalControl } from '../services/localControl'
import { computed, nextTick, onMounted, onUnmounted, ref, watch } from 'vue'
import { useRouter } from 'vue-router'
import UpmixControlPanel from '../components/UpmixControlPanel.vue'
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
import {
  activeProfileId,
  activeProfileName,
  calibrationResult,
  config,
  correctionEnabled,
  distanceCompensation,
  failedMeasurements,
  hasResumableMeasurement,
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
const upmixRuntimeStatus = ref('')
const upmixSessionActive = ref(false)

const selectedOutput = computed(() => outputs.value.find(
  (output) => output.id === selectedOutputId.value,
) ?? null)
const profilesForOutput = computed(() => profiles.value.filter(
  (profile) => profile.output_device_id === selectedOutputId.value,
))
const selectedProfile = computed(() => profilesForOutput.value.find(
  (profile) => profile.id === selectedProfileId.value,
) ?? null)
const activeProfileForOutput = computed(() => profilesForOutput.value.find(
  (profile) => profile.active,
) ?? null)
const recoveredRecordCount = computed(
  () => Object.keys(measurementRecordResults.value).length,
)
const systemStateTitle = computed(() => {
  if (!eqStatus.value?.installed) return '系统校正不可用'
  if (!eqStatus.value.configured) return '等待应用方案'
  return correctionEnabled.value ? '系统校正工作中' : '系统校正已旁路'
})
const upmixStatus = computed(() => {
  if (upmixRuntimeStatus.value) return upmixRuntimeStatus.value
  if (!platformCapabilities.supports_system_upmix) return `${platformCapabilities.display_name} 暂不支持`
  if (!selectedProfile.value || selectedProfile.value.channel_count < 4) return '纯上混可用'
  return selectedProfile.value.upmix_config
    ? formatUpmixMode(selectedProfile.value.upmix_config.mode)
    : '可配置'
})

async function handleUpmixChanged() {
  await refreshEqStatus()
}

async function refreshDashboard() {
  dashboardBusy.value = true
  dashboardError.value = ''
  try {
    const nextOutputs = await getOutputDevices()
    const nextProfiles = hasMeasurementAccess.value
      ? await listSavedProfiles()
      : []
    outputs.value = nextOutputs
    profiles.value = nextProfiles
    const active = nextProfiles.find((profile) => profile.active)
    // Refocusing the window after a CLI request must not switch an explicitly
    // selected HDMI output back to the last saved stereo profile.
    const preferredOutput = (
      nextOutputs.find(output => output.id === selectedOutputId.value)?.id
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
    dashboardError.value = error instanceof Error ? error.message : String(error)
  } finally {
    dashboardBusy.value = false
  }
}

function selectDefaultProfile() {
  const options = profilesForOutput.value
  if (options.some((profile) => profile.id === selectedProfileId.value)) return
  selectedProfileId.value = (
    options.find((profile) => profile.active)
    ?? options[0]
  )?.id ?? ''
}

async function refreshEqStatus() {
  if (!selectedOutputId.value) {
    eqStatus.value = null
    correctionEnabled.value = false
    return
  }
  eqStatus.value = await getEqStatus(selectedOutputId.value)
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
  try {
    restoreProfileState(await loadSavedProfile(id), false)
    await router.push('/complete')
  } catch (error) {
    dashboardError.value = error instanceof Error ? error.message : String(error)
  } finally {
    profileBusy.value = ''
  }
}

async function activateProfile(id: string) {
  if (!id || !platformCapabilities.supports_system_eq_apply) return
  profileBusy.value = id
  dashboardError.value = ''
  try {
    await applySavedProfile(id)
    const profile = await loadSavedProfile(id)
    restoreProfileState(profile, true)
    selectedOutputId.value = profile.output_device_id
    selectedProfileId.value = profile.id
    correctionEnabled.value = true
    await refreshDashboard()
  } catch (error) {
    dashboardError.value = error instanceof Error ? error.message : String(error)
  } finally {
    profileBusy.value = ''
  }
}

async function toggleCorrection() {
  dashboardBusy.value = true
  dashboardError.value = ''
  try {
    const next = !correctionEnabled.value
    await setCorrectionEnabled(next)
    correctionEnabled.value = next
    await refreshEqStatus()
  } catch (error) {
    dashboardError.value = error instanceof Error ? error.message : String(error)
  } finally {
    dashboardBusy.value = false
  }
}

watch(selectedOutputId, async () => {
  config.outputDeviceId = selectedOutputId.value || null
  selectDefaultProfile()
  try {
    await refreshEqStatus()
  } catch (error) {
    dashboardError.value = error instanceof Error ? error.message : String(error)
  }
})

const startMeasurement = () => router.push('/device')
const resumeMeasurement = () => router.push({ path: '/connect', query: { resume: '1' } })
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

const upmixPanel = ref<InstanceType<typeof UpmixControlPanel> | null>(null)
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
.dashboard { width: 100%; height: 100%; overflow-y: auto; background: #eef7f9; color: #153d4c; }
.topbar { position: sticky; z-index: 5; top: 0; display: flex; align-items: center; justify-content: space-between; padding: 10px 20px; border-bottom: 1px solid #d5e3e7; background: rgba(248, 253, 254, .94); backdrop-filter: blur(18px); }
.topbar > div { display: flex; align-items: center; gap: 10px; }
.topbar strong, .topbar span { display: block; }
.topbar strong { font-size: 14px; }
.topbar span:not(.brand-mark) { margin-top: 1px; color: #668089; font-size: 9px; }
.brand-mark { display: flex; height: 24px; align-items: center; gap: 2px; padding: 0 7px; border-radius: 7px; background: #0c6075; }
.brand-mark i { width: 2px; border-radius: 2px; background: #e9fdff; }
.brand-mark i:nth-child(1) { height: 7px; }
.brand-mark i:nth-child(2) { height: 15px; }
.brand-mark i:nth-child(3) { height: 10px; }
.brand-mark i:nth-child(4) { height: 18px; }
main { width: min(1180px, 100%); margin: 0 auto; padding: 12px 20px 20px; }
.home-grid { display: grid; grid-template-columns: minmax(270px, .82fr) minmax(350px, 1.18fr); gap: 12px; align-items: start; }
.left-column { display: grid; min-width: 0; gap: 12px; }
.right-column { min-width: 0; }
.right-column > :deep(*) { min-height: 100%; }
.control-hero { padding: 14px; border: 1px solid #c9dde2; border-radius: 16px; background: #fff; box-shadow: 0 12px 32px rgba(21, 61, 76, .07); }
.hero-heading { display: flex; align-items: flex-start; justify-content: space-between; gap: 14px; }
.eyebrow { color: #0784a3; font-size: 10px; font-weight: 750; letter-spacing: .8px; }
h1 { margin: 4px 0 3px; color: #123946; font-size: 20px; letter-spacing: -.5px; }
h2 { margin: 5px 0 3px; color: #153d4c; font-size: 18px; }
p { margin: 0; color: #5c737b; font-size: 11px; line-height: 1.55; }
.system-state { display: flex; min-width: 142px; align-items: center; gap: 8px; padding: 9px 10px; border-radius: 10px; background: #f3f6f7; color: #65777e; }
.system-state.active { background: #e9f9ed; color: #176c32; }
.system-state.unavailable { background: #fff6e8; color: #805d14; }
.state-dot { width: 8px; height: 8px; border-radius: 50%; background: currentColor; box-shadow: 0 0 0 3px rgba(100, 116, 139, .12); }
.system-state strong, .system-state small { display: block; }
.system-state strong { font-size: 10px; }
.system-state small { margin-top: 2px; opacity: .8; font-size: 9px; }
.control-grid { display: grid; grid-template-columns: 1fr 1fr; gap: 8px; margin-top: 12px; }
.control-grid label { min-width: 0; }
.control-grid label > span, .control-grid label > small { display: block; }
.control-grid label > span { margin-bottom: 6px; color: #45606a; font-size: 10px; font-weight: 650; }
.control-grid label > small { margin-top: 5px; color: #7a8e95; font-size: 9px; }
select { width: 100%; min-height: 40px; padding: 8px 10px; border: 1px solid #cbdadd; border-radius: 9px; background: #fafdfe; color: #173f4d; font: inherit; font-size: 11px; }
.quick-actions { display: grid; grid-column: 1 / -1; grid-template-columns: 1fr 1fr; gap: 7px; }
.status-strip { display: grid; grid-template-columns: repeat(3, 1fr); gap: 1px; margin-top: 10px; overflow: hidden; border: 1px solid #d8e5e8; border-radius: 9px; background: #d8e5e8; }
.status-strip span { padding: 6px 8px; background: #f7fbfc; }
.status-strip small, .status-strip strong { display: block; }
.status-strip small { color: #7a8f96; font-size: 8px; }
.status-strip strong { margin-top: 3px; color: #244c59; font-size: 10px; }
.panel { padding: 14px; border: 1px solid #cddfe3; border-radius: 15px; background: rgba(255, 255, 255, .93); }
.feature-card { display: grid; grid-template-columns: 40px minmax(0, 1fr); gap: 11px; align-content: start; overflow: hidden; box-shadow: 0 12px 30px rgba(21, 61, 76, .06); }
.feature-copy { min-width: 0; }
.feature-icon { display: grid; width: 40px; height: 40px; place-items: center; border-radius: 12px; }
.feature-icon svg { width: 23px; height: 23px; fill: none; stroke: currentColor; stroke-width: 1.8; stroke-linecap: round; stroke-linejoin: round; }
.measurement-entry { border-color: #9ed8cc; background: linear-gradient(145deg, rgba(239, 253, 249, .98), rgba(255, 255, 255, .96)); }
.measurement-entry .eyebrow { color: #087963; }
.measurement-icon { background: #d7f4eb; color: #087963; box-shadow: inset 0 0 0 1px rgba(8, 121, 99, .09); }
.feature-copy > p { margin-top: 6px; }
.recovery { display: grid; gap: 3px; margin-top: 12px; padding: 10px; border-radius: 9px; background: #edf8f0; color: #356646; }
.recovery strong { font-size: 10px; }
.recovery span, .recovery small { font-size: 8px; }
.measurement-actions { display: grid; grid-template-columns: 1fr 1fr; gap: 7px; margin-top: 11px; }
.measurement-actions .btn:only-child { grid-column: 1 / -1; }
.btn { min-height: 38px; border: 0; border-radius: 9px; padding: 8px 13px; cursor: pointer; font: inherit; font-size: 10px; font-weight: 650; transition: background-color .18s ease, color .18s ease; }
.btn:disabled { cursor: not-allowed; opacity: .45; }
.btn-primary { background: #0891b2; color: #fff; }
.btn-primary:hover:not(:disabled) { background: #087c98; }
.btn-secondary { border: 1px solid #bfd2d7; background: #fff; color: #315c69; }
.btn-secondary:hover:not(:disabled) { background: #f0f8fa; }
.error { margin: 14px 2px 0; color: #b42318; font-size: 11px; }
@media (max-width: 660px) {
  .home-grid { grid-template-columns: 1fr; }
}
@media (max-width: 560px) {
  .topbar { padding: 12px 16px; }
  main { padding: 16px; }
  .hero-heading { flex-direction: column; }
  .system-state { width: 100%; }
  .control-grid { grid-template-columns: 1fr; }
  .quick-actions { grid-column: auto; }
  .status-strip { grid-template-columns: 1fr; }
  .feature-card { grid-template-columns: 40px minmax(0, 1fr); gap: 12px; padding: 15px; }
  .feature-icon { width: 40px; height: 40px; border-radius: 12px; }
  .feature-icon svg { width: 22px; height: 22px; }
  .measurement-actions { grid-template-columns: 1fr; }
}
@media (prefers-reduced-motion: reduce) {
  .btn { transition: none; }
}
</style>
