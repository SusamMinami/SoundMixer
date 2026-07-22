<template>
  <WizardLayout
    title="选择目标曲线"
    :current-step="5"
    :total-steps="6"
    :can-proceed="true"
    next-text="生成校正并应用"
    @next="next"
    @back="back"
  >
    <div class="curve-edit">
      <div class="preset-selector">
        <div 
          v-for="preset in presets" 
          :key="preset.id"
          class="preset-card card"
          :class="{ active: selectedPreset === preset.id }"
          @click="selectPreset(preset.id)"
        >
          <div class="preset-name">{{ preset.name }}</div>
          <div class="preset-desc">{{ preset.desc }}</div>
          <svg class="preset-preview" width="80" height="40" viewBox="0 0 100 50">
            <path :d="preset.path" fill="none" stroke="#22c55e" stroke-width="2"/>
          </svg>
        </div>
      </div>

      <div class="curve-editor card">
        <h3>自定义调整（可选）</h3>
        
        <div class="chart-container">
          <canvas ref="curveCanvas" width="600" height="280"></canvas>
        </div>

        <div class="simple-sliders">
          <div class="slider-group">
            <label>低音强度</label>
            <input 
              type="range" 
              v-model.number="bassBoost" 
              min="-2" 
              max="6" 
              step="0.5"
            />
            <span class="slider-value">{{ bassBoost > 0 ? '+' : '' }}{{ bassBoost }} dB</span>
          </div>
          <div class="slider-group">
            <label>高音亮度</label>
            <input 
              type="range" 
              v-model.number="trebleRoll" 
              min="-3" 
              max="2" 
              step="0.5"
            />
            <span class="slider-value">{{ trebleRoll > 0 ? '+' : '' }}{{ trebleRoll }} dB</span>
          </div>
        </div>

        <div class="correction-mode">
          <h4>校正模式</h4>
          <div class="mode-options">
            <label class="mode-option" :class="{ active: useMixedPhase }">
              <input type="radio" v-model="useMixedPhase" :value="true" />
              <div class="mode-content">
                <div class="mode-title">⚡ 高精度混合相位 <span class="badge">推荐</span></div>
                <div class="mode-desc">FIR卷积+群延迟校正，优化瞬态响应和声像聚焦（Dirac Live级效果）</div>
              </div>
            </label>
            <label class="mode-option" :class="{ active: !useMixedPhase }">
              <input type="radio" v-model="useMixedPhase" :value="false" />
              <div class="mode-content">
                <div class="mode-title">🎚️ 快速参量均衡</div>
                <div class="mode-desc">仅PEQ幅度校正，CPU占用极低，适合性能有限的设备</div>
              </div>
            </label>
          </div>
        </div>

        <div class="ab-test">
          <button class="btn btn-secondary" @click="toggleAB">
            {{ abEnabled ? 'B: 试听校正前' : 'A: 试听校正后' }}
          </button>
          <span class="ab-hint">点击切换试听校正前后效果</span>
        </div>
      </div>
    </div>
  </WizardLayout>
</template>

<script setup lang="ts">
import { ref, onMounted, watch } from 'vue'
import { useRouter } from 'vue-router'
import WizardLayout from '../components/WizardLayout.vue'
import { config } from '../App.vue'

const router = useRouter()
const curveCanvas = ref<HTMLCanvasElement | null>(null)
const selectedPreset = ref<'harman' | 'bk' | 'flat'>('harman')
const bassBoost = ref(3)
const trebleRoll = ref(-2)
const abEnabled = ref(false)
const useMixedPhase = ref(true)

const presets = [
  { 
    id: 'harman' as const, 
    name: '哈曼室内曲线', 
    desc: '推荐，大多数人偏好，低音有弹性高音柔和',
    path: 'M0,35 Q20,20 50,25 T100,38'
  },
  { 
    id: 'bk' as const, 
    name: 'B&K 中性曲线', 
    desc: '平衡自然，低音更少，适合近场监听',
    path: 'M0,28 Q20,24 50,26 T100,38'
  },
  { 
    id: 'flat' as const, 
    name: '平直曲线', 
    desc: '完全平直，适合专业混音，普通房间可能偏亮',
    path: 'M0,26 L100,26'
  },
]

const drawCurve = () => {
  if (!curveCanvas.value) return
  const ctx = curveCanvas.value.getContext('2d')
  if (!ctx) return

  const w = curveCanvas.value.width
  const h = curveCanvas.value.height
  ctx.clearRect(0, 0, w, h)

  ctx.strokeStyle = 'rgba(255,255,255,0.1)'
  ctx.lineWidth = 1
  for (let i = 0; i <= 6; i++) {
    const y = (i / 6) * h
    ctx.beginPath()
    ctx.moveTo(40, y)
    ctx.lineTo(w, y)
    ctx.stroke()
  }

  ctx.fillStyle = 'rgba(255,255,255,0.5)'
  ctx.font = '11px sans-serif'
  const freqs = [20, 50, 100, 200, 500, 1000, 2000, 5000, 10000, 20000]
  freqs.forEach(f => {
    const x = 40 + (Math.log10(f) - Math.log10(20)) / (Math.log10(20000) - Math.log10(20)) * (w - 50)
    ctx.fillText(f >= 1000 ? `${f/1000}k` : `${f}`, x - 8, h - 5)
  })

  for (let db = -12; db <= 12; db += 6) {
    const y = h/2 - (db / 12) * (h/2 - 20)
    ctx.fillText(`${db}dB`, 5, y + 4)
    ctx.strokeStyle = db === 0 ? 'rgba(255,255,255,0.3)' : 'rgba(255,255,255,0.05)'
    ctx.beginPath()
    ctx.moveTo(40, y)
    ctx.lineTo(w, y)
    ctx.stroke()
  }

  ctx.beginPath()
  ctx.strokeStyle = '#ef4444'
  ctx.lineWidth = 2
  ctx.setLineDash([5, 5])
  for (let x = 40; x < w; x++) {
    const ratio = (x - 40) / (w - 50)
    let y = h * 0.5
    y += Math.sin(ratio * Math.PI * 8) * 40
    y += Math.sin(ratio * Math.PI * 20) * 15
    y = Math.max(20, Math.min(h - 20, y))
    if (x === 40) ctx.moveTo(x, y)
    else ctx.lineTo(x, y)
  }
  ctx.stroke()
  ctx.setLineDash([])

  ctx.beginPath()
  ctx.strokeStyle = '#22c55e'
  ctx.lineWidth = 3
  for (let x = 40; x < w; x++) {
    const ratio = (x - 40) / (w - 50)
    const logF = ratio * (Math.log10(20000) - Math.log10(20)) + Math.log10(20)
    const freq = Math.pow(10, logF)
    let gain = 0
    if (freq < 200) {
      const t = (Math.log10(freq) - Math.log10(20)) / (Math.log10(200) - Math.log10(20))
      gain = bassBoost.value * (1 - t * t)
    } else if (freq > 2000) {
      const t = (Math.log10(freq) - Math.log10(2000)) / (Math.log10(20000) - Math.log10(2000))
      gain = trebleRoll.value * t
    }
    const y = h/2 - (gain / 12) * (h/2 - 20)
    if (x === 40) ctx.moveTo(x, y)
    else ctx.lineTo(x, y)
  }
  ctx.stroke()

  ctx.fillStyle = '#ef4444'
  ctx.fillRect(w - 130, 10, 15, 3)
  ctx.fillStyle = 'white'
  ctx.fillText('校正前', w - 110, 15)
  ctx.fillStyle = '#22c55e'
  ctx.fillRect(w - 130, 30, 15, 3)
  ctx.fillStyle = 'white'
  ctx.fillText('目标曲线', w - 110, 35)
}

const selectPreset = (id: 'harman' | 'bk' | 'flat') => {
  selectedPreset.value = id
  config.targetCurve = id
  if (id === 'harman') {
    bassBoost.value = 3
    trebleRoll.value = -2
  } else if (id === 'bk') {
    bassBoost.value = 1
    trebleRoll.value = -3
  } else {
    bassBoost.value = 0
    trebleRoll.value = 0
  }
}

const toggleAB = () => {
  abEnabled.value = !abEnabled.value
}

watch([bassBoost, trebleRoll], () => {
  drawCurve()
})

onMounted(() => {
  drawCurve()
})

const next = () => {
  router.push('/complete')
}

const back = () => {
  router.push('/measure')
}
</script>

<style scoped>
.curve-edit {
  width: 700px;
  max-width: 100%;
}

.preset-selector {
  display: grid;
  grid-template-columns: repeat(3, 1fr);
  gap: 12px;
  margin-bottom: 20px;
}

.preset-card {
  text-align: center;
  cursor: pointer;
  padding: 16px;
  transition: all 0.2s ease;
}

.preset-card:hover {
  transform: translateY(-2px);
  border-color: rgba(34, 197, 94, 0.5);
}

.preset-card.active {
  border-color: #22c55e;
  background: rgba(34, 197, 94, 0.1);
}

.preset-name {
  font-size: 15px;
  font-weight: 600;
  margin-bottom: 6px;
  color: #22c55e;
}

.preset-desc {
  font-size: 12px;
  color: rgba(255, 255, 255, 0.6);
  line-height: 1.4;
  margin-bottom: 10px;
}

.preset-preview {
  color: #22c55e;
}

.curve-editor {
  padding: 20px;
}

.curve-editor h3 {
  font-size: 18px;
  margin-bottom: 16px;
}

.chart-container {
  background: rgba(0, 0, 0, 0.2);
  border-radius: 8px;
  padding: 16px;
  margin-bottom: 20px;
}

.chart-container canvas {
  width: 100%;
  height: auto;
  cursor: crosshair;
}

.simple-sliders {
  display: grid;
  grid-template-columns: 1fr 1fr;
  gap: 24px;
  margin-bottom: 20px;
}

.slider-group {
  display: flex;
  align-items: center;
  gap: 12px;
}

.slider-group label {
  width: 70px;
  font-size: 14px;
}

.slider-group input[type="range"] {
  flex: 1;
}

.slider-value {
  width: 55px;
  text-align: right;
  font-size: 14px;
  color: rgba(255, 255, 255, 0.7);
}

.correction-mode {
  margin-bottom: 20px;
  padding-bottom: 20px;
  border-bottom: 1px solid rgba(255, 255, 255, 0.1);
}

.correction-mode h4 {
  font-size: 15px;
  font-weight: 500;
  margin-bottom: 12px;
}

.mode-options {
  display: flex;
  flex-direction: column;
  gap: 10px;
}

.mode-option {
  display: flex;
  align-items: flex-start;
  gap: 12px;
  padding: 14px;
  background: rgba(255, 255, 255, 0.03);
  border: 2px solid rgba(255, 255, 255, 0.1);
  border-radius: 10px;
  cursor: pointer;
  transition: all 0.2s ease;
}

.mode-option:hover {
  border-color: rgba(102, 126, 234, 0.4);
}

.mode-option.active {
  border-color: #667eea;
  background: rgba(102, 126, 234, 0.1);
}

.mode-option input[type="radio"] {
  margin-top: 4px;
  accent-color: #667eea;
}

.mode-content {
  flex: 1;
}

.mode-title {
  font-size: 14px;
  font-weight: 600;
  margin-bottom: 4px;
  display: flex;
  align-items: center;
  gap: 8px;
}

.badge {
  font-size: 10px;
  padding: 2px 6px;
  background: linear-gradient(135deg, #667eea 0%, #764ba2 100%);
  border-radius: 4px;
  font-weight: 500;
}

.mode-desc {
  font-size: 12px;
  color: rgba(255, 255, 255, 0.6);
  line-height: 1.4;
}

.ab-test {
  display: flex;
  align-items: center;
  gap: 16px;
}

.ab-hint {
  font-size: 13px;
  color: rgba(255, 255, 255, 0.5);
}
</style>
