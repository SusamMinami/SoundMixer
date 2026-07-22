<template>
  <WizardLayout
    title="音响摆位引导（推荐）"
    :current-step="3"
    :total-steps="6"
    :can-proceed="true"
    next-text="开始测量"
    show-skip
    @next="next"
    @back="back"
    @skip="next"
  >
    <div class="placement-guide">
      <div class="guide-intro card">
        <p>正确的摆位能让音质提升30%以上，我们将通过简短测试帮你找到最佳位置</p>
        <p class="tip">💡 你也可以随时跳过此步骤直接开始调音</p>
      </div>

      <div class="steps-container">
        <div class="placement-step card" :class="{ active: currentStep === 0, done: currentStep > 0 }">
          <div class="step-number">{{ currentStep > 0 ? '✓' : '1' }}</div>
          <div class="step-content">
            <h3>左右声道平衡检测</h3>
            <div v-if="currentStep === 0" class="step-action">
              <p>请坐在主听音位置，保持手机在你面前，我们将分别播放左右声道测试音</p>
              <div class="diagram" v-if="!testing">
                <div class="speaker left">🔊</div>
                <div class="listener">👤</div>
                <div class="speaker right">🔊</div>
              </div>
              <button class="btn btn-primary" @click="runTest(0)" :disabled="testing">
                {{ testing ? '测试中...' : '开始测试' }}
              </button>
            </div>
            <div v-if="results[0]" class="result">
              <p :class="results[0].ok ? 'success' : 'warning'">
                {{ results[0].message }}
              </p>
              <button v-if="!results[0].ok" class="btn btn-secondary btn-small" @click="currentStep = 0; results[0] = null">
                调整后重新测试
              </button>
            </div>
          </div>
        </div>

        <div class="placement-step card" :class="{ active: currentStep === 1, done: currentStep > 1 }">
          <div class="step-number">{{ currentStep > 1 ? '✓' : '2' }}</div>
          <div class="step-content">
            <h3>音箱内倾角(Toe-in)优化</h3>
            <div v-if="currentStep === 1" class="step-action">
              <p>音箱稍微向内朝向听音位置能获得更好的立体声结像</p>
              <div class="diagram" v-if="!testing">
                <div class="speaker left toe-in-good">🔊</div>
                <div class="listener">👤</div>
                <div class="speaker right toe-in-good">🔊</div>
                <div class="diagram-hint">理想状态：音箱轴线交汇在听音位后方</div>
              </div>
              <button class="btn btn-primary" @click="runTest(1)" :disabled="testing">
                {{ testing ? '测试中...' : '开始测试' }}
              </button>
            </div>
            <div v-if="results[1]" class="result">
              <p :class="results[1].ok ? 'success' : 'warning'">
                {{ results[1].message }}
              </p>
            </div>
          </div>
        </div>

        <div class="placement-step card" :class="{ active: currentStep === 2, done: currentStep > 2 }">
          <div class="step-number">{{ currentStep > 2 ? '✓' : '3' }}</div>
          <div class="step-content">
            <h3>距墙距离检测</h3>
            <div v-if="currentStep === 2" class="step-action">
              <p>音箱离墙太近会导致低频轰鸣，太远则低音不足</p>
              <button class="btn btn-primary" @click="runTest(2)" :disabled="testing">
                {{ testing ? '测试中...' : '开始测试' }}
              </button>
            </div>
            <div v-if="results[2]" class="result">
              <p :class="results[2].ok ? 'success' : 'warning'">
                {{ results[2].message }}
              </p>
            </div>
          </div>
        </div>
      </div>
    </div>
  </WizardLayout>
</template>

<script setup lang="ts">
import { ref } from 'vue'
import { useRouter } from 'vue-router'
import WizardLayout from '../components/WizardLayout.vue'

const router = useRouter()

const currentStep = ref(0)
const testing = ref(false)

interface TestResult {
  ok: boolean
  message: string
}

const results = ref<(TestResult | null)[]>([null, null, null])

const simulatedResults = [
  { ok: true, message: '✓ 左右声道平衡良好，音量差小于1dB，距离差小于2cm' },
  { ok: false, message: '⚠️ 建议将左音箱向内旋转约15°，右音箱向内旋转约12°可获得最佳结像' },
  { ok: true, message: '✓ 音箱距后墙距离合适(约35cm)，低频响应自然' },
]

const runTest = (step: number) => {
  testing.value = true
  setTimeout(() => {
    results.value[step] = simulatedResults[step]
    testing.value = false
    currentStep.value = step + 1
  }, 2000)
}

const next = () => {
  router.push('/measure')
}

const back = () => {
  router.push('/connect')
}
</script>

<style scoped>
.placement-guide {
  width: 650px;
  max-width: 100%;
}

.guide-intro {
  text-align: center;
  margin-bottom: 20px;
}

.guide-intro p {
  font-size: 15px;
  color: rgba(255, 255, 255, 0.8);
  margin-bottom: 8px;
}

.tip {
  font-size: 13px !important;
  color: rgba(255, 255, 255, 0.5) !important;
}

.steps-container {
  display: flex;
  flex-direction: column;
  gap: 12px;
}

.placement-step {
  display: flex;
  gap: 20px;
  padding: 20px;
  opacity: 0.5;
  transition: all 0.3s ease;
}

.placement-step.active,
.placement-step.done {
  opacity: 1;
}

.step-number {
  width: 36px;
  height: 36px;
  border-radius: 50%;
  background: rgba(255, 255, 255, 0.1);
  display: flex;
  align-items: center;
  justify-content: center;
  font-weight: 600;
  flex-shrink: 0;
}

.placement-step.active .step-number {
  background: linear-gradient(135deg, #667eea 0%, #764ba2 100%);
}

.placement-step.done .step-number {
  background: rgba(34, 197, 94, 0.2);
  color: #22c55e;
}

.step-content h3 {
  font-size: 17px;
  font-weight: 600;
  margin-bottom: 12px;
}

.step-action p {
  font-size: 14px;
  color: rgba(255, 255, 255, 0.7);
  margin-bottom: 16px;
  line-height: 1.6;
}

.diagram {
  display: flex;
  align-items: center;
  justify-content: space-around;
  padding: 24px;
  margin-bottom: 16px;
  font-size: 40px;
  position: relative;
}

.diagram-hint {
  position: absolute;
  bottom: 0;
  font-size: 12px;
  color: rgba(255,255,255,0.5);
  width: 100%;
  text-align: center;
}

.speaker.toe-in-good {
  transform: rotate(15deg);
}

.speaker.toe-in-good:last-of-type {
  transform: rotate(-15deg);
}

.listener {
  font-size: 50px;
}

.result .success {
  color: #22c55e;
  font-size: 14px;
}

.result .warning {
  color: #f59e0b;
  font-size: 14px;
}

.btn-small {
  padding: 8px 16px;
  font-size: 13px;
  margin-top: 8px;
}
</style>
