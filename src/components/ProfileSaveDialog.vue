<template>
  <dialog
    ref="dialogElement"
    class="profile-save-dialog"
    aria-labelledby="profile-save-title"
    aria-describedby="profile-save-hint"
    @cancel.prevent="requestClose"
    @click="handleBackdropClick"
  >
    <form class="dialog-surface" novalidate :aria-busy="busy" @submit.prevent="handleSubmit">
      <h2 id="profile-save-title">保存方案</h2>

      <p class="context-line" :title="`正在调整 ${contextSummary}`">
        <span class="context-prefix">正在调整</span>
        <span class="context-summary">{{ contextSummary }}</span>
      </p>

      <label class="field-label" for="profile-save-name">方案名称</label>
      <input
        id="profile-save-name"
        ref="nameInput"
        v-model="name"
        class="name-input"
        type="text"
        maxlength="48"
        autocomplete="off"
        autocapitalize="off"
        spellcheck="false"
        placeholder="例如：客厅电视 5.1"
        :disabled="busy || !!pendingActivation"
        :aria-invalid="hintIsError ? 'true' : 'false'"
        aria-describedby="profile-save-hint"
        @input="handleNameInput"
      >

      <p
        id="profile-save-hint"
        class="dialog-hint"
        :class="{ error: hintIsError }"
        :role="hintIsAlert ? 'alert' : 'status'"
        aria-live="polite"
      >
        {{ visibleHint }}
      </p>

      <label class="apply-option" :class="{ disabled: busy || !!pendingActivation }">
        <input
          v-model="applyAfterSave"
          type="checkbox"
          :disabled="busy || !!pendingActivation"
        >
        <span>保存后立即应用</span>
      </label>

      <footer class="dialog-actions">
        <button
          type="button"
          class="btn-cancel"
          :disabled="busy || completed"
          @click="requestClose"
        >
          {{ pendingActivation ? '稍后应用' : '取消' }}
        </button>
        <button
          type="submit"
          class="btn-primary"
          :disabled="!canPrimary"
        >
          {{ primaryLabel }}
        </button>
      </footer>
    </form>
  </dialog>
</template>

<script setup lang="ts">
import { computed, nextTick, onMounted, onUnmounted, ref } from 'vue'
import {
  applySavedProfile,
  getOutputDevices,
  listSavedProfiles,
  saveCurrentProfile,
  type CalibrationResult,
  type SavedProfile,
  type SavedProfileSummary,
  type UpmixConfig,
} from '../services/backend'
import { platformCapabilities } from '../stores/platform'
import {
  activeProfileId,
  activeProfileName,
  calibrationResult,
  config,
  correctionEnabled,
  currentGraphicEqBands,
  loadedProfileId,
  loadedProfileName,
  measurementSession,
} from '../stores/tuning'

const emit = defineEmits<{
  close: []
  saved: [activate: boolean]
}>()

const MAX_NAME_LENGTH = 48

// This dialog edits the object that was open when it mounted. Freeze all save
// inputs so later profile loads or reactive store changes cannot alter them.
const snapshotProfileId = loadedProfileId.value
const snapshotProfileName = loadedProfileName.value.trim()
const snapshotOutputDeviceId = config.outputDeviceId
const snapshotCorrection = calibrationResult.value
  ? cloneCalibrationResult(calibrationResult.value)
  : null
const snapshotEqBands = currentGraphicEqBands()
const snapshotSessionChannelNames = (
  snapshotCorrection
  && measurementSession.value?.id === snapshotCorrection.session_id
)
  ? measurementSession.value.channels.map((channel) => channel.apo_channel)
  : null
const snapshotConfig = {
  deviceType: config.deviceType,
  listeningMode: config.listeningMode,
  upmixEnabled: config.upmixEnabled,
  upmixMode: config.upmixMode,
  upmixCenterGain: config.upmixCenterGain,
  upmixSurroundGain: config.upmixSurroundGain,
  upmixAmbience: config.upmixAmbience,
  upmixLfeEnabled: config.upmixLfeEnabled,
  upmixHfRestoreEnabled: config.upmixHfRestoreEnabled,
  supportsUpmix: platformCapabilities.supports_system_upmix,
}

const dialogElement = ref<HTMLDialogElement | null>(null)
const nameInput = ref<HTMLInputElement | null>(null)
const name = ref(snapshotProfileName || defaultProfileName())
const applyAfterSave = ref(true)
const existingProfiles = ref<SavedProfileSummary[]>([])
const outputDeviceName = ref('')
const profileOutputDeviceName = ref('')
const outputSampleRate = ref(48_000)
const busy = ref(false)
const busyAction = ref<'save' | 'activate' | null>(null)
const completed = ref(false)
const errorMessage = ref('')
const pendingActivation = ref<SavedProfile | null>(null)

let disposed = false
let deviceLookup: Promise<void> = Promise.resolve()
let profileLookup: Promise<void> = Promise.resolve()

const trimmedName = computed(() => name.value.trim())
const validationError = computed(() => {
  if (!trimmedName.value) return '请输入方案名称'
  if (Array.from(trimmedName.value).length > MAX_NAME_LENGTH) {
    return '方案名称最多 48 个字符'
  }
  if (/[\u0000-\u001f\u007f-\u009f]/.test(trimmedName.value)) {
    return '方案名称包含无效字符'
  }
  return ''
})
const isUpdating = computed(() => (
  !!snapshotProfileId
  && !!snapshotProfileName
  && !!trimmedName.value
  && normalizeName(trimmedName.value) === normalizeName(snapshotProfileName)
))
const nameConflict = computed(() => {
  if (!trimmedName.value) return null
  const candidate = normalizeName(trimmedName.value)
  return existingProfiles.value.find((profile) => (
    profile.id !== snapshotProfileId
    && normalizeName(profile.name) === candidate
  )) ?? null
})
const visibleHint = computed(() => {
  if (errorMessage.value) return errorMessage.value
  if (validationError.value) return validationError.value
  if (nameConflict.value) {
    return `已存在同名方案“${nameConflict.value.name}”，请更换名称，原方案不会被覆盖。`
  }
  if (isUpdating.value) return '名称未更改，将更新当前方案，不会新建副本。'
  if (snapshotProfileId) return '名称已更改，将另存新方案，原方案保留。'
  return '将创建新方案并保存当前调整。'
})
const hintIsError = computed(() => (
  !!errorMessage.value || !!validationError.value || !!nameConflict.value
))
const hintIsAlert = computed(() => !!errorMessage.value)
const canPrimary = computed(() => {
  if (busy.value || completed.value) return false
  if (pendingActivation.value) return true
  return !validationError.value && !nameConflict.value
})
const primaryLabel = computed(() => {
  if (busy.value) {
    return busyAction.value === 'activate' ? '正在应用…' : '正在保存…'
  }
  if (pendingActivation.value) return '重试应用'
  if (isUpdating.value) return '更新当前方案'
  if (snapshotProfileId) return '另存为新方案'
  return '保存方案'
})
const contextSummary = computed(() => (
  `${snapshotProfileName || '当前调整'} · ${outputDeviceLabel.value}`
))
const outputDeviceLabel = computed(() => {
  const base = (
    outputDeviceName.value
    || profileOutputDeviceName.value
    || snapshotOutputDeviceId
    || '未选择设备'
  )
  const layout = deviceTypeLabel(snapshotConfig.deviceType)
  if (!layout) return base
  if (base.toLowerCase().endsWith(layout.toLowerCase())) return base
  return `${base} · ${layout}`
})

function cloneCalibrationResult(value: CalibrationResult): CalibrationResult {
  return JSON.parse(JSON.stringify(value)) as CalibrationResult
}

function defaultProfileName(): string {
  return snapshotConfig.listeningMode === 'whole-room' ? '全屋背景音乐' : '主听音位'
}

function normalizeName(value: string): string {
  return value.trim().replace(/[A-Z]/g, (letter) => letter.toLowerCase())
}

function deviceTypeLabel(deviceType: typeof snapshotConfig.deviceType): string {
  switch (deviceType) {
    case '5.1':
    case '4.0':
    case '2.1':
      return deviceType
    case 'wired':
      return '2.0'
    case 'bluetooth-pc':
    case 'bluetooth-phone':
      return '蓝牙'
    default:
      return ''
  }
}

function snapshotUpmixConfig(sampleRate: number): UpmixConfig | null {
  if (
    !snapshotConfig.supportsUpmix
    || !snapshotConfig.upmixEnabled
    || (snapshotConfig.deviceType !== '4.0' && snapshotConfig.deviceType !== '5.1')
  ) return null
  const modeDefaults = {
    music: { centerFocus: 0.72, outputGain: -4 },
    cinema: { centerFocus: 0.90, outputGain: -5 },
    ambient: { centerFocus: 0.45, outputGain: -5 },
  }[snapshotConfig.upmixMode]
  return {
    sample_rate: sampleRate || 48_000,
    fft_size: 2048,
    mode: snapshotConfig.upmixMode,
    center_gain_db: snapshotConfig.upmixCenterGain,
    surround_gain_db: snapshotConfig.upmixSurroundGain,
    center_focus: modeDefaults.centerFocus,
    ambience: snapshotConfig.upmixAmbience,
    lfe_enabled: snapshotConfig.deviceType === '5.1' && snapshotConfig.upmixLfeEnabled,
    lfe_gain_db: -10,
    lfe_cutoff_hz: 100,
    output_gain_db: modeDefaults.outputGain,
    hf_restore_enabled: snapshotConfig.upmixHfRestoreEnabled,
  }
}

function readableError(error: unknown, fallback: string): string {
  if (error instanceof Error && error.message.trim()) return error.message
  if (typeof error === 'string' && error.trim()) return error
  return fallback
}

function handleNameInput() {
  errorMessage.value = ''
}

function handleBackdropClick(event: MouseEvent) {
  if (event.target === dialogElement.value) requestClose()
}

function handleSubmit() {
  if (pendingActivation.value) {
    void retryActivation()
    return
  }
  void performSave()
}

function requestClose() {
  if (busy.value || completed.value) return
  if (pendingActivation.value) {
    completed.value = true
    emit('saved', false)
    return
  }
  emit('close')
}

async function loadOutputDevice() {
  try {
    const devices = await getOutputDevices()
    if (disposed) return
    const selected = devices.find((device) => device.id === snapshotOutputDeviceId)
    if (!selected) return
    outputDeviceName.value = selected.name
    outputSampleRate.value = selected.sample_rate || 48_000
  } catch {
    // Saving can still bind the selected device ID if enumeration is unavailable.
  }
}

async function loadExistingProfiles() {
  try {
    const profiles = await listSavedProfiles()
    if (disposed) return
    existingProfiles.value = profiles
    const current = snapshotProfileId
      ? profiles.find((profile) => profile.id === snapshotProfileId)
      : null
    if (current?.output_device_name && !outputDeviceName.value) {
      profileOutputDeviceName.value = current.output_device_name
    }
  } catch {
    // The backend remains authoritative if the profile list is unavailable.
  }
}

async function applyAndFinish(profile: SavedProfile) {
  try {
    await applySavedProfile(profile.id)
  } catch (error) {
    pendingActivation.value = profile
    errorMessage.value = `方案已保存，但立即应用失败：${readableError(error, '系统音频后端不可用')}`
    return
  }
  pendingActivation.value = null
  correctionEnabled.value = true
  activeProfileId.value = profile.id
  activeProfileName.value = profile.name
  completed.value = true
  emit('saved', true)
}

async function performSave() {
  if (busy.value || pendingActivation.value || completed.value) return
  errorMessage.value = ''
  if (validationError.value || nameConflict.value) return
  if (!snapshotCorrection) {
    errorMessage.value = '没有可保存的校正结果'
    return
  }
  if (!snapshotOutputDeviceId) {
    errorMessage.value = '请先选择要绑定的输出设备'
    return
  }

  busy.value = true
  busyAction.value = 'save'
  try {
    await Promise.all([deviceLookup, profileLookup])
    if (completed.value) return

    const updateOriginal = isUpdating.value && !!snapshotProfileId
    let profile: SavedProfile
    try {
      profile = await saveCurrentProfile({
        name: trimmedName.value,
        output_device_id: snapshotOutputDeviceId,
        output_device_name: (
          outputDeviceName.value
          || profileOutputDeviceName.value
          || snapshotOutputDeviceId
        ),
        device_type: snapshotConfig.deviceType || 'unknown',
        upmix_config: snapshotUpmixConfig(outputSampleRate.value),
        user_eq: snapshotEqBands,
        mark_active: false,
        profile_id: updateOriginal ? snapshotProfileId : null,
        create_only: !updateOriginal,
        correction: snapshotCorrection,
        channel_names: snapshotSessionChannelNames,
      })
    } catch (error) {
      errorMessage.value = readableError(error, '无法保存方案，请稍后重试')
      void loadExistingProfiles()
      return
    }

    loadedProfileId.value = profile.id
    loadedProfileName.value = profile.name
    if (!applyAfterSave.value) {
      completed.value = true
      emit('saved', false)
      return
    }

    busyAction.value = 'activate'
    await applyAndFinish(profile)
  } finally {
    busy.value = false
    busyAction.value = null
  }
}

async function retryActivation() {
  if (busy.value || completed.value || !pendingActivation.value) return
  busy.value = true
  busyAction.value = 'activate'
  errorMessage.value = ''
  try {
    await applyAndFinish(pendingActivation.value)
  } finally {
    busy.value = false
    busyAction.value = null
  }
}

onMounted(async () => {
  const dialog = dialogElement.value
  if (dialog) {
    if (typeof dialog.showModal === 'function') {
      if (!dialog.open) {
        try {
          dialog.showModal()
        } catch {
          dialog.setAttribute('open', '')
        }
      }
    } else {
      dialog.setAttribute('open', '')
    }
  }

  deviceLookup = loadOutputDevice()
  profileLookup = loadExistingProfiles()

  await nextTick()
  const input = nameInput.value
  if (!input) return
  input.focus()
  if (snapshotProfileId) {
    const end = input.value.length
    input.setSelectionRange(end, end)
  } else {
    input.select()
  }
})

onUnmounted(() => {
  disposed = true
})
</script>

<style scoped>
.profile-save-dialog {
  position: fixed;
  inset: 0;
  width: min(464px, calc(100vw - 32px));
  max-width: none;
  max-height: calc(100vh - 32px);
  max-height: calc(100dvh - 32px);
  margin: auto;
  padding: 0;
  overflow: hidden;
  border: 1px solid #aebccf;
  border-radius: 10px;
  background: #f8f9fd;
  box-shadow:
    inset 0 0 0 1px rgba(255, 255, 255, .78),
    0 20px 48px rgba(18, 38, 64, .24),
    0 3px 10px rgba(18, 38, 64, .08);
  color: #172e48;
  font-family: -apple-system, BlinkMacSystemFont, "SF Pro Text", "Segoe UI Variable Text",
    "Segoe UI", "PingFang SC", "Hiragino Sans GB", "Microsoft YaHei UI", sans-serif;
  font-variant-numeric: tabular-nums;
  -webkit-font-smoothing: antialiased;
}

.profile-save-dialog::backdrop {
  background: rgba(18, 37, 58, .32);
  backdrop-filter: blur(1.5px);
}

.profile-save-dialog[open] {
  animation: dialog-enter 140ms cubic-bezier(.2, .72, .2, 1);
}

@keyframes dialog-enter {
  from {
    opacity: 0;
    transform: translateY(6px) scale(.99);
  }
  to {
    opacity: 1;
    transform: translateY(0) scale(1);
  }
}

.dialog-surface {
  display: flex;
  flex-direction: column;
  max-height: calc(100vh - 34px);
  max-height: calc(100dvh - 34px);
  margin: 0;
  padding: 16px 24px 18px;
  overflow-y: auto;
  border: 0;
  font: inherit;
}

h2 {
  margin: 0;
  color: #15283f;
  font-size: 22px;
  font-weight: 700;
  line-height: 28px;
  letter-spacing: 0;
}

.context-line {
  display: flex;
  align-items: baseline;
  min-width: 0;
  gap: 6px;
  margin: 6px 0 0;
  color: #66758a;
  font-size: 14px;
  line-height: 20px;
}

.context-prefix {
  flex: none;
}

.context-summary {
  min-width: 0;
  overflow: hidden;
  color: #3d5169;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.field-label {
  display: block;
  margin-top: 16px;
  color: #1f334b;
  font-size: 14px;
  font-weight: 600;
  line-height: 20px;
}

.name-input {
  display: block;
  width: 100%;
  height: 33px;
  margin-top: 4px;
  padding: 0 12px;
  border: 1px solid #c5d0e0;
  border-radius: 7px;
  outline: none;
  background: #fff;
  box-shadow: inset 0 1px 1px rgba(24, 48, 78, .03);
  color: #18293e;
  font-family: inherit;
  font-size: 15px;
  font-weight: 450;
  line-height: 31px;
  transition: border-color 120ms ease, box-shadow 120ms ease, background-color 120ms ease;
}

.name-input::placeholder {
  color: #95a3b5;
}

.name-input:hover:not(:disabled):not([aria-invalid="true"]) {
  border-color: #9fb0c6;
}

.name-input:focus,
.name-input:focus-visible {
  border-color: #075cff;
  outline: none;
  box-shadow: 0 0 0 2px rgba(7, 92, 255, .18);
}

.name-input[aria-invalid="true"] {
  border-color: #c64035;
}

.name-input[aria-invalid="true"]:focus,
.name-input[aria-invalid="true"]:focus-visible {
  border-color: #c64035;
  box-shadow: 0 0 0 2px rgba(198, 64, 53, .16);
}

.name-input:disabled {
  background: #eef2f7;
  color: #687b91;
  cursor: not-allowed;
}

.dialog-hint {
  min-height: 20px;
  margin: 5px 0 0;
  color: #66758a;
  font-size: 14px;
  line-height: 20px;
  overflow-wrap: anywhere;
}

.dialog-hint.error {
  color: #a52b22;
}

.apply-option {
  display: flex;
  align-items: center;
  align-self: flex-start;
  min-height: 20px;
  gap: 10px;
  margin-top: 12px;
  color: #22374f;
  font-size: 14px;
  line-height: 20px;
  cursor: pointer;
  user-select: none;
}

.apply-option.disabled {
  color: #7b899b;
  cursor: not-allowed;
}

.apply-option input {
  display: inline-grid;
  flex: none;
  width: 17px;
  height: 17px;
  margin: 0;
  padding: 0;
  place-content: center;
  appearance: none;
  -webkit-appearance: none;
  border: 1px solid #9caabd;
  border-radius: 4.5px;
  background: #fff;
  box-shadow: inset 0 1px 1px rgba(25, 48, 80, .05);
  cursor: inherit;
  transition: border-color 120ms ease, background-color 120ms ease, box-shadow 120ms ease;
}

.apply-option input::before {
  width: 4px;
  height: 8px;
  border-right: 1.8px solid #fff;
  border-bottom: 1.8px solid #fff;
  content: "";
  opacity: 0;
  transform: translateY(-1px) rotate(42deg);
}

.apply-option input:checked {
  border-color: #075cff;
  background: #075cff;
  box-shadow: 0 1px 2px rgba(7, 92, 255, .22);
}

.apply-option input:checked::before {
  opacity: 1;
}

.apply-option input:focus-visible {
  outline: 2px solid rgba(7, 92, 255, .38);
  outline-offset: 2px;
}

.apply-option input:disabled {
  border-color: #b9c4d3;
  background: #eef2f7;
  box-shadow: none;
}

.apply-option input:checked:disabled {
  border-color: #8aa8e8;
  background: #8aa8e8;
}

.dialog-actions {
  display: flex;
  align-items: center;
  justify-content: flex-end;
  gap: 10px;
  margin-top: 13px;
}

.btn-cancel,
.btn-primary {
  height: 33px;
  border-radius: 7px;
  font-family: inherit;
  font-size: 14px;
  font-weight: 600;
  line-height: 1;
  white-space: nowrap;
  transition:
    filter 140ms ease,
    border-color 140ms ease,
    background-color 140ms ease,
    box-shadow 140ms ease,
    opacity 140ms ease;
}

.btn-cancel {
  min-width: 74px;
  padding: 0 16px;
  border: 1px solid #d5deea;
  background: #f1f4f9;
  color: #223850;
}

.btn-cancel:hover:not(:disabled) {
  border-color: #c0ccdc;
  background: #e8eef6;
}

.btn-primary {
  min-width: 122px;
  padding: 0 12px;
  border: 1px solid rgba(0, 68, 218, .2);
  background: linear-gradient(180deg, #0d67ff 0%, #075cff 55%, #034ff2 100%);
  box-shadow:
    0 2px 5px rgba(7, 87, 255, .22),
    inset 0 1px 0 rgba(255, 255, 255, .2);
  color: #fff;
}

.btn-primary:hover:not(:disabled) {
  filter: brightness(1.04);
  box-shadow:
    0 3px 7px rgba(7, 87, 255, .27),
    inset 0 1px 0 rgba(255, 255, 255, .24);
}

.btn-cancel:disabled,
.btn-primary:disabled {
  cursor: not-allowed;
  opacity: .48;
  filter: saturate(.55);
  box-shadow: none;
}

@media (max-width: 520px) {
  .profile-save-dialog {
    width: calc(100vw - 24px);
  }

  .dialog-surface {
    padding: 16px 18px 18px;
  }

  .btn-cancel {
    min-width: 68px;
  }

  .btn-primary {
    min-width: 116px;
  }
}

@media (prefers-reduced-motion: reduce) {
  .profile-save-dialog[open] {
    animation: none;
  }

  .name-input,
  .apply-option input,
  .btn-cancel,
  .btn-primary {
    transition: none;
  }
}
</style>
