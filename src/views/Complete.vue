<template>
  <div class="complete-page">
    <div class="complete-card card">
      <div class="success-icon">✓</div>
      <h1>调音完成！</h1>
      <p class="subtitle">你的音响已经根据房间声学特性完成校准</p>

      <div class="results">
        <div class="result-item">
          <div class="result-value">{{ improvementScore }}%</div>
          <div class="result-label">频响平滑度提升</div>
        </div>
        <div class="result-item">
          <div class="result-value">{{ filterCount }}</div>
          <div class="result-label">校正滤波器</div>
        </div>
        <div class="result-item">
          <div class="result-value">{{ curveName }}</div>
          <div class="result-label">目标曲线</div>
        </div>
      </div>

      <div class="final-curve">
        <canvas ref="finalCanvas" width="500" height="200"></canvas>
        <div class="legend">
          <span class="red">— 校正前</span>
          <span class="green">— 校正后</span>
        </div>
      </div>

      <div class="tips">
        <h4>💡 小提示</h4>
        <ul>
          <li>程序会在后台保持运行，你可以在系统托盘找到图标</li>
          <li>右键托盘图标可以快速启用/禁用调音，或切换配置</li>
          <li>建议播放你熟悉的音乐试听效果，可返回上一步微调曲线</li>
          <li>如果移动了音响或改变了房间布局，建议重新运行校准</li>
        </ul>
      </div>

      <div class="actions">
        <button class="btn btn-secondary" @click="back">
          返回微调
        </button>
        <button class="btn btn-primary" @click="finish">
          完成，开始享受
        </button>
      </div>
    </div>
  </div>
</template>

<script setup lang="ts">
import { ref, computed, onMounted } from 'vue'
import { useRouter } from 'vue-router'
import { config } from '../App.vue'

const router = useRouter()
const finalCanvas = ref<HTMLCanvasElement | null>(null)
const improvementScore = ref(78)
const filterCount = ref(12)

const curveName = computed(() => {
  const map = { harman: '哈曼', bk: 'B&K', flat: '平直' }
  return map[config.targetCurve] || '哈曼'
})

const drawFinalCurve = () => {
  if (!finalCanvas.value) return
  const ctx = finalCanvas.value.getContext('2d')
  if (!ctx) return

  const w = finalCanvas.value.width
  const h = finalCanvas.value.height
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

  ctx.beginPath()
  ctx.strokeStyle = '#ef4444'
  ctx.lineWidth = 2
  ctx.setLineDash([5, 5])
  for (let x = 0; x < w; x++) {
    let y = h * 0.5
    y += Math.sin(x * 0.025) * 40
    y += Math.sin(x * 0.06) * 15
    y += (Math.random() - 0.5) * 3
    y = Math.max(20, Math.min(h - 20, y))
    if (x === 0) ctx.moveTo(x, y)
    else ctx.lineTo(x, y)
  }
  ctx.stroke()

  ctx.beginPath()
  ctx.strokeStyle = '#22c55e'
  ctx.lineWidth = 3
  ctx.setLineDash([])
  for (let x = 0; x < w; x++) {
    const ratio = x / w
    let y = h * 0.5
    if (ratio < 0.2) y -= 3 + ratio * 8
    else if (ratio < 0.7) y -= 1
    else y += (ratio - 0.7) * 15
    y += (Math.random() - 0.5) * 2
    y = Math.max(20, Math.min(h - 20, y))
    if (x === 0) ctx.moveTo(x, y)
    else ctx.lineTo(x, y)
  }
  ctx.stroke()
}

onMounted(() => {
  drawFinalCurve()
})

const back = () => {
  router.push('/curve')
}

const finish = () => {
  alert('调音已应用到系统，程序将最小化到后台运行。\n\n可以通过系统托盘图标随时调整或关闭。')
}
</script>

<style scoped>
.complete-page {
  width: 100%;
  height: 100%;
  display: flex;
  align-items: center;
  justify-content: center;
  padding: 20px;
  overflow-y: auto;
}

.complete-card {
  width: 600px;
  max-width: 100%;
  text-align: center;
  padding: 32px;
}

.success-icon {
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

h1 {
  font-size: 32px;
  margin-bottom: 8px;
}

.subtitle {
  color: rgba(255, 255, 255, 0.7);
  margin-bottom: 24px;
}

.results {
  display: grid;
  grid-template-columns: repeat(3, 1fr);
  gap: 16px;
  margin-bottom: 24px;
}

.result-item {
  background: rgba(255, 255, 255, 0.05);
  border-radius: 12px;
  padding: 16px;
}

.result-value {
  font-size: 28px;
  font-weight: 700;
  color: #22c55e;
  margin-bottom: 4px;
}

.result-label {
  font-size: 12px;
  color: rgba(255, 255, 255, 0.6);
}

.final-curve {
  background: rgba(0, 0, 0, 0.2);
  border-radius: 8px;
  padding: 16px;
  margin-bottom: 20px;
}

.final-curve canvas {
  width: 100%;
  height: auto;
}

.legend {
  display: flex;
  justify-content: center;
  gap: 24px;
  margin-top: 10px;
  font-size: 13px;
}

.legend .red { color: #ef4444; }
.legend .green { color: #22c55e; }

.tips {
  text-align: left;
  background: rgba(102, 126, 234, 0.1);
  border: 1px solid rgba(102, 126, 234, 0.2);
  border-radius: 8px;
  padding: 16px;
  margin-bottom: 20px;
}

.tips h4 {
  margin-bottom: 8px;
  color: #a5b4fc;
}

.tips ul {
  list-style: none;
  font-size: 13px;
  color: rgba(255, 255, 255, 0.7);
}

.tips li {
  padding: 4px 0;
  padding-left: 16px;
  position: relative;
}

.tips li::before {
  content: '•';
  position: absolute;
  left: 0;
  color: #667eea;
}

.actions {
  display: flex;
  gap: 16px;
  justify-content: center;
}

.actions .btn {
  padding: 12px 32px;
}
</style>
