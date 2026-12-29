<template>
  <WizardLayout
    title="核对实际音箱声道"
    :current-step="channelVerificationStep()"
    :total-steps="wizardTotalSteps(config.deviceType, config.listeningMode)"
    :can-proceed="allVerified"
    next-text="继续：连接测量麦克风"
    @next="next"
    @back="back"
  >
    <div class="channel-page">
      <section class="verification-card">
        <div class="verification-copy">
          <span class="eyebrow">输出设备 · {{ selectedOutputName }}</span>
          <h2>{{ allVerified ? '实际声道顺序已确认' : currentTitle }}</h2>
          <p>
            {{
              allVerified
                ? '后续扫频将使用这个顺序逐声道播放。'
                : '逐声道播放短音，仅在声音来自高亮音箱时确认。'
            }}
          </p>
          <div class="progress">
            <span :style="{ width: `${progressPercent}%` }"></span>
          </div>
          <div class="channel-status" aria-label="声道核对进度">
            <button
              v-for="(channel, index) in channels"
              :key="channel.id"
              type="button"
              :class="{
                active: index === currentIndex && !allVerified,
                verified: isVerified(channel.outputChannel),
              }"
              :aria-current="index === currentIndex && !allVerified ? 'step' : undefined"
              :disabled="playing"
              @click="selectChannel(index)"
            >
              <span>{{ channel.shortLabel }}</span>
              <strong>{{ channel.label }}</strong>
              <small>{{ isVerified(channel.outputChannel) ? '已确认' : '待核对' }}</small>
            </button>
          </div>

          <div v-if="!allVerified" class="actions">
            <button
              type="button"
              class="btn btn-secondary"
              :disabled="playing"
              @click="playCurrent"
            >
              {{ playing ? '正在播放短音…' : playedCurrent ? '重新播放' : '播放当前声道' }}
            </button>
            <button
              type="button"
              class="btn btn-primary"
              :disabled="playing || !playedCurrent"
              @click="confirmCurrent"
            >
              声音来自高亮音箱
            </button>
            <button
              type="button"
              class="mismatch-button"
              :disabled="playing || !playedCurrent"
              @click="reportMismatch"
            >
              实际位置不一致
            </button>
          </div>

          <p v-if="mismatchMessage" class="mismatch" role="alert">
            {{ mismatchMessage }}
          </p>
          <p v-if="errorMessage" class="error" role="alert">{{ errorMessage }}</p>
        </div>

      </section>
    </div>
  </WizardLayout>
</template>

<script setup lang="ts">
import { computed, onMounted, ref } from 'vue'
import { useRouter } from 'vue-router'
import { useSpeakerScene } from '../stores/speakerScene'
import WizardLayout from '../components/WizardLayout.vue'
import {
  activeChannelsForSweep,
  layoutForDeviceType,
  speakerLayouts,
  type SpeakerPlacement,
} from '../models/speakerLayouts'
import {
  channelVerificationStep,
  wizardTotalSteps,
} from '../models/workflow'
import {
  getOutputDevices,
  playChannelVerificationSignal,
} from '../services/backend'
import { platformCapabilities } from '../stores/platform'
import {
  channelVerificationDeviceId,
  config,
  verifiedOutputChannels,
} from '../stores/tuning'

const router = useRouter()
const currentIndex = ref(0)
const playing = ref(false)
const playedCurrent = ref(false)
const mismatchMessage = ref('')
const errorMessage = ref('')
const selectedOutputName = ref('当前输出设备')
const layoutId = computed(() => layoutForDeviceType(config.deviceType))
const channels = computed<SpeakerPlacement[]>(() => (
  speakerLayouts[layoutId.value].speakers
    .filter((speaker) => speaker.outputChannel !== null)
    .sort((left, right) => left.outputChannel! - right.outputChannel!)
))
const currentChannel = computed(() => channels.value[currentIndex.value] ?? null)
const currentTitle = computed(() => (
  currentChannel.value
    ? `现在核对：${currentChannel.value.label}`
    : '准备核对音箱声道'
))
const allVerified = computed(() => (
  channels.value.length > 0
  && channels.value.every((channel) => isVerified(channel.outputChannel))
))
const progressPercent = computed(() => (
  verifiedOutputChannels.value.length / Math.max(1, channels.value.length) * 100
))
const activeChannels = computed(() => {
  const outputChannel = currentChannel.value?.outputChannel
  if (outputChannel === null || outputChannel === undefined || allVerified.value) return []
  return activeChannelsForSweep(layoutId.value, outputChannel)
})

function isVerified(outputChannel: number | null) {
  return outputChannel !== null && verifiedOutputChannels.value.includes(outputChannel)
}

function selectChannel(index: number) {
  currentIndex.value = index
  playedCurrent.value = false
  mismatchMessage.value = ''
  errorMessage.value = ''
}

async function playCurrent() {
  const outputChannel = currentChannel.value?.outputChannel
  if (playing.value || outputChannel === null || outputChannel === undefined || !config.outputDeviceId) return
  playing.value = true
  playedCurrent.value = false
  mismatchMessage.value = ''
  errorMessage.value = ''
  try {
    await playChannelVerificationSignal(outputChannel, config.outputDeviceId, channels.value.length)
    playedCurrent.value = true
  } catch (error) {
    errorMessage.value = error instanceof Error ? error.message : String(error)
  } finally {
    playing.value = false
  }
}

function confirmCurrent() {
  const outputChannel = currentChannel.value?.outputChannel
  if (outputChannel === null || outputChannel === undefined || !playedCurrent.value) return
  if (!verifiedOutputChannels.value.includes(outputChannel)) {
    verifiedOutputChannels.value = [...verifiedOutputChannels.value, outputChannel]
  }
  const nextIndex = channels.value.findIndex(
    (channel) => !isVerified(channel.outputChannel),
  )
  if (nextIndex >= 0) currentIndex.value = nextIndex
  playedCurrent.value = false
  mismatchMessage.value = ''
}

function reportMismatch() {
  mismatchMessage.value = platformCapabilities.platform === 'windows'
    ? '请打开 Windows 扬声器设置，修正声道布局或线缆后再播放；软件不会自动交换错误的物理声道。'
    : '请在“音频 MIDI 设置”中修正扬声器配置或线缆后再播放；软件不会自动交换错误的物理声道。'
}

onMounted(async () => {
  if (!config.outputDeviceId || channelVerificationDeviceId.value !== config.outputDeviceId) {
    verifiedOutputChannels.value = []
    channelVerificationDeviceId.value = config.outputDeviceId
  }
  const firstUnverified = channels.value.findIndex(
    (channel) => !isVerified(channel.outputChannel),
  )
  currentIndex.value = firstUnverified >= 0 ? firstUnverified : 0
  try {
    const devices = await getOutputDevices()
    selectedOutputName.value = devices.find(
      (device) => device.id === config.outputDeviceId,
    )?.name ?? config.outputDeviceId ?? '当前输出设备'
  } catch {
    selectedOutputName.value = config.outputDeviceId ?? '当前输出设备'
  }
})

const next = () => {
  if (allVerified.value) router.push('/connect')
}
const back = () => router.push('/device')
useSpeakerScene(() => ({ layout: layoutId.value, activeChannels: activeChannels.value, showAngles: true }))
</script>

<style scoped>
.channel-page {
  width: 760px;
  max-width: 100%;
  color: var(--metro-text, #102a43);
}

.verification-card {
  display: block;
}

.verification-copy {
  min-width: 0;
  padding: 0;
  border: 0;
  border-radius: 0;
  background: transparent;
}

.eyebrow {
  display: block;
  color: var(--metro-accent, #0a64c8);
  font-size: 10.5px;
  font-weight: 750;
  letter-spacing: .06em;
  text-transform: uppercase;
}

h2 {
  margin: 6px 0;
  color: var(--metro-text, #102a43);
  font-size: 20px;
  font-weight: 650;
  line-height: 1.3;
}

p {
  margin: 0;
  color: var(--metro-muted, #526a82);
  font-size: 12.5px;
  line-height: 1.55;
}

.progress {
  height: 4px;
  margin: 12px 0 14px;
  overflow: hidden;
  border-radius: 0;
  background: #dbe5ef;
}

.progress span {
  display: block;
  height: 100%;
  border-radius: 0;
  background: var(--metro-accent, #0a64c8);
  transition: width 200ms ease;
}

.channel-status {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: 1px;
  overflow: hidden;
  border: 1px solid var(--metro-border, #c5d2e0);
  background: var(--metro-border, #c5d2e0);
}

.channel-status button {
  display: grid;
  grid-template-columns: 26px minmax(0, 1fr);
  grid-template-rows: auto auto;
  column-gap: 8px;
  align-items: center;
  min-width: 0;
  min-height: 52px;
  padding: 7px 8px;
  border: 0;
  border-radius: 0;
  background: var(--metro-surface, #fff);
  color: var(--metro-text, #102a43);
  text-align: left;
  cursor: pointer;
}

.channel-status button:hover:not(:disabled) {
  background: #f2f7fc;
}

.channel-status button:disabled {
  cursor: default;
  opacity: .78;
}

.channel-status button.active {
  background: #e7f1fb;
  box-shadow: inset 3px 0 0 var(--metro-accent, #0a64c8);
}

.channel-status button.verified {
  background: #edf7f1;
}

.channel-status span {
  grid-row: 1 / 3;
  display: grid;
  place-items: center;
  width: 26px;
  height: 26px;
  margin: 0;
  border-radius: 0;
  background: #e6edf5;
  color: #274a6a;
  font-size: 9px;
  font-weight: 800;
}

.channel-status button.active span {
  background: var(--metro-accent, #0a64c8);
  color: #fff;
}

.channel-status button.verified span {
  background: #0f7a4a;
  color: #fff;
}

.channel-status strong,
.channel-status small {
  grid-column: 2;
  display: block;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.channel-status strong {
  font-size: 11.5px;
  font-weight: 650;
}

.channel-status small {
  margin-top: 1px;
  color: #587086;
  font-size: 10px;
}

.actions {
  display: grid;
  grid-template-columns: 1fr 1fr;
  gap: 8px;
  margin-top: 12px;
}

.actions .btn {
  min-width: 0;
  padding: 8px 9px;
  font-size: 12px;
  line-height: 1.25;
  white-space: normal;
}

.mismatch-button {
  grid-column: 1 / -1;
  justify-self: start;
  padding: 5px 0;
  border: 0;
  border-radius: 0;
  background: transparent;
  color: #795207;
  cursor: pointer;
  font-size: 11px;
}

.mismatch-button:hover:not(:disabled) {
  color: #9b6600;
  text-decoration: underline;
}

.mismatch-button:disabled {
  cursor: default;
  opacity: .45;
}

.mismatch,
.error {
  margin-top: 10px;
  font-size: 11.5px;
  line-height: 1.5;
}

.mismatch {
  color: #795207;
}

.error {
  color: #b42318;
}
</style>
