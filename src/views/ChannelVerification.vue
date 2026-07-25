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
                : '播放三段短音后，只在声音确实来自模型高亮音箱时确认。'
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

        <SpeakerLayout3D
          class="channel-model"
          :layout="layoutId"
          :active-channels="activeChannels"
          show-angles
          compact
        />
      </section>
    </div>
  </WizardLayout>
</template>

<script setup lang="ts">
import { computed, onMounted, ref } from 'vue'
import { useRouter } from 'vue-router'
import SpeakerLayout3D from '../components/SpeakerLayout3D.vue'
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
  if (outputChannel === null || outputChannel === undefined || !config.outputDeviceId) return
  playing.value = true
  playedCurrent.value = false
  mismatchMessage.value = ''
  errorMessage.value = ''
  try {
    await playChannelVerificationSignal(outputChannel, config.outputDeviceId)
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
</script>

<style scoped>
.channel-page { width: 760px; max-width: 100%; }
.verification-card { display: grid; grid-template-columns: minmax(0, 1fr) minmax(300px, .9fr); gap: 14px; align-items: start; }
.verification-copy { min-width: 0; padding: 20px; border: 1px solid #e5e5e7; border-radius: 16px; background: #fff; }
.eyebrow { color: #0066cc; font-size: 10px; font-weight: 700; letter-spacing: .65px; text-transform: uppercase; }
h2 { margin: 7px 0; color: #1d1d1f; font-size: 21px; }
p { margin: 0; color: #6e6e73; line-height: 1.5; }
.progress { height: 5px; margin: 14px 0; overflow: hidden; border-radius: 999px; background: #e8e8ed; }
.progress span { display: block; height: 100%; border-radius: inherit; background: #0066cc; transition: width .2s ease; }
.channel-status { display: grid; grid-template-columns: repeat(2, 1fr); gap: 7px; }
.channel-status button { min-width: 0; padding: 9px; border: 1px solid #e5e5e7; border-radius: 9px; background: #fafafc; color: #1d1d1f; text-align: left; cursor: pointer; }
.channel-status button.active { border-color: #0066cc; background: #f2f8ff; }
.channel-status button.verified { border-color: #80c990; background: #f5fbf7; }
.channel-status span { float: left; display: grid; place-items: center; width: 25px; height: 25px; margin-right: 8px; border-radius: 7px; background: #e8e8ed; color: #515154; font-size: 9px; font-weight: 800; }
.channel-status strong, .channel-status small { display: block; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.channel-status strong { font-size: 11px; }
.channel-status small { margin-top: 2px; color: #8e8e93; font-size: 9px; }
.actions { display: grid; grid-template-columns: 1fr 1fr; gap: 7px; margin-top: 14px; }
.actions .btn { min-width: 0; padding-inline: 10px; }
.mismatch-button { grid-column: 1 / -1; justify-self: start; padding: 4px 0; border: 0; background: transparent; color: #9a6700; cursor: pointer; font-size: 11px; }
.mismatch-button:disabled { cursor: default; opacity: .45; }
.mismatch, .error { margin-top: 12px; font-size: 11px; }
.mismatch { color: #8a4b08; }
.error { color: #b42318; }
.channel-model { min-width: 0; }
@media (max-width: 700px) {
  .verification-card { grid-template-columns: 1fr; }
}
@media (max-width: 460px) {
  .channel-status, .actions { grid-template-columns: 1fr; }
  .mismatch-button { grid-column: auto; }
}
</style>
