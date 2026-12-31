<template>
  <WizardLayout
    class="placement-guide"
    :class="{
      'placement-result': isResultState,
      'placement-passed': testStatus === 'passed',
      'placement-warning': testStatus === 'warning',
      'placement-failed': testStatus === 'failed',
    }"
    title="新建测量"
    variant="device-first"
    :current-step="placementStep(config.deviceType)"
    :total-steps="wizardTotalSteps(config.deviceType, config.listeningMode)"
    :can-proceed="canProceed"
    next-text="下一步"
    @next="next"
    @back="back"
  >
    <template #footer-leading>
      <div class="placement-footer-status">
        <span
          class="placement-mic-status"
          :class="microphoneStatusClass"
          role="status"
          aria-live="polite"
        >
          <svg
            class="placement-mic-icon"
            viewBox="0 0 18 18"
            aria-hidden="true"
            focusable="false"
          >
            <g v-if="microphoneStatusClass === 'is-ready'">
              <circle cx="9" cy="9" r="8.5" fill="currentColor" />
              <path
                d="m5.2 9.3 2.5 2.5 5.1-5.3"
                fill="none"
                stroke="#fff"
                stroke-width="1.9"
                stroke-linecap="round"
                stroke-linejoin="round"
              />
            </g>
            <circle v-else cx="9" cy="9" r="4.5" fill="currentColor" />
          </svg>
          <span>{{ microphoneStatusLabel }}</span>
        </span>

        <label v-if="testStatus === 'warning'" class="keep-placement">
          <input v-model="continueWithWarning" type="checkbox">
          <span>保留当前摆位</span>
        </label>
      </div>
    </template>

    <div class="placement-overlay">
      <template v-if="isResultState">
        <header class="placement-result-intro" aria-live="polite">
          <h1>音箱摆位与距离</h1>
          <h2>{{ resultHeadline }}</h2>
          <p v-if="resultHint">{{ resultHint }}</p>
        </header>

        <div class="placement-result-bottom">
          <p v-if="errorMessage" class="error" role="alert">{{ errorMessage }}</p>

          <div
            v-if="focusedPair"
            class="result-metrics"
            aria-label="摆位与距离联合测试结果"
          >
            <div class="result-metric">
              <span>{{ focusedPair.label }}电平差</span>
              <strong>{{ focusedPairLevel }}</strong>
            </div>
            <div class="result-metric">
              <span>{{ focusedPair.label }}到达时间差</span>
              <strong>{{ focusedPairArrival }}</strong>
            </div>
          </div>

          <button
            type="button"
            class="placement-primary result-retry"
            :disabled="testing"
            @click="runJointTest"
          >
            <svg
              class="reset-icon"
              viewBox="0 0 24 24"
              aria-hidden="true"
              focusable="false"
            >
              <path d="M20 11a8 8 0 1 0-2.3 6.3" />
              <path d="M20 4.6v6.3h-6.3" />
            </svg>
            <span>{{ resultActionLabel }}</span>
          </button>
        </div>
      </template>

      <template v-else>
        <header class="placement-intro" :class="{ 'is-running': testing }">
          <h1>音箱摆位与距离</h1>
          <ol
            v-if="testing"
            class="joint-steps"
            aria-label="联合测量阶段"
          >
            <li
              class="joint-step"
              :class="`is-${jointStepStates.distance}`"
              :aria-current="jointStepStates.distance === 'active' ? 'step' : undefined"
            >
              <span class="joint-step-icon" aria-hidden="true">
                <svg viewBox="0 0 24 24" focusable="false">
                  <path
                    v-if="jointStepStates.distance === 'done'"
                    d="m6.2 12.2 3.7 3.7 7.7-8.2"
                  />
                  <template v-else>
                    <circle cx="6.2" cy="15.5" r="1.6" />
                    <circle cx="17.8" cy="8.5" r="1.6" />
                    <path d="m7.6 14.6 8.8-5.2" />
                  </template>
                </svg>
              </span>
              <span class="joint-step-label">距离与到达时间</span>
            </li>
            <li
              class="joint-step-line"
              :class="{ 'is-complete': jointStepStates.distance === 'done' }"
              aria-hidden="true"
            ></li>
            <li
              class="joint-step"
              :class="`is-${jointStepStates.sweep}`"
              :aria-current="jointStepStates.sweep === 'active' ? 'step' : undefined"
            >
              <span class="joint-step-icon" aria-hidden="true">
                <svg viewBox="0 0 24 24" focusable="false">
                  <path
                    v-if="jointStepStates.sweep === 'done'"
                    d="m6.2 12.2 3.7 3.7 7.7-8.2"
                  />
                  <template v-else>
                    <path d="M4 9.5h2.6L10.5 6v12l-3.9-3.5H4Z" />
                    <path d="M14 9c1.5 1.7 1.5 4.3 0 6" />
                    <path d="M17.4 6.8c3 2.9 3 7.5 0 10.4" />
                  </template>
                </svg>
              </span>
              <span class="joint-step-label">摆位检查</span>
            </li>
          </ol>
          <p>{{ introSubtitle }}</p>
        </header>

        <div class="placement-bottom" :class="{ 'is-testing': testing }">
          <template v-if="testing">
            <div class="joint-progress-panel">
              <div class="joint-progress-head" role="status" aria-live="polite">
                <strong>{{ progressHeading }}</strong>
                <span v-if="progressMeta">{{ progressMeta }}</span>
              </div>
              <div
                class="joint-progress-segments"
                :style="progressStyle"
                role="progressbar"
                aria-label="联合测量进度"
                aria-valuemin="0"
                aria-valuemax="100"
                :aria-valuenow="Math.round(progressValue * 100)"
              >
                <span
                  v-for="index in progressSegmentCount"
                  :key="index"
                  class="joint-progress-segment"
                >
                  <i :style="{ width: `${progressSegmentFills[index - 1] ?? 0}%` }"></i>
                </span>
              </div>
            </div>

            <p
              v-if="stopRequested"
              class="placement-stop-note"
              role="status"
              aria-live="polite"
            >
              当前测量段结束后停止
            </p>

            <button
              type="button"
              class="placement-stop"
              :disabled="stopRequested"
              @click="stopJointTest"
            >
              <svg viewBox="0 0 24 24" aria-hidden="true" focusable="false">
                <rect x="6.5" y="6.5" width="11" height="11" rx="1.2" />
              </svg>
              <span>{{ stopRequested ? '正在停止…' : '停止测量' }}</span>
            </button>
          </template>

          <template v-else>
            <p v-if="stopNoticeMessage" class="placement-stop-note" role="status">
              {{ stopNoticeMessage }}
            </p>
            <ul class="placement-hints" aria-label="联合测量前检查提示">
              <template v-for="(hint, index) in placementHints" :key="hint.id">
                <li class="placement-hint">
                  <svg viewBox="0 0 24 24" aria-hidden="true" focusable="false">
                    <template v-if="hint.id === 'ear'">
                      <path d="M5.5 8.5a6.5 6.5 0 1 1 13 0c0 6-6 6-6 10a3.5 3.5 0 1 1-7 0" />
                      <path d="M14.5 8.5a2.5 2.5 0 0 0-5 0v1a2 2 0 1 1 0 4" />
                    </template>
                    <template v-else-if="hint.id === 'speaker'">
                      <path d="M3.4 9.4v5.2h3.3l4.2 3.3V6.1L6.7 9.4H3.4Z" />
                      <path d="M14.2 9.1c1.3 1.6 1.3 4.2 0 5.8" />
                      <path d="M17.2 6.6c3 3 3 7.8 0 10.8" />
                    </template>
                    <template v-else>
                      <circle cx="12" cy="12" r="8.4" />
                      <path d="M13.7 10.6 16 6.8" />
                    </template>
                  </svg>
                  <span>{{ hint.label }}</span>
                </li>
                <li
                  v-if="index < placementHints.length - 1"
                  class="hint-divider"
                  aria-hidden="true"
                ></li>
              </template>
            </ul>

            <button
              type="button"
              class="placement-primary"
              :disabled="testing"
              @click="runJointTest"
            >
              <svg
                class="play-icon"
                viewBox="0 0 24 24"
                aria-hidden="true"
                focusable="false"
              >
                <path d="M8 5.2v13.6L19 12 8 5.2Z" />
              </svg>
              <span>{{ primaryActionLabel }}</span>
            </button>
          </template>
        </div>
      </template>
    </div>
  </WizardLayout>
</template>

<script setup lang="ts">
import { computed, onMounted, onUnmounted, ref } from 'vue'
import { useRouter } from 'vue-router'
import WizardLayout from '../components/WizardLayout.vue'
import type { JointProgress, JointResult } from '../models/jointPlacement'
import {
  layoutForDeviceType,
  speakerLayouts,
  type SpeakerChannelId,
} from '../models/speakerLayouts'
import {
  placementStep,
  routeAfterDistance,
  routeBeforePlacement,
  wizardTotalSteps,
} from '../models/workflow'
import { runJointMeasurement } from '../services/jointMeasurement'
import { measurementPeer } from '../services/webrtc'
import { useSpeakerScene } from '../stores/speakerScene'
import { config } from '../stores/tuning'

type TestStatus = 'idle' | 'running' | 'passed' | 'warning' | 'failed'
type JointStepState = 'pending' | 'active' | 'done'

const AUDIO_FRESH_MS = 1_800
const WORKFLOW_PROGRESS_INTERVAL_MS = 250

const router = useRouter()
const testing = ref(false)
const testStatus = ref<TestStatus>('idle')
const errorMessage = ref('')
const stopNoticeMessage = ref('')
const jointResult = ref<JointResult | null>(null)
const jointProgress = ref<JointProgress | null>(null)
const completedStages = ref<JointProgress['stage'][]>([])
const continueWithWarning = ref(false)
const activeChannels = ref<SpeakerChannelId[]>([])
const stopRequested = ref(false)
const peerConnected = ref(false)
const peerMicrophoneReady = ref(false)
const audioReceived = ref(false)
const lastAudioAt = ref(0)
const freshnessClock = ref(Date.now())
let jointController: AbortController | null = null
let monitorActive = false
let freshnessTimer = 0
let workflowPublishTimer = 0
let lastWorkflowPublishAt = 0
let lastProgressPublishKey = ''
let disposeAudio: (() => void) | null = null
let disposeStatus: (() => void) | null = null
let disposeRemoteAction: (() => void) | null = null

const layoutId = computed(() => layoutForDeviceType(config.deviceType))
const layoutHasSubwoofer = computed(() => (
  speakerLayouts[layoutId.value].speakers.some((speaker) => speaker.kind === 'subwoofer')
))
const placementHints = computed(() => [
  {
    id: 'ear' as const,
    label: '高音单元与耳齐平',
  },
  {
    id: 'speaker' as const,
    label: '音箱前方无遮挡',
  },
  {
    id: 'dial' as const,
    label: layoutHasSubwoofer.value ? '暂不调节低音炮' : '保持音响设置不变',
  },
])

const isResultState = computed(() => (
  testStatus.value === 'passed'
  || testStatus.value === 'warning'
  || testStatus.value === 'failed'
))
const placementSummary = computed(() => {
  const result = jointResult.value
  if (
    !result
    || (testStatus.value !== 'passed' && testStatus.value !== 'warning')
  ) {
    return undefined
  }
  return result
})
const canProceed = computed(() => (
  !testing.value
  && (
    testStatus.value === 'passed'
    || (testStatus.value === 'warning' && continueWithWarning.value)
  )
))
const introSubtitle = computed(() => (
  testing.value
    ? '保持手机与音箱不动'
    : '手机固定在主听音位，保持安静'
))
const primaryActionLabel = '开始测试'
const resultActionLabel = computed(() => (
  testStatus.value === 'warning' ? '调整后重新测试' : '重新测试'
))
const focusedPair = computed(() => {
  const pairs = jointResult.value?.pairs ?? []
  return pairs.find((pair) => !pair.passed) ?? pairs[0] ?? null
})
const focusedPairAvailable = computed(() => {
  const pair = focusedPair.value
  if (!pair) return false
  const measured = new Set(jointResult.value?.speakers.map((speaker) => speaker.id) ?? [])
  return measured.has(pair.left) && measured.has(pair.right)
})
const focusedPairLevel = computed(() => (
  focusedPair.value && focusedPairAvailable.value
    ? formatMetricValue(focusedPair.value.levelDifferenceDb, 'dB')
    : '—'
))
const focusedPairArrival = computed(() => (
  focusedPair.value && focusedPairAvailable.value
    ? formatMetricValue(focusedPair.value.arrivalDifferenceMs, 'ms')
    : '—'
))
const measuredSpeakerCount = computed(() => (
  jointResult.value?.speakers.length ?? 0
))
const reviewSpeakerNames = computed(() => (
  jointResult.value?.speakers
    .filter((speaker) => speaker.needsCheck)
    .map((speaker) => speaker.label.replace(/音箱$/, ''))
  ?? []
))
const resultHeadline = computed(() => {
  if (testStatus.value === 'failed') return '测量未完成'
  const count = measuredSpeakerCount.value
  if (testStatus.value === 'passed') {
    return `已检查 ${count} 只音箱，均正常`
  }
  const names = reviewSpeakerNames.value
  const reviewText = names.length
    ? names.join('、')
    : focusedPair.value
      ? `${focusedPair.value.label}声道`
      : '异常声道'
  return `已检查 ${count} 只音箱，建议复核${reviewText}`
})
const resultHint = computed(() => {
  if (testStatus.value === 'warning') return '点击音箱查看建议'
  if (
    testStatus.value === 'passed'
    && jointResult.value?.speakers.some((speaker) => (
      speaker.trimDb < -0.05 || speaker.needsCheck
    ))
  ) {
    return '点击音箱查看建议'
  }
  return ''
})
const audioFresh = computed(() => (
  audioReceived.value
  && freshnessClock.value - lastAudioAt.value <= AUDIO_FRESH_MS
))
const microphoneStatusClass = computed(() => (
  peerConnected.value && peerMicrophoneReady.value && audioFresh.value
    ? 'is-ready'
    : 'is-waiting'
))
const microphoneStatusLabel = computed(() => {
  if (!peerConnected.value) return '等待手机连接'
  if (!peerMicrophoneReady.value) return '已连接，请在手机上允许麦克风'
  if (audioFresh.value) return '麦克风已就绪'
  if (audioReceived.value) return '等待实时音频'
  return '正在接收实时音频'
})

const progressValue = computed(() => {
  const value = jointProgress.value?.progress ?? 0
  return Number.isFinite(value) ? Math.min(1, Math.max(0, value)) : 0
})
const measuredChannelCount = computed(() => (
  speakerLayouts[layoutId.value].speakers
    .filter((speaker) => speaker.id !== 'subwoofer')
    .length
))
const progressSegmentCount = computed(() => {
  const stage = jointProgress.value?.stage
  if (stage === 'distance') return 3
  if (stage === 'sweep') return Math.max(1, measuredChannelCount.value)
  if (stage === 'analysis') return 1
  return 3
})
const progressStyle = computed(() => ({
  '--segment-count': String(progressSegmentCount.value),
}))
const progressSegmentFills = computed(() => {
  const scaled = progressValue.value * progressSegmentCount.value
  return Array.from({ length: progressSegmentCount.value }, (_, index) => (
    Math.min(100, Math.max(0, (scaled - index) * 100))
  ))
})
const progressMessageParts = computed(() => {
  const progress = jointProgress.value
  const stage = progress?.stage
  const fallback = stage === 'distance'
    ? '正在进行三轮距离测量'
    : stage === 'sweep'
      ? '正在进行主听音位逐声道扫频'
      : stage === 'analysis'
        ? '正在分析摆位与到达时间'
        : '正在准备联合测量'
  const rawMessage = progress?.message.trim() || fallback
  const roundMatch = rawMessage.match(/第\s*(\d+)\s*\/\s*(\d+)\s*轮/)
  const sweepMatch = stage === 'sweep'
    ? rawMessage.match(/[（(]\s*(\d+)\s*\/\s*(\d+)\s*[）)]/)
    : null
  const counterMatch = roundMatch ?? sweepMatch
  const heading = (
    counterMatch
      ? rawMessage.replace(counterMatch[0], '').replace(/^[\s·:：\-]+|[\s·:：\-]+$/g, '')
      : rawMessage
  ) || fallback

  let meta = roundMatch
    ? `第${roundMatch[1]}/${roundMatch[2]}轮`
    : sweepMatch
      ? `第${sweepMatch[1]}/${sweepMatch[2]}只`
      : ''
  if (!meta && stage === 'distance') {
    const round = Math.min(3, Math.max(1, Math.ceil(progressValue.value * 3)))
    meta = `第${round}/3轮`
  } else if (!meta && stage === 'sweep') {
    const total = Math.max(1, measuredChannelCount.value)
    const current = Math.min(total, Math.max(1, Math.ceil(progressValue.value * total)))
    meta = `第${current}/${total}只`
  } else if (!meta && stage === 'analysis') {
    meta = '正在生成结果'
  }
  return { heading, meta }
})
const progressHeading = computed(() => progressMessageParts.value.heading)
const progressMeta = computed(() => progressMessageParts.value.meta)
const jointStepStates = computed<Record<'distance' | 'sweep', JointStepState>>(() => {
  if (!testing.value) return { distance: 'pending', sweep: 'pending' }
  const stage = jointProgress.value?.stage
  const completed = completedStages.value
  if (stage === 'analysis') return { distance: 'done', sweep: 'done' }
  if (stage === 'sweep') {
    return {
      distance: 'done',
      sweep: completed.includes('sweep') || progressValue.value >= 1
        ? 'done'
        : 'active',
    }
  }
  if (stage === 'distance') {
    return {
      distance: completed.includes('distance') || progressValue.value >= 1
        ? 'done'
        : 'active',
      sweep: 'pending',
    }
  }
  return { distance: 'active', sweep: 'pending' }
})

function progressEndedCurrentSegment(progress: JointProgress) {
  return (
    progress.progress >= 1
    || progress.message.includes('已完成')
    || (progress.stage === 'sweep' && progress.activeChannels.length === 0)
  )
}

function recordProgress(progress: JointProgress) {
  const previous = jointProgress.value
  if (
    previous
    && previous.stage !== progress.stage
    && previous.stage !== 'analysis'
    && !completedStages.value.includes(previous.stage)
  ) {
    completedStages.value = [...completedStages.value, previous.stage]
  }
  if (
    progress.stage !== 'analysis'
    && progress.progress >= 1
    && !completedStages.value.includes(progress.stage)
  ) {
    completedStages.value = [...completedStages.value, progress.stage]
  }
  jointProgress.value = {
    ...progress,
    progress: Number.isFinite(progress.progress)
      ? Math.min(1, Math.max(0, progress.progress))
      : 0,
    activeChannels: [...progress.activeChannels],
  }
  activeChannels.value = [...progress.activeChannels]
  if (
    stopRequested.value
    && jointController
    && progressEndedCurrentSegment(progress)
  ) {
    jointController.abort()
  }
  scheduleProgressPublish()
}

async function runJointTest() {
  if (testing.value) return
  if (config.listeningMode === 'whole-room') {
    void router.replace('/measure')
    return
  }
  if (!config.outputDeviceId) {
    testStatus.value = 'failed'
    jointResult.value = null
    continueWithWarning.value = false
    stopNoticeMessage.value = ''
    errorMessage.value = '请返回设备选择页指定输出设备'
    publishMobileWorkflow()
    return
  }

  testing.value = true
  testStatus.value = 'running'
  errorMessage.value = ''
  stopNoticeMessage.value = ''
  jointResult.value = null
  jointProgress.value = null
  completedStages.value = []
  continueWithWarning.value = false
  stopRequested.value = false
  activeChannels.value = []
  clearWorkflowPublishTimer()
  lastWorkflowPublishAt = 0
  lastProgressPublishKey = ''
  const controller = new AbortController()
  jointController = controller
  publishMobileWorkflow()

  try {
    const result = await runJointMeasurement(controller.signal, recordProgress)
    if (controller.signal.aborted) {
      testStatus.value = 'idle'
      jointResult.value = null
      stopNoticeMessage.value = '已停止联合测量，可重新开始。'
      return
    }
    jointResult.value = result
    testStatus.value = result.passed ? 'passed' : 'warning'
  } catch (error) {
    if (controller.signal.aborted || isAbortError(error)) {
      testStatus.value = 'idle'
      jointResult.value = null
      stopNoticeMessage.value = '已停止联合测量，可重新开始。'
    } else {
      testStatus.value = 'failed'
      jointResult.value = null
      errorMessage.value = error instanceof Error ? error.message : String(error)
    }
  } finally {
    if (jointController === controller) jointController = null
    clearWorkflowPublishTimer()
    lastProgressPublishKey = ''
    testing.value = false
    stopRequested.value = false
    jointProgress.value = null
    completedStages.value = []
    activeChannels.value = []
    publishMobileWorkflow()
  }
}

function stopJointTest() {
  if (!testing.value || stopRequested.value || !jointController) return
  stopRequested.value = true
  const progress = jointProgress.value
  const canStopImmediately = (
    !progress
    || progress.stage === 'analysis'
    || progressEndedCurrentSegment(progress)
  )
  if (canStopImmediately) jointController.abort()
  publishMobileWorkflow()
}

const isAbortError = (error: unknown) => (
  error instanceof DOMException
    ? error.name === 'AbortError'
    : error instanceof Error && error.name === 'AbortError'
)
function formatMetricValue(value: number, unit: string) {
  return (
  Number.isFinite(value) ? `${Math.abs(value).toFixed(1)} ${unit}` : '—'
  )
}
const next = () => {
  if (!canProceed.value) return
  router.push(routeAfterDistance(config.deviceType, config.listeningMode))
}
const back = () => {
  if (testing.value) return
  router.push(routeBeforePlacement(config.deviceType))
}

function markAudioReceived() {
  if (!peerConnected.value || !peerMicrophoneReady.value) return
  const now = Date.now()
  audioReceived.value = true
  lastAudioAt.value = now
  freshnessClock.value = now
}

function startMonitor() {
  if (monitorActive) return
  try {
    measurementPeer.send({ type: 'start-monitor' })
    monitorActive = true
  } catch {
    monitorActive = false
  }
}

function checkAudioFreshness() {
  freshnessClock.value = Date.now()
}

function clearWorkflowPublishTimer() {
  if (!workflowPublishTimer) return
  window.clearTimeout(workflowPublishTimer)
  workflowPublishTimer = 0
}

function scheduleProgressPublish() {
  if (!testing.value) return
  const progress = jointProgress.value
  const key = progress
    ? [
        progress.stage,
        progress.message,
        Math.round(progress.progress * 1_000),
        progressMeta.value,
        progress.activeChannels.join(','),
      ].join('|')
    : 'preparing'
  if (key === lastProgressPublishKey) return
  lastProgressPublishKey = key
  const elapsed = Date.now() - lastWorkflowPublishAt
  if (elapsed >= WORKFLOW_PROGRESS_INTERVAL_MS) {
    publishMobileWorkflow()
    return
  }
  if (workflowPublishTimer) return
  workflowPublishTimer = window.setTimeout(() => {
    workflowPublishTimer = 0
    if (testing.value) publishMobileWorkflow()
  }, WORKFLOW_PROGRESS_INTERVAL_MS - elapsed)
}

function publishMobileWorkflow() {
  clearWorkflowPublishTimer()
  lastWorkflowPublishAt = Date.now()
  const warning = testStatus.value === 'warning'
  const primaryLabel = testing.value
    ? stopRequested.value
      ? '正在停止'
      : '停止测量'
    : warning
      ? '调整后重新测试'
      : isResultState.value
        ? '重新测试'
        : primaryActionLabel
  const focusSpeaker = jointResult.value?.speakers.find((speaker) => speaker.needsCheck)
  const nextLabel = config.deviceType === '2.1'
    ? '继续低音炮调节'
    : '继续正式测量'
  measurementPeer.publishWorkflow({
    stage: 'placement',
    eyebrow: `步骤 ${placementStep(config.deviceType)} · 摆位与距离`,
    title: testing.value
      ? progressHeading.value
      : isResultState.value
        ? resultHeadline.value
        : '手机保持在主听音位',
    instruction: testing.value
      ? stopRequested.value
        ? '当前测量段结束后停止，请保持设备不动。'
        : '请保持安静，不要移动手机或音箱。'
      : testStatus.value === 'passed'
        ? '摆位与到达时间均在允许范围内，可以继续。'
        : warning
          ? '请根据桌面端结果调整后重新测试，或保留当前摆位继续。'
          : testStatus.value === 'failed'
            ? errorMessage.value || '联合测量未完成，请检查设备后重新测试。'
            : '一次启动完成三轮测距与主位逐声道扫频。',
    placementHint: testing.value
      ? '手机固定在主听音位耳朵高度，麦克风朝上；测量期间不要移动手机或音箱。'
      : focusSpeaker?.details[0]
        ?? '确认高音单元接近耳朵高度、左右距墙和内倾角尽量对称、音箱前方没有遮挡。',
    levelMode: 'signal',
    busy: testing.value,
    ...(testing.value ? {
      progress: {
        current: progressValue.value,
        total: 1,
        label: progressMeta.value
          ? `${progressHeading.value} · ${progressMeta.value}`
          : progressHeading.value,
      },
    } : {}),
    actions: [
      {
        id: 'primary',
        label: primaryLabel,
        enabled: testing.value ? !stopRequested.value : true,
      },
      {
        id: 'next',
        label: warning ? '保留当前摆位并继续' : nextLabel,
        enabled: canProceed.value,
      },
      {
        id: 'back',
        label: '返回音量测试',
        enabled: !testing.value,
        kind: 'secondary',
      },
    ],
  })
}

onMounted(() => {
  if (config.listeningMode === 'whole-room') {
    void router.replace('/measure')
    return
  }
  disposeAudio = measurementPeer.onAudio(() => {
    markAudioReceived()
  })
  disposeRemoteAction = measurementPeer.onRemoteAction((action) => {
    if (action === 'primary') {
      if (testing.value) stopJointTest()
      else void runJointTest()
      return
    }
    if (action === 'next' && !testing.value) {
      if (testStatus.value === 'warning') continueWithWarning.value = true
      if (canProceed.value) next()
      return
    }
    if (action === 'back' && !testing.value) back()
  })
  disposeStatus = measurementPeer.onStatus((status) => {
    peerConnected.value = status.connected
    peerMicrophoneReady.value = status.microphoneReady
    if (!status.connected) {
      monitorActive = false
      audioReceived.value = false
      lastAudioAt.value = 0
      freshnessClock.value = Date.now()
      return
    }
    if (!status.microphoneReady) {
      monitorActive = false
      audioReceived.value = false
      lastAudioAt.value = 0
      freshnessClock.value = Date.now()
    }
    if (status.microphoneReady) startMonitor()
    publishMobileWorkflow()
  })
  freshnessTimer = window.setInterval(checkAudioFreshness, 200)
})

onUnmounted(() => {
  jointController?.abort()
  jointController = null
  clearWorkflowPublishTimer()
  if (freshnessTimer) window.clearInterval(freshnessTimer)
  freshnessTimer = 0
  if (monitorActive) {
    try { measurementPeer.send({ type: 'stop-monitor' }) } catch {}
    monitorActive = false
  }
  disposeAudio?.()
  disposeStatus?.()
  disposeRemoteAction?.()
})

function placementSceneState() {
  return {
    layout: layoutId.value,
    activeChannels: activeChannels.value,
    showAngles: true,
    placementHints: [],
    placementSummary: placementSummary.value,
  }
}

useSpeakerScene(placementSceneState)
</script>

<style scoped>
.placement-guide {
  --placement-blue: #0164fc;
  --placement-blue-hover: #0758df;
  --placement-ink: #102a43;
  --placement-muted: #526a82;
  --metro-accent: var(--placement-blue);
}

.placement-guide :deep(.device-first-pane) {
  width: 100%;
  max-width: none;
  height: 100%;
  padding: 0;
  overflow: visible;
  border-right: 0;
  background: transparent;
  pointer-events: none;
}

.placement-guide :deep(.first-step-header),
.placement-guide :deep(.first-step-footer) {
  border-color: #d2deed;
  background: #f6f9ff;
}

.placement-guide :deep(.first-step-footer .next-btn) {
  min-width: clamp(108px, 13.4vw, 184px);
  min-height: clamp(32px, 4vw, 55px);
  padding: 5px 18px;
  border-radius: 8px;
  background: var(--placement-blue);
  color: #fff;
  font-size: clamp(13.5px, 1.75vw, 20px);
  font-weight: 600;
  transition: background-color 140ms ease;
}

.placement-guide :deep(.first-step-footer .next-btn:hover:not(:disabled)) {
  background: var(--placement-blue-hover);
}

.placement-guide :deep(.first-step-footer .next-btn:disabled) {
  background: #b6c9ef;
  color: #fff;
  opacity: 1;
}

.placement-mic-status {
  display: inline-flex;
  align-items: center;
  gap: 9px;
  min-width: 0;
  color: #93600f;
  font-size: clamp(13px, 1.15vw, 16px);
  font-weight: 500;
  line-height: 1.35;
}

.placement-mic-status > span {
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.placement-mic-icon {
  flex: 0 0 auto;
  width: 17px;
  height: 17px;
  color: #eba138;
}

.placement-mic-status.is-ready {
  color: #1d7f3b;
}

.placement-mic-status.is-ready .placement-mic-icon {
  color: #16ad35;
}

.placement-footer-status {
  display: flex;
  width: 100%;
  min-width: 0;
  align-items: center;
  justify-content: space-between;
  gap: 16px;
}

.keep-placement {
  display: inline-flex;
  flex: none;
  align-items: center;
  gap: 8px;
  color: #30445c;
  font-size: clamp(13px, 1.7vw, 18px);
  font-weight: 500;
  line-height: 1.3;
  white-space: nowrap;
  cursor: pointer;
}

.keep-placement input {
  flex: none;
  width: 16px;
  height: 16px;
  margin: 0;
  accent-color: var(--placement-blue);
  cursor: pointer;
}

.placement-overlay {
  position: absolute;
  inset: 0;
  z-index: 1;
  color: var(--placement-ink);
  pointer-events: none;
}

.placement-intro {
  position: absolute;
  top: 15px;
  left: 50%;
  width: min(820px, calc(100% - 32px));
  transform: translateX(-50%);
  text-align: center;
}

.placement-intro h1 {
  margin: 0;
  color: var(--placement-ink);
  font-size: clamp(28px, 3.06vw, 30px);
  font-weight: 650;
  letter-spacing: 0;
  line-height: 1.18;
}

.placement-intro p {
  margin: 2px 0 0;
  color: var(--placement-muted);
  font-size: clamp(15px, 1.78vw, 24px);
  font-weight: 400;
  line-height: 1.45;
}

.placement-intro.is-running { top: 6px; }
.placement-intro.is-running h1 { font-size: 24px; }
.placement-intro.is-running p {
  font-size: 14px;
  margin-top: 4px;
}

.joint-steps {
  display: flex;
  align-items: center;
  justify-content: center;
  gap: clamp(8px, 1vw, 12px);
  margin: 5px 0 0;
  padding: 0;
  list-style: none;
}

.joint-step {
  display: inline-flex;
  align-items: center;
  gap: clamp(8px, 1vw, 10px);
  color: #7b8fa9;
  font-size: clamp(15px, 1.95vw, 18px);
  font-weight: 500;
  line-height: 1.3;
  white-space: nowrap;
  transition: color 160ms ease;
}

.joint-step-icon {
  display: grid;
  flex: none;
  width: 20px;
  height: 20px;
  place-items: center;
  border-radius: 6px;
  background: #d8e3f3;
  color: #7087a4;
  transition:
    background-color 160ms ease,
    color 160ms ease;
}

.joint-step-icon svg {
  width: 62%;
  height: 62%;
  fill: none;
  stroke: currentColor;
  stroke-width: 1.9;
  stroke-linecap: round;
  stroke-linejoin: round;
}

.joint-step.is-done {
  color: #23364d;
}

.joint-step.is-done .joint-step-icon {
  background: #dce8f4;
  color: #1f4f78;
}

.joint-step.is-active {
  color: var(--placement-blue);
  font-weight: 600;
}

.joint-step.is-active .joint-step-icon {
  background: var(--placement-blue);
  color: #fff;
}

.joint-step-line {
  flex: none;
  width: clamp(44px, 5.2vw, 70px);
  height: 1px;
  background: #cedaec;
  transition: background-color 160ms ease;
}

.joint-step-line.is-complete {
  background: #9dbdf6;
}

.placement-bottom {
  position: absolute;
  right: 0;
  bottom: 36px;
  left: 0;
  display: flex;
  flex-direction: column;
  align-items: center;
}

.placement-hints {
  display: flex;
  align-items: center;
  justify-content: center;
  gap: clamp(18px, 3.2vw, 45px);
  min-height: 28px;
  margin: 0;
  padding: 0;
  list-style: none;
  white-space: nowrap;
}

.placement-hint {
  display: inline-flex;
  align-items: center;
  gap: clamp(10px, 1.2vw, 17px);
  color: var(--placement-ink);
  font-size: clamp(13.5px, 1.78vw, 21px);
  font-weight: 500;
  line-height: 1.4;
}

.hint-divider {
  flex: none;
  width: 1px;
  height: 28px;
  background: #d5deeb;
}

.placement-hints svg {
  flex: none;
  width: 26px;
  height: 26px;
  fill: none;
  stroke: var(--placement-blue);
  stroke-width: 1.8;
  stroke-linecap: round;
  stroke-linejoin: round;
}

.placement-primary {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  gap: clamp(9px, 1.2vw, 16px);
  box-sizing: border-box;
  min-width: clamp(220px, 26.2vw, 360px);
  min-height: clamp(42px, 4.72vw, 65px);
  margin-top: 24px;
  padding: 0 24px;
  border: 0;
  border-radius: 8px;
  background: var(--placement-blue);
  color: #fff;
  font-family: inherit;
  font-size: clamp(16px, 2.17vw, 30px);
  font-weight: 600;
  line-height: 1.2;
  white-space: nowrap;
  cursor: pointer;
  pointer-events: auto;
  transition: background-color 140ms ease;
}

.play-icon {
  flex: none;
  width: clamp(15px, 1.95vw, 20px);
  height: clamp(15px, 1.95vw, 20px);
  fill: none;
  stroke: currentColor;
  stroke-width: 1.8;
  stroke-linecap: round;
  stroke-linejoin: round;
}

.placement-primary:hover:not(:disabled) {
  background: var(--placement-blue-hover);
}

.placement-primary:active:not(:disabled) {
  background: var(--placement-blue-hover);
}

.placement-primary:focus-visible {
  outline: 2px solid var(--placement-blue);
  outline-offset: 3px;
}

.placement-primary:disabled {
  background: #a9c6f8;
  color: #fff;
  cursor: default;
  opacity: 1;
}

.placement-bottom.is-testing {
  bottom: 14px;
}

.joint-progress-panel {
  display: flex;
  flex-direction: column;
  width: clamp(540px, 67.5vw, 928px);
  max-width: calc(100% - 48px);
}

.joint-progress-head {
  display: flex;
  width: 100%;
  align-items: baseline;
  justify-content: space-between;
  gap: 20px;
  margin-bottom: 10px;
  color: var(--placement-ink);
}

.joint-progress-head strong {
  min-width: 0;
  overflow: hidden;
  font-size: clamp(17px, 2vw, 27px);
  font-weight: 500;
  line-height: 1.35;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.joint-progress-head span {
  flex: none;
  color: var(--placement-muted);
  font-size: clamp(14px, 1.65vw, 22px);
  font-variant-numeric: tabular-nums;
  font-weight: 400;
  line-height: 1.35;
}

.joint-progress-segments {
  display: grid;
  grid-template-columns: repeat(var(--segment-count, 3), minmax(0, 1fr));
  gap: clamp(6px, 0.8vw, 11px);
  width: 100%;
  height: clamp(7px, 0.75vw, 10px);
}

.joint-progress-segment {
  overflow: hidden;
  border-radius: 4px;
  background: #d3deee;
}

.joint-progress-segment i {
  display: block;
  height: 100%;
  border-radius: inherit;
  background: var(--placement-blue);
  transition: width 180ms ease;
}

.placement-stop-note {
  margin: 10px 0 0;
  color: var(--placement-muted);
  font-size: clamp(13px, 1.25vw, 15px);
  font-weight: 400;
  line-height: 1.4;
  text-align: center;
}

.placement-bottom:not(.is-testing) .placement-stop-note {
  margin: 0 0 14px;
}

.placement-stop {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  gap: clamp(9px, 1.3vw, 13px);
  box-sizing: border-box;
  min-width: clamp(136px, 14.8vw, 203px);
  min-height: clamp(38px, 4.2vw, 58px);
  margin-top: 15px;
  padding: 0 22px;
  border: 1px solid #a6b7d5;
  border-radius: 8px;
  background: #f9fbff;
  color: #26354f;
  font-family: inherit;
  font-size: clamp(15px, 1.75vw, 24px);
  font-weight: 500;
  line-height: 1.2;
  white-space: nowrap;
  cursor: pointer;
  pointer-events: auto;
  transition: border-color 140ms ease, background-color 140ms ease;
}

.placement-stop svg {
  flex: none;
  width: clamp(15px, 1.65vw, 20px);
  height: clamp(15px, 1.65vw, 20px);
  fill: currentColor;
  stroke: none;
}

.placement-stop:hover:not(:disabled) {
  border-color: #7d9dcc;
  background: #fff;
}

.placement-stop:focus-visible {
  outline: 2px solid var(--placement-blue);
  outline-offset: 3px;
}

.placement-stop:disabled {
  background: #f0f5fd;
  color: #71829c;
  cursor: default;
}

.placement-result-intro {
  position: absolute;
  top: 15px;
  left: 50%;
  width: min(820px, calc(100% - 32px));
  transform: translateX(-50%);
  text-align: center;
}

.placement-result-intro h1 {
  margin: 0;
  color: var(--placement-ink);
  font-size: clamp(28px, 3.06vw, 30px);
  font-weight: 650;
  letter-spacing: 0;
  line-height: 1.18;
}

.placement-result-intro h2 {
  display: flex;
  align-items: center;
  justify-content: center;
  margin: clamp(9px, 1.1vw, 15px) 0 0;
  color: var(--placement-ink);
  font-size: clamp(22px, 2.5vw, 23px);
  font-weight: 650;
  letter-spacing: 0;
  line-height: 1.14;
}

.placement-warning .placement-result-intro h2 { color: #713811; }
.placement-failed .placement-result-intro h2 { color: #a52a1e; }
.result-metrics { position: relative; }
.result-metrics::before {
  content: '';
  position: absolute;
  inset: 3px auto 3px 50%;
  width: 1px;
  background: #b6c9e7;
}
.placement-result-intro p {
  margin: clamp(6px, 0.8vw, 11px) 0 0;
  color: var(--placement-muted);
  font-size: clamp(14px, 1.78vw, 16px);
  font-weight: 400;
  line-height: 1.35;
}

.placement-result-bottom {
  position: absolute;
  right: 0;
  bottom: 16px;
  left: 0;
  display: flex;
  flex-direction: column;
  align-items: center;
}

.result-metrics {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, clamp(160px, 22.22vw, 300px)));
  column-gap: clamp(42px, 6.2vw, 90px);
  align-items: start;
}

.result-metric {
  min-width: 0;
  text-align: center;
}

.result-metric span {
  display: block;
  color: var(--placement-muted);
  font-size: clamp(14px, 1.85vw, 16px);
  font-weight: 400;
  line-height: 1.3;
}

.result-metric strong {
  display: block;
  margin-top: clamp(5px, 0.65vw, 8px);
  color: var(--placement-ink);
  font-size: clamp(26px, 3.25vw, 30px);
  font-variant-numeric: tabular-nums;
  font-weight: 650;
  line-height: 1.1;
  white-space: nowrap;
}

.result-retry {
  min-width: clamp(200px, 21.8vw, 300px);
  min-height: clamp(42px, 4.88vw, 44px);
  margin-top: clamp(14px, 2vw, 22px);
  padding: 0 24px;
  font-size: clamp(17px, 2.3vw, 20px);
}

.result-metrics + .result-retry {
  margin-top: 15px;
}

.placement-warning .result-retry,
.placement-failed .result-retry {
  min-width: clamp(220px, 26.9vw, 370px);
}

.reset-icon {
  flex: none;
  width: clamp(16px, 1.9vw, 20px);
  height: clamp(16px, 1.9vw, 20px);
  fill: none;
  stroke: currentColor;
  stroke-width: 1.8;
  stroke-linecap: round;
  stroke-linejoin: round;
}

.placement-passed .result-retry {
  border: 1px solid var(--placement-blue);
  background: #fff;
  color: var(--placement-blue);
}

.placement-passed .result-retry:hover:not(:disabled) {
  border-color: var(--placement-blue-hover);
  background: #f1f6ff;
  color: var(--placement-blue-hover);
}

.placement-passed .result-retry:active:not(:disabled) {
  background: #e7f1ff;
}

.placement-result-bottom .error {
  box-sizing: border-box;
  width: min(620px, calc(100% - 48px));
  margin: 0 0 14px;
  padding: 11px 15px;
  border: 1px solid #efc0ba;
  border-radius: 8px;
  background: #fff5f3;
  color: #a52a1e;
  font-size: 13px;
  line-height: 1.5;
  text-align: center;
}

@media (prefers-reduced-motion: reduce) {
  .joint-step,
  .joint-step-icon,
  .joint-step-line,
  .joint-progress-segment i {
    transition: none;
  }

  .placement-primary,
  .placement-stop,
  .placement-guide :deep(.first-step-footer .next-btn) {
    transition: none;
  }
}
</style>
