<template>
  <div ref="details" class="complete-page">
    <section class="result-card">
      <nav class="detail-links" aria-label="方案详情">
        <button type="button" :disabled="verificationBusy" @click="back">{{ loadedProfileId ? '返回首页' : '返回微调' }}</button>
        <button v-if="isPro && calibrationResult" type="button" @click="jumpTo('.graphic-eq')">均衡器</button>
        <button v-if="calibrationResult" type="button" @click="jumpTo('.chart-section')">频率响应与衰减</button>
        <button v-if="hasMultichannelLayout" type="button" @click="jumpTo('.upmix-settings')">上混</button>
        <button v-if="isPro && calibrationResult" type="button" @click="jumpTo('.profile-save')">保存方案</button>
      </nav>
      <div class="header-row">
        <div>
          <span class="eyebrow">{{ loadedProfileName || (isPro ? '校正已生成' : '结果预览') }}</span>
          <h1>{{ isPro ? applied ? '系统校正已启用' : '检查并应用校正' : '免费版测量已完成' }}</h1>
          <p>{{ isPro ? eqStatus?.message || '正在检查系统音频后端' : '升级专业版后可保存并应用当前校正。' }}</p>
        </div>
        <div class="state-pill" :class="{ on: correctionEnabled }">
          {{ viewingInactiveProfile ? '其他方案已启用' : correctionEnabled ? '校正开启' : '原始声音' }}
        </div>
      </div>

      <section v-if="measurementSummary" class="result-overview">
        <div>
          <span class="eyebrow">校正前概览 · {{ measurementSummary.pointCount }} 个位置</span>
          <strong>本次测量</strong>
          <p>{{ measurementHypothesis }} 改善效果以复测和 A/B 试听为准。</p>
        </div>
        <div class="overview-grid">
          <span><strong>{{ formatSignedDb(measurementSummary.lowDb) }}</strong>20–200 Hz</span>
          <span><strong>{{ formatSignedDb(measurementSummary.midDb) }}</strong>200–2,000 Hz</span>
          <span><strong>{{ formatSignedDb(measurementSummary.highDb) }}</strong>2–8 kHz</span>
          <span><strong>{{ measurementSummary.spatialSpreadDb.toFixed(1) }} dB</strong>位置差异</span>
        </div>
        <div class="overview-decision">
          <span>目标：<strong>{{ selectedTargetName }}</strong></span>
          <span>方法：<strong>{{ methodTitle }}</strong></span>
          <span>{{ expectedTradeoff }}</span>
        </div>
      </section>

      <div v-if="calibrationResult && isPro" class="metrics">
        <div><strong>{{ totalPeqFilters }}</strong><span>逐声道 PEQ 滤波器</span></div>
        <div><strong>{{ calibrationResult.preamp_db.toFixed(1) }} dB</strong><span>安全预衰减</span></div>
        <div><strong>{{ calibrationResult.channel_results.length }}</strong><span>独立校正声道</span></div>
        <div v-if="levelTrimSummary">
          <strong>{{ levelTrimSummary }}</strong>
          <span>较响声道衰减配平</span>
        </div>
        <div v-if="calibrationResult.distance_compensation">
          <strong>{{ maximumDistanceDelay.toFixed(2) }} ms</strong>
          <span>距离对齐最大延迟</span>
        </div>
        <div v-if="baselineResidual !== null">
          <strong>{{ baselineResidual.toFixed(1) }} dB</strong>
          <span>失真 + 噪声残差估计</span>
        </div>
      </div>

      <GraphicEqualizer
        v-if="calibrationResult && isPro"
        v-model="config.customCurve"
        class="content-section"
        :result="calibrationResult"
      />
      <div v-if="calibrationResult && isPro" class="inline-actions">
        <span>可先临时应用试听，再决定是否保存到方案。</span>
        <button
          class="btn btn-primary"
          :disabled="busy || verificationBusy || !systemEqReady"
          @click="apply"
        >
          {{ busy ? '正在应用…' : '应用当前 32 段音色' }}
        </button>
      </div>

      <section v-if="calibrationResult" class="content-section chart-section">
        <div class="content-heading">
          <h2>频率响应与时间衰减</h2>
          <p>复测完成后可切换实测曲线。</p>
        </div>
        <AcousticResultChart
          class="analysis-chart"
          :result="calibrationResult"
          :measurements="chartMeasurements"
          :verification-results="verificationResults"
        />
      </section>

      <section v-if="hasMultichannelLayout" class="content-section upmix-settings">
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
          <section class="upmix-design">
            <strong>预设与距离处理</strong>
            <div>
              <p><strong>音乐：</strong>保持左右声像，环绕承载低相关环境信息。</p>
              <p><strong>电影：</strong>{{ config.deviceType === '5.1' ? '提高同相对白的中置锚定' : '保留前方虚拟中心并适度增强包围感' }}。</p>
              <p><strong>氛围：</strong>增强环境分离与后方能量，弱化甜点位。</p>
              <p>
                2048 点窗口不补偿音箱距离。
                {{
                  calibrationResult?.distance_compensation
                    ? '已校正时钟偏移并写入逐声道距离延迟。'
                    : '本次无距离补偿，各声道延迟一致。'
                }}
              </p>
            </div>
          </section>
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
          </div>
          <div class="upmix-validation">
            <button class="btn btn-secondary" :disabled="previewingUpmix" @click="validateUpmix">
              {{ previewingUpmix ? '正在自检…' : '运行算法自检' }}
            </button>
            <button
              v-if="isPro"
              class="btn btn-primary"
              :disabled="savingProfile || busy || !systemEqReady"
              @click="saveProfile(true)"
            >
              保存并应用上混
            </button>
            <span v-if="upmixPreview">
              {{ upmixPreview.latency_samples }} 样本延迟 · 下混相对误差
              {{ upmixPreview.downmix_error_db.toFixed(1) }} dB
            </span>
          </div>
          <p class="engineering-note">
            {{
              platformCapabilities.platform === 'macos'
                ? 'macOS 使用 Process Tap + AUHAL 多声道实时链。'
                : 'Windows 使用 VST2 多声道实时链。'
            }}
            检测到原生多声道内容时自动旁路；仍需在真实 HDMI / USB 端点验收。
          </p>
        </template>
      </section>

      <section v-if="calibrationResult && isPro" class="content-section profile-save">
        <div>
          <span class="eyebrow">保存方案</span>
          <h2>为这次校准命名</h2>
          <p>保存设备绑定、距离延迟、基础校正、32 段用户音色和上混参数。</p>
        </div>
        <div class="save-row">
          <input
            v-model.trim="profileName"
            maxlength="48"
            placeholder="例如：客厅电视 5.1"
            aria-label="方案名称"
          >
          <button class="btn btn-secondary" :disabled="savingProfile || !profileName" @click="saveProfile()">
            {{ savingProfile ? '正在保存…' : '保存' }}
          </button>
          <button
            class="btn btn-primary"
            :disabled="savingProfile || busy || !profileName || !systemEqReady"
            @click="saveProfile(true)"
          >
            保存并应用
          </button>
        </div>
        <span v-if="profileMessage" class="profile-message">{{ profileMessage }}</span>
      </section>

      <section
        v-if="
          platformCapabilities.supports_post_correction_verification
          && isPro
          && calibrationResult
          && measurementSession
          && hasMatchingMeasurementSession
        "
        class="content-section verification-section"
      >
        <div class="content-heading">
          <h2>校正后真实复测</h2>
        </div>
        <VerificationPanel
          :ready="applied && correctionEnabled"
          @busy="verificationBusy = $event"
        />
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
          class="btn btn-secondary"
          :disabled="busy"
          @click="openSelector"
        >
          打开 Device Selector
        </button>
        <button class="btn btn-secondary" :disabled="busy" @click="refreshEqStatus">
          重新检查
        </button>
      </div>

      <div class="actions">
        <PageBackButton
          :label="loadedProfileId ? '返回首页' : '返回微调'"
          :disabled="verificationBusy"
          @click="back"
        />
        <button
          v-if="!isPro"
          class="btn btn-primary"
          @click="router.push('/account')"
        >
          升级专业版
        </button>
        <button
          v-else-if="applied"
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
          class="btn btn-primary"
          :disabled="busy || verificationBusy || !systemEqReady"
          @click="apply"
        >
          {{ busy ? '正在应用…' : '应用到系统' }}
        </button>
        <span v-else class="platform-limit">
          {{ platformCapabilities.display_name }} 当前可保存方案与查看结果，系统级应用尚未启用
        </span>
      </div>
      <p v-if="errorMessage" class="error" role="alert">{{ errorMessage }}</p>
    </section>
  </div>
</template>

<script setup lang="ts">
import { computed, onMounted, ref } from 'vue'
import { useRouter } from 'vue-router'
import AcousticResultChart from '../components/AcousticResultChart.vue'
import GraphicEqualizer from '../components/GraphicEqualizer.vue'
import PageBackButton from '../components/PageBackButton.vue'
import VerificationPanel from '../components/VerificationPanel.vue'
import { summarizeMeasurements } from '../models/measurementSummary'
import {
  applyCorrection,
  applySavedProfile,
  getEqStatus,
  getOutputDevices,
  openApoDeviceSelector,
  previewUpmix,
  saveCurrentProfile,
  setCorrectionEnabled,
  type EqBackendStatus,
  type UpmixMode,
  type UpmixPreview,
} from '../services/backend'
import {
  activeProfileId,
  activeProfileName,
  calibrationResult,
  config,
  correctionEnabled,
  currentGraphicEqBands,
  currentUpmixConfig,
  loadedProfileId,
  loadedProfileName,
  measurementSession,
  measurementResults,
  verificationResults,
} from '../stores/tuning'
import { isPro } from '../stores/account'
import { platformCapabilities } from '../stores/platform'

const router = useRouter()
const eqStatus = ref<EqBackendStatus | null>(null)
const applied = ref(false)
const busy = ref(false)
const savingProfile = ref(false)
const previewingUpmix = ref(false)
const verificationBusy = ref(false)
const errorMessage = ref('')
const profileMessage = ref('')
const profileName = ref('')
const selectedOutputName = ref('')
const selectedOutputSampleRate = ref(48_000)
const upmixPreview = ref<UpmixPreview | null>(null)
const hasMatchingMeasurementSession = computed(() => (
  !!calibrationResult.value
  && calibrationResult.value.session_id === measurementSession.value?.id
))
const chartMeasurements = computed(() => (
  hasMatchingMeasurementSession.value ? measurementResults.value : []
))
const measurementSummary = computed(() => summarizeMeasurements(chartMeasurements.value))
const baselineResidual = computed(() => {
  const values = calibrationResult.value?.channel_results
    .map((channel) => channel.residual_db)
    .filter((value): value is number => Number.isFinite(value))
    ?? []
  return values.length
    ? values.reduce((sum, value) => sum + value, 0) / values.length
    : null
})
const selectedTargetName = computed(() => ({
  harman: 'Harman 风格房间目标',
  bk: 'B&K 风格中性目标',
  flat: 'Flat 平直参考',
}[config.targetCurve]))
const methodTitle = computed(() => (
  config.useMixedPhase && config.listeningMode !== 'whole-room' ? '混合相位 FIR' : '低延迟 PEQ'
))
const expectedTradeoff = computed(() => ({
  harman: '预期：更温暖、更有低频量感',
  bk: '预期：更克制、更接近中性',
  flat: '预期：音色变化最少',
}[config.targetCurve]))
const measurementHypothesis = computed(() => {
  const summary = measurementSummary.value
  if (!summary) return '没有足够的频响数据生成测量提示。'
  const findings: string[] = []
  if (summary.lowDb >= 4) findings.push('低频偏高，可能有轰鸣或掩蔽')
  if (summary.lowDb <= -4) findings.push('低频偏低，可能显得单薄')
  if (summary.highDb >= 4) findings.push('高频偏高，可能偏亮')
  if (summary.highDb <= -4) findings.push('高频偏低，可能偏暗')
  if (summary.spatialSpreadDb >= 6) findings.push('不同位置差异较大')
  return findings.length ? `${findings.join('；')}。` : '三个频段和位置差异没有明显偏移。'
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
const totalPeqFilters = computed(() => (
  calibrationResult.value?.peq_channels.reduce(
    (total, filters) => total + filters.length,
    0,
  ) ?? 0
))
const maximumDistanceDelay = computed(() => Math.max(
  0,
  ...(calibrationResult.value?.delay_channels_ms ?? []),
))
const levelTrimSummary = computed(() => (
  (calibrationResult.value?.level_trim_channels_db ?? [])
    .map((trim, index) => {
      if (trim >= -0.05) return null
      const channel = calibrationResult.value?.channel_results[index]
      return `${channel?.label ?? `声道 ${index + 1}`} ${trim.toFixed(1)} dB`
    })
    .filter((value): value is string => !!value)
    .join(' / ')
))
const viewingInactiveProfile = computed(() => (
  !!loadedProfileId.value
  && !!activeProfileId.value
  && loadedProfileId.value !== activeProfileId.value
  && correctionEnabled.value
))
const systemEqReady = computed(() => {
  if (!platformCapabilities.supports_system_eq_apply || !eqStatus.value?.installed) return false
  return eqStatus.value.backend === 'equalizer-apo'
    ? eqStatus.value.device_apo_enabled === true
    : true
})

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
      profileName.value || '当前音响',
      config.outputDeviceId,
      effectiveUpmixConfig(),
      currentGraphicEqBands(),
    )
    correctionEnabled.value = true
    applied.value = true
    eqStatus.value = await getEqStatus(config.outputDeviceId)
  } catch (error) {
    errorMessage.value = error instanceof Error ? error.message : String(error)
  } finally {
    busy.value = false
  }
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
    errorMessage.value = error instanceof Error ? error.message : String(error)
  } finally {
    previewingUpmix.value = false
  }
}

async function saveProfile(activate = false) {
  if (!calibrationResult.value || !config.outputDeviceId || !profileName.value) return
  savingProfile.value = true
  profileMessage.value = ''
  errorMessage.value = ''
  try {
    const profile = await saveCurrentProfile({
      name: profileName.value,
      output_device_id: config.outputDeviceId,
      output_device_name: selectedOutputName.value || config.outputDeviceId,
      device_type: config.deviceType || 'unknown',
      upmix_config: effectiveUpmixConfig(),
      user_eq: currentGraphicEqBands(),
      mark_active: activate || (applied.value && !viewingInactiveProfile.value),
    })
    loadedProfileId.value = profile.id
    loadedProfileName.value = profile.name
    profileMessage.value = `已保存“${profile.name}”`
    if (activate) {
      await applySavedProfile(profile.id)
      correctionEnabled.value = true
      applied.value = true
      profileMessage.value = `已保存并启用“${profile.name}”`
    }
    if (activate || applied.value) {
      activeProfileId.value = profile.id
      activeProfileName.value = profile.name
    }
  } catch (error) {
    errorMessage.value = error instanceof Error ? error.message : String(error)
  } finally {
    savingProfile.value = false
  }
}

async function refreshEqStatus() {
  busy.value = true
  errorMessage.value = ''
  try {
    eqStatus.value = await getEqStatus(config.outputDeviceId)
    correctionEnabled.value = eqStatus.value.enabled && systemEqReady.value
    applied.value = eqStatus.value.configured && systemEqReady.value
      && (!loadedProfileId.value || loadedProfileId.value === activeProfileId.value)
  } catch (error) {
    errorMessage.value = error instanceof Error ? error.message : String(error)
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
    errorMessage.value = error instanceof Error ? error.message : String(error)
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
    errorMessage.value = error instanceof Error ? error.message : String(error)
  } finally {
    busy.value = false
  }
}

onMounted(async () => {
  profileName.value = loadedProfileName.value || (
    config.listeningMode === 'whole-room' ? '全屋背景音乐' : '主听音位'
  )
  try {
    const devices = await getOutputDevices()
    const selectedDevice = devices.find(
      (device) => device.id === config.outputDeviceId,
    )
    selectedOutputName.value = selectedDevice?.name ?? ''
    selectedOutputSampleRate.value = selectedDevice?.sample_rate ?? 48_000
  } catch {
    selectedOutputName.value = ''
  }
  if (!isPro.value) return
  try {
    eqStatus.value = await getEqStatus(config.outputDeviceId)
    correctionEnabled.value = eqStatus.value.enabled && systemEqReady.value
    applied.value = eqStatus.value.configured && systemEqReady.value
      && (!loadedProfileId.value || loadedProfileId.value === activeProfileId.value)
  } catch (error) {
    errorMessage.value = error instanceof Error ? error.message : String(error)
  }
})

const details = ref<HTMLElement | null>(null)
function jumpTo(selector: string) {
  details.value?.querySelector(selector)?.scrollIntoView({ block: 'start' })
}
const back = () => router.push(loadedProfileId.value ? '/' : '/curve')
const formatSignedDb = (value: number) => `${value > 0 ? '+' : ''}${value.toFixed(1)} dB`
</script>

<style scoped>
.complete-page { width: 100%; height: 100%; padding: 30px; display: grid; grid-template-columns: minmax(0, 1fr); place-items: stretch center; overflow: hidden; }
.result-card { min-height: 0; min-width: 0; overflow-y: auto; width: min(980px, 100%); padding: 0 18px 18px; scroll-padding-top: 60px; border: 1px solid #e5e5e7; border-radius: 20px; background: #fff; }
.detail-links { position: sticky; top: 0; z-index: 5; background: white; display: flex; gap: 10px; padding: 12px 0; border-bottom: 1px solid #dce7ec; margin-bottom: 14px; }
.detail-links button { padding: 6px 10px; border: 0; border-radius: 8px; color: #135a76; background: #eaf3f7; font-size: 13px; }
.detail-links button:first-child { margin-right: auto; }
.header-row { display: flex; justify-content: space-between; gap: 20px; align-items: flex-start; margin-bottom: 20px; }
.eyebrow { color: #0066cc; font-size: 12px; font-weight: 600; text-transform: uppercase; letter-spacing: .7px; }
h1 { margin: 8px 0; color: #1d1d1f; font-size: 22px; letter-spacing: -.5px; }
p { color: #6e6e73; }
.state-pill { padding: 8px 13px; border-radius: 999px; background: #f2f2f7; color: #6e6e73; font-size: 13px; white-space: nowrap; }
.state-pill.on { background: #dff7e5; color: #187a31; }
.result-overview { display: grid; grid-template-columns: minmax(0, 1fr) minmax(360px, 1.2fr); gap: 14px; padding: 13px; border: 1px solid #d8d8dc; border-radius: 12px; background: #fafafc; }
.result-overview > div:first-child { min-width: 0; }
.result-overview > div:first-child > strong { display: block; margin-top: 5px; color: #1d1d1f; font-size: 14px; }
.result-overview p { margin: 4px 0 0; font-size: 10px; line-height: 1.45; }
.overview-grid { display: grid; grid-template-columns: repeat(4, 1fr); gap: 6px; }
.overview-grid span { padding: 8px; border-radius: 8px; background: #fff; color: #6e6e73; font-size: 9px; }
.overview-grid strong { display: block; margin-bottom: 2px; color: #1d1d1f; font-size: 13px; font-variant-numeric: tabular-nums; }
.overview-decision { grid-column: 1 / -1; display: flex; flex-wrap: wrap; gap: 7px 16px; color: #6e6e73; font-size: 10px; }
.overview-decision strong { color: #1d1d1f; }
.content-section { margin-top: 16px; }
.chart-section, .upmix-settings, .profile-save, .verification-section { padding: 18px; border: 1px solid #d8d8dc; border-radius: 14px; background: #fafcfd; }
.content-heading { margin-bottom: 12px; }
.content-heading h2 { margin: 5px 0 3px; color: #1d1d1f; font-size: 19px; }
.content-heading p { margin: 0; font-size: 11px; }
.analysis-chart { margin: 0; }
.metrics { display: grid; grid-template-columns: repeat(auto-fit, minmax(160px, 1fr)); gap: 10px; margin-top: 16px; }
.metrics div { padding: 16px; border-radius: 12px; background: #f5f5f7; }
.metrics strong, .metrics span { display: block; }
.metrics strong { color: #1d1d1f; font-size: 20px; }
.metrics span { margin-top: 4px; color: #6e6e73; font-size: 12px; }
.apo-warning { display: flex; align-items: center; gap: 9px; margin-top: 16px; padding: 13px; border-radius: 11px; background: #fff7e8; color: #7a5200; }
.apo-warning div { flex: 1; }
.apo-warning strong, .apo-warning span { display: block; }
.apo-warning span { margin-top: 3px; font-size: 12px; line-height: 1.45; }
.apo-warning .btn { padding: 8px 11px; white-space: nowrap; }
.section-header { display: flex; align-items: flex-start; justify-content: space-between; gap: 20px; }
.section-header h2, .profile-save h2 { margin: 5px 0 3px; font-size: 18px; }
.section-header p, .profile-save p { margin: 0; font-size: 11px; line-height: 1.45; }
.switch-row { display: flex; align-items: center; gap: 7px; color: #515154; font-size: 11px; white-space: nowrap; }
.upmix-modes { display: grid; grid-template-columns: repeat(3, 1fr); gap: 7px; margin-top: 14px; }
.upmix-modes button { padding: 10px; border: 1px solid #d2d2d7; border-radius: 9px; background: #fff; text-align: left; cursor: pointer; }
.upmix-modes button.active { border-color: #0066cc; background: #f2f8ff; }
.upmix-modes strong, .upmix-modes span { display: block; }
.upmix-modes strong { color: #1d1d1f; font-size: 12px; }
.upmix-modes span { margin-top: 3px; color: #6e6e73; font-size: 9px; line-height: 1.4; }
.upmix-design { margin-top: 10px; padding: 10px 0; border-top: 1px solid #e5e5e7; border-bottom: 1px solid #e5e5e7; }
.upmix-design > strong { display: block; margin-bottom: 7px; color: #31596b; font-size: 10px; }
.upmix-design div { display: grid; gap: 6px; }
.upmix-design p { margin: 0; font-size: 9px; line-height: 1.45; }
.upmix-design strong { color: #1d1d1f; }
.upmix-unavailable { display: grid; gap: 4px; margin-top: 14px; padding: 13px; border-radius: 10px; background: #eef6f8; color: #31596b; }
.upmix-unavailable strong { font-size: 12px; }
.upmix-unavailable span { font-size: 10px; line-height: 1.5; }
.upmix-controls { display: grid; grid-template-columns: repeat(3, 1fr); gap: 12px; margin-top: 14px; }
.upmix-controls label > span { display: flex; justify-content: space-between; color: #6e6e73; font-size: 10px; }
.upmix-controls input[type="range"] { width: 100%; margin-top: 8px; }
.upmix-controls .lfe-option { grid-column: 1 / -1; display: flex; align-items: center; gap: 8px; }
.upmix-validation { display: flex; align-items: center; gap: 12px; margin-top: 12px; color: #187a31; font-size: 10px; }
.upmix-validation .btn { padding: 7px 10px; min-height: 34px; }
.engineering-note { margin: 10px 0 0; padding-top: 10px; border-top: 1px solid #e5e5e7; font-size: 10px; line-height: 1.45; }
.profile-save { display: grid; grid-template-columns: minmax(0, 1fr) minmax(390px, .9fr); gap: 16px; align-items: end; }
.save-row { display: grid; grid-template-columns: 1fr auto auto; gap: 7px; }
.save-row input { min-width: 0; padding: 9px 10px; border: 1px solid #d2d2d7; border-radius: 8px; }
.profile-message { grid-column: 1 / -1; color: #187a31; font-size: 11px; }
.verification-section :deep(.verification-panel) { margin-top: 0; }
.inline-actions { display: flex; align-items: center; justify-content: flex-end; gap: 14px; margin-top: 10px; }
.inline-actions span { color: #6e6e73; font-size: 10px; }
.actions { display: flex; justify-content: space-between; gap: 10px; margin-top: 24px; }
.platform-limit { align-self: center; max-width: 360px; color: #6e6e73; font-size: 11px; text-align: right; }
.error { margin-top: 14px; color: #b42318; text-align: right; }
@media (max-width: 950px) {
  .result-overview, .upmix-modes, .upmix-controls, .profile-save { grid-template-columns: 1fr; }
  .save-row { grid-template-columns: 1fr; }
  .overview-grid { grid-template-columns: repeat(2, 1fr); }
  .inline-actions { align-items: stretch; flex-direction: column; }
}
</style>
