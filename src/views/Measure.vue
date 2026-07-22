<template>
  <WizardLayout
    title="开始声学测量"
    :current-step="4"
    :total-steps="6"
    :can-proceed="measurementComplete"
    next-text="选择目标曲线"
    @next="next"
    @back="back"
  >
    <div class="measure-page">
      <div class="measure-card card">
        <div v-if="!measuring && !measurementComplete" class="measure-intro">
          <div class="mic-icon">🎤</div>
          <h3>测量准备</h3>
          <p>请确保：</p>
          <ul>
            <li>手机固定在支架上，麦克风垂直向上指向天花板</li>
            <li>手机位于主听音位，与耳朵齐平</li>
            <li>房间保持安静，不要说话或移动</li>
            <li>我们将在5个位置进行测量，每个位置约5秒</li>
          </ul>
          
          <div class="volume-hint">
            <p>请调节音响音量到正常聆听音量</p>
            <div class="volume-demo">
              <button class="btn btn-secondary btn-small" @click="playTestTone">
                播放测试音
              </button>
            </div>
          </div>

          <button class="btn btn-primary start-measure-btn" @click="startMeasurement">
            开始测量
          </button>
        </div>

        <div v-if="measuring" class="measuring">
          <div class="progress-circle">
            <svg width="120" height="120" viewBox="0 0 120 120">
              <circle cx="60" cy="60" r="50" fill="none" stroke="rgba(255,255,255,0.1)" stroke-width="8"/>
              <circle 
                cx="60" cy="60" r="50" 
                fill="none" 
                stroke="url(#gradient)" 
                stroke-width="8"
                stroke-linecap="round"
                :stroke-dasharray="circumference"
                :stroke-dashoffset="circumference - (progress / 100) * circumference"
                transform="rotate(-90 60 60)"
              />
              <defs>
                <linearGradient id="gradient" x1="0%" y1="0%" x2="100%" y2="0%">
                  <stop offset="0%" stop-color="#667eea"/>
                  <stop offset="100%" stop-color="#764ba2"/>
                </linearGradient>
              </defs>
            </svg>
            <div class="progress-text">{{ currentPoint }}/{{ totalPoints }}</div>
          </div>
          <h3>{{ pointName }}</h3>
          <p class="hint">正在播放测试扫频信号，请保持安静...</p>
          
          <div class="points-preview">
            <div 
              v-for="(name, i) in pointNames" 
              :key="i"
              class="point"
              :class="{ done: i+1 < currentPoint, active: i+1 === currentPoint }"
              :title="name"
            ></div>
          </div>
        </div>

        <div v-if="measurementComplete" class="measure-complete">
          <div class="complete-icon">✓</div>
          <h3>测量完成！</h3>
          <p>已成功采集{{ totalPoints }}个位置的声学数据</p>
          <div class="preview-chart">
            <canvas ref="chartCanvas" width="500" height="220"></canvas>
          </div>
          <div class="legend">
            <span class="red">— 测量得到的频响</span>
          </div>
          <button class="btn btn-secondary" @click="restart">
            重新测量
          </button>
        </div>
      </div>
    </div>
  </WizardLayout>
</template>

<script setup lang="ts">
import { ref, onUnmounted } from 'vue'
import { useRouter } from 'vue-router'
import WizardLayout from '../components/WizardLayout.vue'

const router = useRouter()

const measuring = ref(false)
const measurementComplete = ref(false)
const progress = ref(0)
const currentPoint = ref(1)
const totalPoints = ref(5)
const chartCanvas = ref<HTMLCanvasElement | null>(null)
const pointName = ref('')

const circumference = 2 * Math.PI * 50
const pointNames = ['主听音位', '主位前方30cm', '主位后方30cm', '主位左侧30cm', '主位右侧30cm']

let measureInterval: number | null = null

const playTestTone = () => {
  alert('（原型中）将播放粉红噪音测试音，请调节音量')
}

const startMeasurement = () => {
  measuring.value = true
  currentPoint.value = 1
  progress.value = 0
  measureNextPoint()
}

const measureNextPoint = () => {
  if (currentPoint.value > totalPoints.value) {
    measuring.value = false
    measurementComplete.value = true
    setTimeout(drawPreviewChart, 100)
    return
  }

  pointName.value = pointNames[currentPoint.value - 1]
  
  let pointProgress = 0
  measureInterval = window.setInterval(() => {
    pointProgress += 2
    progress.value = ((currentPoint.value - 1) / totalPoints.value) * 100 + (pointProgress / 100) * (100 / totalPoints.value)
    
    if (pointProgress >= 100) {
      if (measureInterval) clearInterval(measureInterval)
      currentPoint.value++
      setTimeout(measureNextPoint, 800)
    }
  }, 60)
}

const drawPreviewChart = () => {
  if (!chartCanvas.value) return
  const ctx = chartCanvas.value.getContext('2d')
  if (!ctx) return

  const w = chartCanvas.value.width
  const h = chartCanvas.value.height
  
  ctx.clearRect(0, 0, w, h)
  
  ctx.strokeStyle = 'rgba(255,255,255,0.1)'
  ctx.lineWidth = 1
  for (let i = 0; i <= 6; i++) {
    const y = (i / 6) * h
    ctx.beginPath()
    ctx.moveTo(0, y)
    ctx.lineTo(w, y)
    ctx.stroke()
  }

  // 频率标签
  ctx.fillStyle = 'rgba(255,255,255,0.5)'
  ctx.font = '11px sans-serif'
  const freqs = [20, 50, 100, 200, 500, 1000, 2000, 5000, 10000, 20000]
  freqs.forEach(f => {
    const x = (Math.log10(f) - Math.log10(20)) / (Math.log10(20000) - Math.log10(20)) * w
    ctx.fillText(f >= 1000 ? `${f/1000}k` : `${f}`, x - 8, h - 5)
  })

  ctx.beginPath()
  ctx.strokeStyle = '#ef4444'
  ctx.lineWidth = 2
  ctx.setLineDash([5, 5])
  
  for (let x = 0; x < w; x++) {
    let y = h * 0.5
    y += Math.sin(x * 0.025) * 45
    y += Math.sin(x * 0.06) * 20
    y += (Math.random() - 0.5) * 3
    y = Math.max(20, Math.min(h - 20, y))
    if (x === 0) ctx.moveTo(x, y)
    else ctx.lineTo(x, y)
  }
  ctx.stroke()
  ctx.setLineDash([])
}

const restart = () => {
  measurementComplete.value = false
  currentPoint.value = 1
  progress.value = 0
}

onUnmounted(() => {
  if (measureInterval) clearInterval(measureInterval)
})

const next = () => {
  router.push('/curve')
}

const back = () => {
  router.push('/placement')
}
</script>

<style scoped>
.measure-page {
  width: 600px;
  max-width: 100%;
}

.measure-card {
  text-align: center;
  padding: 40px;
}

.mic-icon {
  font-size: 64px;
  margin-bottom: 16px;
}

.measure-intro h3,
.measuring h3,
.measure-complete h3 {
  font-size: 24px;
  margin-bottom: 16px;
}

.measure-intro p {
  color: rgba(255, 255, 255, 0.7);
  margin-bottom: 8px;
}

.measure-intro ul {
  text-align: left;
  list-style: none;
  margin: 16px auto 20px;
  max-width: 400px;
}

.measure-intro li {
  padding: 8px 0;
  padding-left: 24px;
  position: relative;
  color: rgba(255, 255, 255, 0.8);
  font-size: 14px;
}

.measure-intro li::before {
  content: '✓';
  position: absolute;
  left: 0;
  color: #22c55e;
}

.volume-hint {
  margin: 20px 0;
  padding: 16px;
  background: rgba(245, 158, 11, 0.1);
  border-radius: 8px;
}

.volume-hint p {
  margin-bottom: 12px;
  color: #f59e0b;
}

.volume-demo {
  display: flex;
  justify-content: center;
}

.btn-small {
  padding: 8px 16px;
  font-size: 13px;
}

.start-measure-btn {
  padding: 14px 40px;
  font-size: 16px;
}

.measuring .progress-circle {
  position: relative;
  display: inline-block;
  margin-bottom: 24px;
}

.progress-text {
  position: absolute;
  top: 50%;
  left: 50%;
  transform: translate(-50%, -50%);
  font-size: 24px;
  font-weight: 600;
}

.hint {
  color: rgba(255, 255, 255, 0.6);
  margin-bottom: 32px;
}

.points-preview {
  display: flex;
  justify-content: center;
  gap: 12px;
}

.point {
  width: 12px;
  height: 12px;
  border-radius: 50%;
  background: rgba(255, 255, 255, 0.2);
}

.point.done {
  background: #22c55e;
}

.point.active {
  background: #667eea;
  animation: pulse-point 1s infinite;
}

@keyframes pulse-point {
  0%, 100% { transform: scale(1); }
  50% { transform: scale(1.3); }
}

.complete-icon {
  width: 80px;
  height: 80px;
  border-radius: 50%;
  background: rgba(34, 197, 94, 0.2);
  color: #22c55e;
  font-size: 40px;
  display: flex;
  align-items: center;
  justify-content: center;
  margin: 0 auto 20px;
}

.preview-chart {
  margin: 24px auto;
  background: rgba(0, 0, 0, 0.2);
  border-radius: 8px;
  padding: 16px;
  max-width: 500px;
}

.preview-chart canvas {
  width: 100%;
  height: auto;
}

.legend {
  text-align: center;
  font-size: 13px;
  margin-bottom: 20px;
}

.legend .red { color: #ef4444; }
</style>
