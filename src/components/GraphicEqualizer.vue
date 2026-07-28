<template>
  <section class="graphic-eq">
    <header>
      <div>
        <span class="eyebrow">32-BAND GRAPHIC EQ</span>
        <h2>查看校正，并微调你喜欢的声音</h2>
        <p>青色标记是系统自动校正量；滑杆只叠加用户音色，不会改写原始测量。</p>
      </div>
      <label v-if="result.channel_results.length > 1" class="channel-select">
        <span>查看声道</span>
        <select v-model="selectedChannelId">
          <option value="all">非 LFE 平均</option>
          <option
            v-for="channel in result.channel_results"
            :key="channel.id"
            :value="channel.id"
          >
            {{ channel.label }}
          </option>
        </select>
      </label>
    </header>

    <div class="preset-row" aria-label="用户音色预设">
      <button
        v-for="preset in presets"
        :key="preset.id"
        type="button"
        :class="{ active: activePreset === preset.id }"
        @click="applyPreset(preset.id)"
      >
        <strong>{{ preset.name }}</strong>
        <span>{{ preset.description }}</span>
      </button>
    </div>

    <div class="eq-scroll">
      <div class="eq-bands">
        <label
          v-for="(frequency, index) in frequencies"
          :key="frequency"
          class="eq-band"
        >
          <output :class="{ changed: Math.abs(userValues[index]) >= 0.05 }">
            {{ formatGain(userValues[index]) }}
          </output>
          <span class="slider-shell">
            <span class="zero-line"></span>
            <span
              class="system-marker"
              :style="{ bottom: `${gainPosition(baseGains[index])}%` }"
              :title="`系统自动校正 ${formatGain(baseGains[index])} dB`"
            ></span>
            <input
              :aria-label="`${formatFrequency(frequency)} 用户音色增益`"
              type="range"
              min="-6"
              max="6"
              step="0.5"
              :value="userValues[index]"
              @input="updateBand(index, $event)"
            >
          </span>
          <strong>{{ formatFrequency(frequency) }}</strong>
          <small>自动 {{ formatGain(baseGains[index]) }}</small>
        </label>
      </div>
    </div>

    <footer>
      <div class="legend">
        <span><i class="system"></i>系统自动校正</span>
        <span><i class="user"></i>用户音色偏移</span>
      </div>
      <div class="eq-summary">
        <span><strong>{{ changedBands }}</strong> 段用户调整</span>
        <span><strong>{{ maximumBoost.toFixed(1) }} dB</strong> 最大额外提升</span>
        <span><strong>{{ strongestAutomaticCut.toFixed(1) }} dB</strong> 最强自动削减</span>
      </div>
    </footer>
  </section>
</template>

<script setup lang="ts">
import { computed, ref } from 'vue'
import type { CalibrationResult } from '../services/backend'
import { GRAPHIC_EQ_FREQUENCIES } from '../stores/tuning'

type PresetId = 'neutral' | 'warm' | 'vocal' | 'air'

const props = defineProps<{
  result: CalibrationResult
  modelValue: number[]
}>()
const emit = defineEmits<{
  'update:modelValue': [value: number[]]
}>()

const frequencies = GRAPHIC_EQ_FREQUENCIES
const selectedChannelId = ref('all')
const presets: Array<{
  id: PresetId
  name: string
  description: string
}> = [
  { id: 'neutral', name: '保持校正', description: '用户层归零' },
  { id: 'warm', name: '温暖', description: '增加低频厚度' },
  { id: 'vocal', name: '人声', description: '突出 1–4 kHz' },
  { id: 'air', name: '通透', description: '增加高频空气感' },
]
const userValues = computed(() => frequencies.map(
  (_, index) => clampGain(props.modelValue[index] ?? 0),
))
const selectedResponse = computed(() => {
  if (selectedChannelId.value === 'all') {
    return {
      frequencies: props.result.frequencies_hz,
      measured: props.result.measured_magnitude_db,
      predicted: props.result.predicted_magnitude_db,
    }
  }
  const channel = props.result.channel_results.find(
    (candidate) => candidate.id === selectedChannelId.value,
  )
  return {
    frequencies: props.result.frequencies_hz,
    measured: channel?.measured_magnitude_db ?? props.result.measured_magnitude_db,
    predicted: channel?.predicted_magnitude_db ?? props.result.predicted_magnitude_db,
  }
})
const baseGains = computed(() => {
  const response = selectedResponse.value
  const correction = response.predicted.map(
    (value, index) => value - response.measured[index],
  )
  return frequencies.map((frequency) => interpolate(
    response.frequencies,
    correction,
    frequency,
  ))
})
const changedBands = computed(() => (
  userValues.value.filter((value) => Math.abs(value) >= 0.05).length
))
const maximumBoost = computed(() => Math.max(0, ...userValues.value))
const strongestAutomaticCut = computed(() => Math.min(0, ...baseGains.value))
const activePreset = computed<PresetId | null>(() => {
  for (const preset of presets) {
    const values = presetValues(preset.id)
    if (values.every((value, index) => Math.abs(value - userValues.value[index]) < 0.05)) {
      return preset.id
    }
  }
  return null
})

function updateBand(index: number, event: Event) {
  const next = [...userValues.value]
  next[index] = clampGain(Number((event.target as HTMLInputElement).value))
  emit('update:modelValue', next)
}

function applyPreset(id: PresetId) {
  emit('update:modelValue', presetValues(id))
}

function presetValues(id: PresetId): number[] {
  return frequencies.map((frequency) => {
    if (id === 'neutral') return 0
    if (id === 'warm') {
      if (frequency <= 80) return 2
      if (frequency <= 200) return 1
      if (frequency >= 8_000) return -0.5
      return 0
    }
    if (id === 'vocal') {
      if (frequency <= 125) return -0.5
      if (frequency >= 1_000 && frequency <= 4_000) return 1.5
      if (frequency > 4_000 && frequency <= 8_000) return 0.5
      return 0
    }
    if (frequency >= 8_000) return 1.5
    if (frequency >= 4_000) return 0.5
    return 0
  })
}

function interpolate(x: number[], y: number[], point: number): number {
  if (!x.length || x.length !== y.length) return 0
  if (point <= x[0]) return y[0]
  if (point >= x[x.length - 1]) return y[y.length - 1]
  const upper = x.findIndex((value) => value >= point)
  const lower = Math.max(0, upper - 1)
  const ratio = (point - x[lower]) / Math.max(x[upper] - x[lower], 1e-6)
  return y[lower] + (y[upper] - y[lower]) * ratio
}

function gainPosition(value: number): number {
  return (Math.max(-12, Math.min(12, value)) + 12) / 24 * 100
}

function clampGain(value: number): number {
  return Math.round(Math.max(-6, Math.min(6, value)) * 2) / 2
}

function formatGain(value: number): string {
  const rounded = Math.round(value * 10) / 10
  return `${rounded > 0 ? '+' : ''}${rounded.toFixed(1)}`
}

function formatFrequency(frequency: number): string {
  if (frequency >= 1_000) {
    return `${Number((frequency / 1_000).toFixed(frequency % 1_000 ? 1 : 0))}k`
  }
  return `${frequency}`
}
</script>

<style scoped>
.graphic-eq { padding: 18px; border: 1px solid #d8d8dc; border-radius: 14px; background: #fafcfd; }
header { display: flex; align-items: flex-start; justify-content: space-between; gap: 18px; }
.eyebrow { color: #0784a3; font-size: 10px; font-weight: 700; letter-spacing: .75px; }
h2 { margin: 5px 0 3px; color: #153d4c; font-size: 19px; }
p { margin: 0; color: #52666e; font-size: 11px; line-height: 1.5; }
.channel-select { display: flex; align-items: center; gap: 7px; color: #52666e; font-size: 10px; }
select { padding: 7px 9px; border: 1px solid #cbd7dc; border-radius: 8px; background: #fff; color: #153d4c; }
.preset-row { display: grid; grid-template-columns: repeat(4, 1fr); gap: 7px; margin-top: 14px; }
.preset-row button { padding: 9px 10px; border: 1px solid #d4dde1; border-radius: 9px; background: #fff; color: #153d4c; text-align: left; cursor: pointer; transition: border-color .18s ease, background-color .18s ease; }
.preset-row button:hover { border-color: #58a9bc; }
.preset-row button.active { border-color: #0891b2; background: #e9f9fc; }
.preset-row strong, .preset-row span { display: block; }
.preset-row strong { font-size: 11px; }
.preset-row span { margin-top: 2px; color: #64777e; font-size: 9px; }
.eq-scroll { margin-top: 16px; overflow-x: auto; padding-bottom: 6px; }
.eq-bands { display: grid; grid-template-columns: repeat(32, minmax(20px, 1fr)); min-width: 820px; gap: 3px; }
.eq-band { display: grid; justify-items: center; gap: 4px; min-width: 0; color: #52666e; cursor: ns-resize; }
.eq-band output { color: #819198; font: 8px ui-monospace, SFMono-Regular, Menlo, monospace; }
.eq-band output.changed { color: #15803d; font-weight: 700; }
.slider-shell { position: relative; width: 24px; height: 150px; border-radius: 8px; background: linear-gradient(180deg, #eff8fa, #f7f8f9 50%, #fff5ed); }
.zero-line { position: absolute; z-index: 0; top: 50%; right: 2px; left: 2px; height: 1px; background: #b8c6cc; }
.system-marker { position: absolute; z-index: 1; left: 3px; width: 18px; height: 3px; margin-bottom: -1px; border-radius: 2px; background: #0891b2; box-shadow: 0 0 5px rgba(8, 145, 178, .35); pointer-events: none; }
.slider-shell input { position: relative; z-index: 2; width: 24px; height: 150px; margin: 0; appearance: slider-vertical; writing-mode: vertical-lr; direction: rtl; cursor: ns-resize; accent-color: #22c55e; }
.eq-band > strong { color: #304a54; font-size: 8px; font-weight: 650; }
.eq-band > small { color: #8a999f; font-size: 7px; white-space: nowrap; }
footer { display: flex; align-items: center; justify-content: space-between; gap: 16px; margin-top: 10px; padding-top: 10px; border-top: 1px solid #dce5e8; }
.legend, .eq-summary { display: flex; flex-wrap: wrap; gap: 8px 14px; color: #64777e; font-size: 9px; }
.legend span { display: flex; align-items: center; gap: 5px; }
.legend i { width: 13px; height: 3px; border-radius: 2px; }
.legend .system { background: #0891b2; }
.legend .user { background: #22c55e; }
.eq-summary strong { color: #153d4c; }
@media (max-width: 720px) {
  header, footer { align-items: stretch; flex-direction: column; }
  .preset-row { grid-template-columns: repeat(2, 1fr); }
}
@media (prefers-reduced-motion: reduce) {
  .preset-row button { transition: none; }
}
</style>
