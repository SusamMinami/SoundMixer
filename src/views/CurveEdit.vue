<template>
  <WizardLayout
    title="目标曲线"
    :current-step="curveStep(config.deviceType, config.listeningMode)"
    :total-steps="wizardTotalSteps(config.deviceType, config.listeningMode)"
    :can-proceed="!generating"
    :next-text="generating ? '正在生成…' : isPro ? '生成校正' : '生成结果预览'"
    @next="next"
    @back="back"
  >
    <div class="curve-page">
      <div class="presets">
        <button
          v-for="preset in presets"
          :key="preset.id"
          :class="{ active: config.targetCurve === preset.id }"
          @click="selectPreset(preset.id)"
        >
          <strong>{{ preset.name }}</strong>
          <span>{{ preset.desc }}</span>
        </button>
      </div>

      <section class="panel">
        <canvas ref="curveCanvas" width="760" height="300"></canvas>
        <div class="legend">
          <span><i class="measured"></i>{{ wholeRoom ? '全屋空间平均' : '五点平均' }}</span>
          <span><i class="target"></i>目标曲线</span>
        </div>

        <div class="controls">
          <label>
            <span>低频偏好 <strong>{{ formatDb(config.bassAdjust) }}</strong></span>
            <input v-model.number="config.bassAdjust" type="range" min="-3" max="3" step="0.5">
          </label>
          <label>
            <span>高频偏好 <strong>{{ formatDb(config.trebleAdjust) }}</strong></span>
            <input v-model.number="config.trebleAdjust" type="range" min="-3" max="3" step="0.5">
          </label>
        </div>

        <div class="mode-row">
          <button
            :class="{ active: config.useMixedPhase, locked: !isPro || wholeRoom }"
            @click="selectMixedPhase"
          >
            <strong>混合相位 FIR</strong>
            <span>{{ wholeRoom ? '全屋移动测量没有固定相位参考' : isPro ? '幅度与群延迟校正，约 15 ms 预延迟' : '专业版功能' }}</span>
          </button>
          <button :class="{ active: !config.useMixedPhase }" @click="config.useMixedPhase = false">
            <strong>低延迟 PEQ</strong>
            <span>只校正幅度，适合游戏与实时监听</span>
          </button>
        </div>
        <p v-if="!isPro || wholeRoom" class="plan-note">
          {{ wholeRoom ? '全屋背景音乐模式只使用空间平均 PEQ，避免对随位置变化的相位进行过度校正。' : '免费版使用低延迟 PEQ 生成结果预览，不保存或应用配置。' }}
        </p>
        <p v-if="errorMessage" class="error">{{ errorMessage }}</p>
      </section>
    </div>
  </WizardLayout>
</template>

<script setup lang="ts">
import { computed, nextTick, onMounted, ref, watch } from 'vue'
import { useRouter } from 'vue-router'
import WizardLayout from '../components/WizardLayout.vue'
import { curveStep, wizardTotalSteps } from '../models/workflow'
import { generateCorrection } from '../services/backend'
import { isPro } from '../stores/account'
import {
  calibrationResult,
  config,
  measurementResults,
  type TargetCurve,
} from '../stores/tuning'

const router = useRouter()
const curveCanvas = ref<HTMLCanvasElement | null>(null)
const generating = ref(false)
const errorMessage = ref('')
const wholeRoom = computed(() => config.listeningMode === 'whole-room')

const presets: Array<{ id: TargetCurve; name: string; desc: string }> = [
  { id: 'harman', name: '室内自然', desc: '温和低频架与高频滚降' },
  { id: 'bk', name: '近场中性', desc: '低频克制，高频柔和' },
  { id: 'flat', name: '参考平直', desc: '适合监听与进一步制作' },
]

function selectMixedPhase() {
  if (!isPro.value || wholeRoom.value) {
    config.useMixedPhase = false
    return
  }
  config.useMixedPhase = true
}

function selectPreset(preset: TargetCurve) {
  config.targetCurve = preset
  config.bassAdjust = 0
  config.trebleAdjust = 0
}

async function next() {
  generating.value = true
  errorMessage.value = ''
  try {
    calibrationResult.value = await generateCorrection({
      target_curve: config.targetCurve,
      bass_adjust_db: config.bassAdjust,
      treble_adjust_db: config.trebleAdjust,
      use_mixed_phase: config.useMixedPhase,
      fir_length_ms: 120,
    })
    router.push('/complete')
  } catch (error) {
    errorMessage.value = error instanceof Error ? error.message : String(error)
  } finally {
    generating.value = false
  }
}

function drawCurve() {
  const canvas = curveCanvas.value
  const first = measurementResults.value[0]
  if (!canvas || !first) return
  const context = canvas.getContext('2d')
  if (!context) return
  const width = canvas.width
  const height = canvas.height
  context.clearRect(0, 0, width, height)
  context.strokeStyle = '#e5e5e7'
  context.fillStyle = '#8e8e93'
  context.font = '12px -apple-system'
  for (let db = -12; db <= 12; db += 6) {
    const y = yForDb(db, height)
    context.beginPath()
    context.moveTo(46, y)
    context.lineTo(width - 12, y)
    context.stroke()
    context.fillText(`${db > 0 ? '+' : ''}${db}`, 10, y + 4)
  }

  const average = first.magnitude_db.map((_, index) => {
    const linear = measurementResults.value.reduce(
      (sum, result) => sum + 10 ** (result.magnitude_db[index] / 20),
      0,
    ) / measurementResults.value.length
    return 20 * Math.log10(linear)
  })
  const mid = average.filter((_, index) => {
    const frequency = first.frequencies_hz[index]
    return frequency >= 300 && frequency <= 1000
  })
  const reference = mid.reduce((sum, value) => sum + value, 0) / mid.length
  drawLine(context, first.frequencies_hz, average.map((value) => value - reference), '#d70015', 2, width, height)
  drawLine(context, first.frequencies_hz, targetValues(first.frequencies_hz), '#0066cc', 3, width, height)
}

function targetValues(frequencies: number[]): number[] {
  const base = config.targetCurve === 'harman'
    ? { bass: 3, treble: -2 }
    : config.targetCurve === 'bk'
      ? { bass: 1.5, treble: -4 }
      : { bass: 0, treble: 0 }
  return frequencies.map((frequency) => {
    let gain = 0
    if (frequency <= 200) {
      const t = clamp((Math.log10(Math.max(20, frequency)) - Math.log10(20))
        / (Math.log10(200) - Math.log10(20)))
      gain += (base.bass + config.bassAdjust) * (1 - t ** 1.5)
    }
    if (frequency >= 2000) {
      const t = clamp((Math.log10(Math.min(20000, frequency)) - Math.log10(2000))
        / (Math.log10(20000) - Math.log10(2000)))
      gain += (base.treble + config.trebleAdjust) * t
    }
    return gain
  })
}

function drawLine(
  context: CanvasRenderingContext2D,
  frequencies: number[],
  values: number[],
  color: string,
  lineWidth: number,
  width: number,
  height: number,
) {
  context.beginPath()
  context.strokeStyle = color
  context.lineWidth = lineWidth
  frequencies.forEach((frequency, index) => {
    const x = 46 + (Math.log10(frequency) - Math.log10(20))
      / (Math.log10(20000) - Math.log10(20)) * (width - 58)
    const y = yForDb(values[index], height)
    if (index === 0) context.moveTo(x, y)
    else context.lineTo(x, y)
  })
  context.stroke()
}

const yForDb = (db: number, height: number) => 18 + (12 - db) / 24 * (height - 36)
const clamp = (value: number) => Math.max(0, Math.min(1, value))
const formatDb = (value: number) => `${value > 0 ? '+' : ''}${value.toFixed(1)} dB`
const back = () => router.push('/measure')

watch(
  () => [config.targetCurve, config.bassAdjust, config.trebleAdjust],
  () => nextTick(drawCurve),
)
onMounted(drawCurve)
onMounted(() => {
  if (!isPro.value || wholeRoom.value) config.useMixedPhase = false
})
</script>

<style scoped>
.curve-page { width: 780px; max-width: 100%; }
.presets { display: grid; grid-template-columns: repeat(3, 1fr); gap: 9px; margin-bottom: 14px; }
.presets button, .mode-row button { padding: 14px; border: 1px solid #e5e5e7; border-radius: 12px; background: #fff; color: #1d1d1f; text-align: left; cursor: pointer; }
.presets button.active, .mode-row button.active { border-color: #0066cc; background: #f2f8ff; }
.mode-row button.locked { opacity: .62; }
button strong, button span { display: block; }
button span { margin-top: 5px; color: #6e6e73; font-size: 12px; line-height: 1.4; }
.panel { padding: 20px; border: 1px solid #e5e5e7; border-radius: 18px; background: #fff; }
canvas { width: 100%; height: auto; border-radius: 10px; background: #fafafc; }
.legend { display: flex; justify-content: center; gap: 24px; margin: 10px 0 18px; color: #6e6e73; font-size: 12px; }
.legend i { display: inline-block; width: 18px; height: 3px; margin-right: 7px; vertical-align: middle; }
.legend .measured { background: #d70015; }
.legend .target { background: #0066cc; }
.controls { display: grid; grid-template-columns: 1fr 1fr; gap: 24px; padding: 18px 0; border-top: 1px solid #ececf0; }
.controls label > span { display: flex; justify-content: space-between; margin-bottom: 10px; color: #6e6e73; font-size: 13px; }
.controls strong { color: #1d1d1f; }
input { width: 100%; accent-color: #0066cc; }
.mode-row { display: grid; grid-template-columns: 1fr 1fr; gap: 9px; }
.error { margin-top: 14px; color: #b42318; }
.plan-note { margin: 12px 0 0; color: #6e6e73; font-size: 12px; }
@media (max-width: 640px) {
  .presets, .controls, .mode-row { grid-template-columns: 1fr; }
}
</style>
