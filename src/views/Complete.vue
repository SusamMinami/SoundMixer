<template>
  <div class="complete-page">
    <section class="result-card">
      <div class="header-row">
        <div>
          <span class="eyebrow">{{ isPro ? '校正已生成' : '结果预览' }}</span>
          <h1>{{ isPro ? applied ? '系统校正已启用' : '检查并应用校正' : '免费版测量已完成' }}</h1>
          <p>{{ isPro ? eqStatus?.message || '正在检查系统音频后端' : '升级专业版后可保存并应用当前校正。' }}</p>
        </div>
        <div class="state-pill" :class="{ on: correctionEnabled }">
          {{ correctionEnabled ? '校正开启' : '原始声音' }}
        </div>
      </div>

      <canvas ref="finalCanvas" width="800" height="300"></canvas>
      <div class="legend">
        <span><i class="before"></i>测量</span>
        <span><i class="target"></i>目标</span>
        <span><i class="predicted"></i>预测校正后</span>
      </div>

      <div v-if="calibrationResult && isPro" class="metrics">
        <div><strong>{{ calibrationResult.filters.length }}</strong><span>PEQ 滤波器</span></div>
        <div><strong>{{ calibrationResult.preamp_db.toFixed(1) }} dB</strong><span>安全预衰减</span></div>
        <div><strong>{{ calibrationResult.fir_channels.length ? `${calibrationResult.fir_channels[0].pre_delay_ms.toFixed(0)} ms` : '低延迟' }}</strong><span>附加预延迟</span></div>
      </div>

      <div
        v-if="isPro && eqStatus?.device_apo_enabled !== true"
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
        <button class="btn btn-secondary" @click="back">返回微调</button>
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
          :disabled="busy"
          @click="toggleAB"
        >
          {{ correctionEnabled ? 'A：试听原始声音' : 'B：试听校正声音' }}
        </button>
        <button
          v-else
          class="btn btn-primary"
          :disabled="busy || eqStatus?.device_apo_enabled !== true"
          @click="apply"
        >
          {{ busy ? '正在应用…' : '应用到系统' }}
        </button>
      </div>
      <p v-if="errorMessage" class="error">{{ errorMessage }}</p>
    </section>
  </div>
</template>

<script setup lang="ts">
import { nextTick, onMounted, ref } from 'vue'
import { useRouter } from 'vue-router'
import {
  applyCorrection,
  getEqStatus,
  openApoDeviceSelector,
  setCorrectionEnabled,
  type EqBackendStatus,
} from '../services/backend'
import {
  calibrationResult,
  config,
  correctionEnabled,
} from '../stores/tuning'
import { isPro } from '../stores/account'

const router = useRouter()
const finalCanvas = ref<HTMLCanvasElement | null>(null)
const eqStatus = ref<EqBackendStatus | null>(null)
const applied = ref(false)
const busy = ref(false)
const errorMessage = ref('')

async function apply() {
  busy.value = true
  errorMessage.value = ''
  try {
    await applyCorrection('当前音响', config.outputDeviceId)
    correctionEnabled.value = true
    applied.value = true
    eqStatus.value = await getEqStatus(config.outputDeviceId)
  } catch (error) {
    errorMessage.value = error instanceof Error ? error.message : String(error)
  } finally {
    busy.value = false
  }
}

async function refreshEqStatus() {
  busy.value = true
  errorMessage.value = ''
  try {
    eqStatus.value = await getEqStatus(config.outputDeviceId)
    correctionEnabled.value = eqStatus.value.enabled
      && eqStatus.value.device_apo_enabled === true
    applied.value = eqStatus.value.configured
      && eqStatus.value.device_apo_enabled === true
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

function drawChart() {
  const result = calibrationResult.value
  const canvas = finalCanvas.value
  if (!result || !canvas) return
  const context = canvas.getContext('2d')
  if (!context) return
  context.clearRect(0, 0, canvas.width, canvas.height)
  context.strokeStyle = '#e5e5e7'
  for (let row = 0; row <= 4; row++) {
    const y = 20 + row * (canvas.height - 40) / 4
    context.beginPath()
    context.moveTo(44, y)
    context.lineTo(canvas.width - 12, y)
    context.stroke()
  }
  const mid = result.measured_magnitude_db.filter((_, index) => {
    const frequency = result.frequencies_hz[index]
    return frequency >= 300 && frequency <= 1000
  })
  const reference = mid.reduce((sum, value) => sum + value, 0) / mid.length
  drawLine(result.measured_magnitude_db.map((value) => value - reference), '#d70015', 1.5)
  drawLine(result.target_magnitude_db, '#0066cc', 2)
  drawLine(result.predicted_magnitude_db.map((value) => value - reference), '#248a3d', 2.5)

  function drawLine(values: number[], color: string, width: number) {
    context!.beginPath()
    context!.strokeStyle = color
    context!.lineWidth = width
    result!.frequencies_hz.forEach((frequency, index) => {
      const x = 44 + (Math.log10(frequency) - Math.log10(20))
        / (Math.log10(20000) - Math.log10(20)) * (canvas!.width - 56)
      const y = 20 + (12 - values[index]) / 24 * (canvas!.height - 40)
      if (index === 0) context!.moveTo(x, y)
      else context!.lineTo(x, y)
    })
    context!.stroke()
  }
}

onMounted(async () => {
  if (!isPro.value) {
    await nextTick()
    drawChart()
    return
  }
  try {
    eqStatus.value = await getEqStatus(config.outputDeviceId)
    correctionEnabled.value = eqStatus.value.enabled
      && eqStatus.value.device_apo_enabled === true
    applied.value = eqStatus.value.configured
      && eqStatus.value.device_apo_enabled === true
  } catch (error) {
    errorMessage.value = error instanceof Error ? error.message : String(error)
  }
  await nextTick()
  drawChart()
})

const back = () => router.push('/curve')
</script>

<style scoped>
.complete-page { min-height: 100%; padding: 30px; display: grid; place-items: center; overflow-y: auto; }
.result-card { width: min(860px, 100%); padding: 30px; border: 1px solid #e5e5e7; border-radius: 20px; background: #fff; }
.header-row { display: flex; justify-content: space-between; gap: 20px; align-items: flex-start; margin-bottom: 20px; }
.eyebrow { color: #0066cc; font-size: 12px; font-weight: 600; text-transform: uppercase; letter-spacing: .7px; }
h1 { margin: 8px 0; color: #1d1d1f; font-size: 30px; letter-spacing: -.5px; }
p { color: #6e6e73; }
.state-pill { padding: 8px 13px; border-radius: 999px; background: #f2f2f7; color: #6e6e73; font-size: 13px; white-space: nowrap; }
.state-pill.on { background: #dff7e5; color: #187a31; }
canvas { width: 100%; height: auto; border-radius: 12px; background: #fafafc; }
.legend { display: flex; justify-content: center; gap: 22px; margin: 10px 0 24px; color: #6e6e73; font-size: 12px; }
.legend i { display: inline-block; width: 16px; height: 3px; margin-right: 6px; vertical-align: middle; }
.before { background: #d70015; }.target { background: #0066cc; }.predicted { background: #248a3d; }
.metrics { display: grid; grid-template-columns: repeat(3, 1fr); gap: 10px; }
.metrics div { padding: 16px; border-radius: 12px; background: #f5f5f7; }
.metrics strong, .metrics span { display: block; }
.metrics strong { color: #1d1d1f; font-size: 20px; }
.metrics span { margin-top: 4px; color: #6e6e73; font-size: 12px; }
.apo-warning { display: flex; align-items: center; gap: 9px; margin-top: 16px; padding: 13px; border-radius: 11px; background: #fff7e8; color: #7a5200; }
.apo-warning div { flex: 1; }
.apo-warning strong, .apo-warning span { display: block; }
.apo-warning span { margin-top: 3px; font-size: 12px; line-height: 1.45; }
.apo-warning .btn { padding: 8px 11px; white-space: nowrap; }
.actions { display: flex; justify-content: flex-end; gap: 10px; margin-top: 24px; }
.error { margin-top: 14px; color: #b42318; text-align: right; }
</style>
