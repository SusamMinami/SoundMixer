<template>
  <WizardLayout
    class="channel-verification"
    title="新建测量"
    variant="device-first"
    :current-step="channelVerificationStep()"
    :total-steps="wizardTotalSteps(config.deviceType, config.listeningMode)"
    :can-proceed="allVerified"
    next-text="下一步"
    @next="next"
    @back="back"
  >
    <template #footer-leading>
      <span class="verification-count" role="status">
        已确认 {{ verifiedCount }}/{{ channels.length }}
      </span>
    </template>

    <div class="channel-overlay">
      <header class="verification-intro">
        <h1>{{ introTitle }}</h1>
        <p>{{ introDescription }}</p>
      </header>

      <p v-if="playing" class="playback-status" role="status" aria-live="polite">
        <span class="playing-bars" aria-hidden="true"><i></i><i></i><i></i></span>
        <span>正在播放短音…</span>
      </p>

      <p
        v-if="errorMessage || mismatchMessage || setupIssue"
        class="verification-alert"
        :class="{
          error: Boolean(errorMessage || setupIssue),
          'with-bar': Boolean(mismatchMessage) && !errorMessage && !setupIssue,
        }"
        role="alert"
      >
        {{ errorMessage || setupIssue || mismatchMessage }}
      </p>

      <section
        v-if="decisionReady"
        class="verification-bar"
        role="group"
        aria-label="确认发声位置"
      >
        <p class="verification-question" aria-live="polite">
          声音来自{{ selectedDisplayName }}吗？
        </p>
        <div class="verification-actions">
          <button type="button" class="verification-button replay-button" @click="replaySelected">
            <svg viewBox="0 0 24 24" aria-hidden="true">
              <path d="M4.5 2.5 21 12 4.5 21.5Z" />
            </svg>
            <span>重播</span>
          </button>
          <button type="button" class="verification-button mismatch-button" @click="reportMismatch">
            位置不符
          </button>
          <button type="button" class="verification-button confirm-button" @click="confirmSelected">
            确认位置
          </button>
        </div>
      </section>
    </div>
  </WizardLayout>
</template>

<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref } from 'vue'
import { useRouter } from 'vue-router'
import WizardLayout from '../components/WizardLayout.vue'
import {
  layoutForDeviceType,
  speakerLayouts,
  type SpeakerChannelId,
  type SpeakerPlacement,
} from '../models/speakerLayouts'
import {
  channelVerificationStep,
  wizardTotalSteps,
} from '../models/workflow'
import { playChannelVerificationSignal } from '../services/backend'
import { platformCapabilities } from '../stores/platform'
import { useSpeakerScene } from '../stores/speakerScene'
import {
  channelVerificationDeviceId,
  config,
  verifiedOutputChannels,
} from '../stores/tuning'

const router = useRouter()
const selectedSpeakerId = ref<SpeakerChannelId | null>(null)
const playedSpeakerId = ref<SpeakerChannelId | null>(null)
const playing = ref(false)
const mismatchMessage = ref('')
const errorMessage = ref('')
let playbackToken = 0

const layoutId = computed(() => layoutForDeviceType(config.deviceType))
const layoutSpeakers = computed(() => speakerLayouts[layoutId.value].speakers)
const channels = computed<SpeakerPlacement[]>(() => (
  layoutSpeakers.value
    .filter((speaker) => speaker.outputChannel !== null)
    .sort((left, right) => left.outputChannel! - right.outputChannel!)
))
const selectedSpeaker = computed(() => (
  layoutSpeakers.value.find((speaker) => speaker.id === selectedSpeakerId.value) ?? null
))
const selectedDisplayName = computed(() => (
  selectedSpeaker.value ? verificationDisplayName(selectedSpeaker.value) : '当前音箱'
))
const verifiedSpeakerIds = computed<SpeakerChannelId[]>(() => (
  layoutSpeakers.value
    .filter((speaker) => (
      speaker.outputChannel !== null
      && verifiedOutputChannels.value.includes(speaker.outputChannel)
    ))
    .map((speaker) => speaker.id)
))
const verifiedCount = computed(() => (
  channels.value.filter((channel) => isVerified(channel.outputChannel)).length
))
const allVerified = computed(() => (
  channels.value.length > 0
  && channels.value.every((channel) => isVerified(channel.outputChannel))
))
const setupIssue = computed(() => (
  config.outputDeviceId ? '' : '请先返回上一步选择 PCM 输出设备。'
))
const decisionReady = computed(() => (
  !playing.value
  && Boolean(selectedSpeaker.value)
  && playedSpeakerId.value === selectedSpeaker.value?.id
))
const introTitle = computed(() => (
  !channels.value.length
    ? '没有可试听的声道'
    : allVerified.value
      ? '全部声道已确认'
      : '点击音箱试听'
))
const introDescription = computed(() => (
  !channels.value.length
    ? '请返回上一步检查音响类型与输出设备。'
    : allVerified.value
      ? '点击“下一步”继续连接测量麦克风。'
      : '请先调低音量，再逐个确认发声位置。'
))

function isVerified(outputChannel: number | null) {
  return outputChannel !== null && verifiedOutputChannels.value.includes(outputChannel)
}

function verificationDisplayName(speaker: Pick<SpeakerPlacement, 'label'>) {
  return speaker.label.replace(/音箱$/, '')
}

async function activateSpeaker(speakerId: SpeakerChannelId) {
  if (playing.value) return
  const speaker = layoutSpeakers.value.find((item) => item.id === speakerId)
  if (!speaker) return

  selectedSpeakerId.value = speakerId
  playedSpeakerId.value = null
  mismatchMessage.value = ''
  errorMessage.value = ''

  const outputChannel = speaker.outputChannel
  if (!config.outputDeviceId) {
    errorMessage.value = '请先明确选择 PCM 输出设备；压缩源码场景不能逐声道直接试听。'
    return
  }
  if (outputChannel === null || outputChannel === undefined) {
    errorMessage.value = '此音箱没有独立输出声道；2.1 低音炮请在分频校准流程中测试。'
    return
  }

  const token = ++playbackToken
  playing.value = true
  try {
    await playChannelVerificationSignal(
      outputChannel,
      config.outputDeviceId,
      channels.value.length,
    )
    if (token !== playbackToken) return
    playedSpeakerId.value = speakerId
  } catch (error) {
    if (token !== playbackToken) return
    errorMessage.value = error instanceof Error ? error.message : String(error)
  } finally {
    if (token === playbackToken) playing.value = false
  }
}

function handleSpeakerActivate(speakerId: SpeakerChannelId) {
  void activateSpeaker(speakerId)
}

function replaySelected() {
  const speakerId = selectedSpeakerId.value
  if (!speakerId) return
  void activateSpeaker(speakerId)
}

function confirmSelected() {
  const speaker = selectedSpeaker.value
  const outputChannel = speaker?.outputChannel
  if (!speaker || !decisionReady.value || outputChannel === null || outputChannel === undefined) return
  if (!verifiedOutputChannels.value.includes(outputChannel)) {
    verifiedOutputChannels.value = [...verifiedOutputChannels.value, outputChannel]
  }
  selectedSpeakerId.value = null
  playedSpeakerId.value = null
  mismatchMessage.value = ''
  errorMessage.value = ''
}

function reportMismatch() {
  mismatchMessage.value = platformCapabilities.platform === 'windows'
    ? '请打开 Windows 扬声器设置，修正声道布局或线缆后再播放；软件不会自动交换错误的物理声道。'
    : '请在“音频 MIDI 设置”中修正扬声器配置或线缆后再播放；软件不会自动交换错误的物理声道。'
}

onMounted(() => {
  if (!config.outputDeviceId || channelVerificationDeviceId.value !== config.outputDeviceId) {
    verifiedOutputChannels.value = []
    channelVerificationDeviceId.value = config.outputDeviceId
  }
  selectedSpeakerId.value = null
  playedSpeakerId.value = null
  playing.value = false
  mismatchMessage.value = ''
  errorMessage.value = ''
})

onBeforeUnmount(() => {
  playbackToken += 1
})

const next = () => {
  if (allVerified.value) router.push('/connect')
}
const back = () => router.push('/device')

useSpeakerScene(() => ({
  layout: layoutId.value,
  showAngles: true,
  verificationMode: true,
  verificationSpeakerId: selectedSpeakerId.value,
  verifiedSpeakerIds: verifiedSpeakerIds.value,
  verificationBusy: playing.value,
  onSpeakerActivate: handleSpeakerActivate,
}))
</script>

<style scoped>
.channel-verification {
  --metro-accent: #0162fe;
  --metro-accent-hover: #0757df;
  --metro-accent-pressed: #0649bd;
  --verification-blue: #0162fe;
  --verification-bar-height: 62px;
}

.channel-verification :deep(.device-first-pane) {
  width: 100%;
  max-width: none;
  height: 100%;
  padding: 0;
  overflow: visible;
  border-right: 0;
  background: transparent;
  pointer-events: none;
}

.channel-verification :deep(.first-step-header),
.channel-verification :deep(.first-step-footer) {
  border-color: #d4deed;
  background: #f3f7fd;
}

.channel-verification :deep(.first-step-footer .next-btn) {
  border-radius: 6px;
}

.verification-count {
  display: inline-block;
  padding-left: 2px;
  color: var(--metro-text, #102a43);
  font-size: 14px;
  font-variant-numeric: tabular-nums;
  font-weight: 600;
  line-height: 1.3;
}

.channel-overlay {
  position: absolute;
  inset: 0;
  z-index: 1;
  pointer-events: none;
}

.verification-intro {
  position: absolute;
  top: 26px;
  left: 50%;
  width: min(720px, calc(100% - 32px));
  transform: translateX(-50%);
  text-align: center;
  pointer-events: none;
}

.verification-intro h1 {
  margin: 0;
  color: var(--metro-text, #102a43);
  font-size: 27px;
  font-weight: 650;
  letter-spacing: 0;
  line-height: 1.25;
}

.verification-intro p {
  margin: 6px 0 0;
  color: var(--metro-muted, #526a82);
  font-size: 14.5px;
  font-weight: 400;
  line-height: 1.45;
}

.verification-bar {
  position: absolute;
  bottom: 20px;
  left: 50%;
  display: flex;
  align-items: center;
  gap: 16px;
  width: min(760px, calc(100vw - 32px));
  min-height: var(--verification-bar-height);
  box-sizing: border-box;
  padding: 10px 14px;
  transform: translateX(-50%);
  border: 1px solid #cbd9e9;
  border-radius: 8px;
  background: rgba(249, 252, 255, 0.97);
  pointer-events: auto;
}

.verification-question {
  flex: 1 1 auto;
  min-width: 0;
  margin: 0;
  overflow: hidden;
  color: var(--metro-text, #102a43);
  font-size: 16px;
  font-weight: 600;
  line-height: 1.35;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.verification-actions {
  display: flex;
  flex: none;
  align-items: center;
  gap: 8px;
}

.verification-button {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  gap: 6px;
  height: 38px;
  padding: 0 15px;
  border: 1px solid #cbd7e4;
  border-radius: 6px;
  background: #fff;
  color: #294761;
  font-family: inherit;
  font-size: 14px;
  font-weight: 500;
  line-height: 1;
  white-space: nowrap;
  cursor: pointer;
  transition:
    background-color 140ms ease,
    border-color 140ms ease,
    color 140ms ease;
}

.verification-button:hover {
  border-color: #9ab5d4;
  background: #f1f7fd;
  color: var(--verification-blue);
}

.verification-button:focus-visible {
  outline: 2px solid var(--verification-blue);
  outline-offset: 2px;
}

.verification-button svg {
  flex: none;
  width: 16px;
  height: 16px;
  fill: none;
  stroke: currentColor;
  stroke-linecap: round;
  stroke-linejoin: round;
  stroke-width: 1.8;
}

.replay-button {
  padding-inline: 14px;
}

.mismatch-button {
  padding-inline: 10px;
  border-color: transparent;
  background: transparent;
  color: #5d7188;
}

.mismatch-button:hover {
  border-color: #e6d2ad;
  background: #fff7e8;
  color: #80550a;
}

.confirm-button {
  padding-inline: 21px;
  border-color: var(--verification-blue);
  background: var(--verification-blue);
  color: #fff;
  font-weight: 600;
}

.confirm-button:hover {
  border-color: var(--metro-accent-hover);
  background: var(--metro-accent-hover);
  color: #fff;
}

.playback-status {
  position: absolute;
  bottom: 20px;
  left: 50%;
  display: inline-flex;
  align-items: center;
  gap: 9px;
  min-height: 44px;
  margin: 0;
  padding: 0 15px;
  transform: translateX(-50%);
  border: 1px solid #cbd9e9;
  border-radius: 7px;
  background: rgba(249, 252, 255, 0.97);
  color: #294761;
  font-size: 13.5px;
  font-weight: 600;
  white-space: nowrap;
  pointer-events: none;
}

.playing-bars {
  display: inline-flex;
  align-items: center;
  gap: 3px;
  height: 15px;
}

.playing-bars i {
  width: 3px;
  height: 100%;
  border-radius: 2px;
  background: var(--verification-blue);
  transform-origin: center;
  animation: verification-level 0.72s ease-in-out infinite alternate;
}

.playing-bars i:nth-child(2) {
  animation-delay: 0.14s;
}

.playing-bars i:nth-child(3) {
  animation-delay: 0.28s;
}

@keyframes verification-level {
  from {
    transform: scaleY(0.35);
  }

  to {
    transform: scaleY(1);
  }
}

.verification-alert {
  position: absolute;
  bottom: 20px;
  left: 50%;
  width: fit-content;
  max-width: min(720px, calc(100vw - 32px));
  box-sizing: border-box;
  margin: 0;
  padding: 8px 12px;
  transform: translateX(-50%);
  border: 1px solid #e0c28a;
  border-radius: 6px;
  background: #fff8ea;
  color: #795207;
  font-size: 12.5px;
  line-height: 1.5;
  text-align: center;
  pointer-events: none;
}

.verification-alert.with-bar {
  bottom: calc(20px + var(--verification-bar-height) + 10px);
}

.verification-alert.error {
  border-color: #e4b6af;
  background: #fff3f1;
  color: #a1231b;
}

@media (prefers-reduced-motion: reduce) {
  .playing-bars i {
    animation: none;
    transform: scaleY(0.72);
  }

  .verification-button {
    transition: none;
  }
}

@media (max-width: 900px), (max-height: 760px) {
  .channel-verification {
    --verification-bar-height: 58px;
  }

  .verification-count {
    font-size: 13px;
  }

  .verification-intro {
    top: 18px;
  }

  .verification-intro h1 {
    font-size: 24px;
  }

  .verification-intro p {
    margin-top: 5px;
    font-size: 13.5px;
  }

  .verification-bar {
    bottom: 16px;
    gap: 12px;
    width: min(820px, calc(100vw - 32px));
    padding: 9px 12px;
  }

  .verification-question {
    font-size: 15px;
  }

  .verification-actions {
    gap: 7px;
  }

  .verification-button {
    height: 36px;
    padding: 0 13px;
    font-size: 13.5px;
  }

  .verification-button svg {
    width: 15px;
    height: 15px;
  }

  .replay-button {
    padding-inline: 12px;
  }

  .confirm-button {
    padding-inline: 18px;
  }

  .playback-status {
    bottom: 16px;
    min-height: 40px;
    padding: 0 13px;
    font-size: 13px;
  }

  .verification-alert {
    bottom: 16px;
    max-width: calc(100vw - 32px);
    padding: 7px 10px;
    font-size: 12px;
  }

  .verification-alert.with-bar {
    bottom: calc(16px + var(--verification-bar-height) + 9px);
  }
}
</style>
