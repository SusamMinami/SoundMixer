<template>
  <div class="welcome">
    <section>
      <span class="eyebrow">TUNING EXPERT</span>
      <button class="account-link" @click="router.push('/account')">
        {{ authStatus.display_name || authStatus.email }} · {{ isPro ? '专业版' : '免费版' }}
      </button>
      <h1>让音响适应你的房间</h1>
      <p class="lead">手机充当测量麦克风，自动生成安全的 PEQ 与混合相位 FIR 校正。</p>

      <div class="features">
        <article>
          <strong>硬件优先</strong>
          <span>先检查摆位、左右平衡和距墙距离，再用 DSP 处理剩余问题。</span>
        </article>
        <article>
          <strong>真实多点测量</strong>
          <span>五个听音位置分别采集左右声道，避免单点结果过度校正。</span>
        </article>
        <article>
          <strong>系统级生效</strong>
          <span>
            {{
              platformCapabilities.supports_system_eq_apply
                ? `${platformCapabilities.display_name} 已启用 ${platformCapabilities.audio_backend} 系统校正。`
                : `${platformCapabilities.display_name} 当前支持测量、预览与方案保存，系统校正尚未启用。`
            }}
          </span>
        </article>
      </div>

      <section v-if="hasResumableMeasurement" class="resume-session">
        <div>
          <span class="eyebrow">RECOVERED SESSION</span>
          <h2>继续上次未完成的测量</h2>
          <p>
            已恢复 {{ recoveredRecordCount }} 条声道记录
            <template v-if="failedMeasurements.length">
              ，其中 {{ failedMeasurements.length }} 条需要单独重测
            </template>
            。重新连接手机后会直接返回测量页。
          </p>
          <small v-if="measurementRecoveryUpdatedAt">
            最近保存：{{ formatDate(measurementRecoveryUpdatedAt) }}
          </small>
        </div>
        <button class="btn btn-primary" @click="resumeMeasurement">继续测量</button>
      </section>

      <section v-if="profiles.length || profileError" class="saved-profiles">
        <div class="profiles-heading">
          <div>
            <span class="eyebrow">SAVED PROFILES</span>
            <h2>选择以前保存的方案</h2>
          </div>
          <span>{{ profiles.length }} 个本地方案</span>
        </div>
        <div class="profile-list">
          <article
            v-for="profile in profiles"
            :key="profile.id"
            class="profile-item"
            :class="{ active: profile.active }"
          >
            <div>
              <strong>{{ profile.name }}</strong>
              <span>
                {{ profile.output_device_name }} ·
                {{ profile.listening_mode === 'whole-room' ? '全屋覆盖' : '固定听音位' }} ·
                {{ profile.channel_count }} 声道
              </span>
              <small>{{ formatDate(profile.updated_at) }}</small>
            </div>
            <div class="profile-actions">
              <button class="btn btn-secondary" :disabled="!isPro" @click="openProfile(profile.id)">查看</button>
              <button
                class="btn btn-primary"
                :disabled="
                  profileBusy === profile.id
                  || !isPro
                  || !platformCapabilities.supports_system_eq_apply
                "
                :title="
                  platformCapabilities.supports_system_eq_apply
                    ? ''
                    : `${platformCapabilities.display_name} 暂不支持系统级启用`
                "
                @click="activateProfile(profile.id)"
              >
                {{ profile.active ? '重新启用' : '启用' }}
              </button>
              <button class="delete-profile" title="删除方案" @click="removeProfile(profile.id)">删除</button>
            </div>
          </article>
        </div>
        <p v-if="profileError" class="profile-error">{{ profileError }}</p>
      </section>

      <div class="requirements">
        <strong>开始前</strong>
        <span>音响已连接电脑</span>
        <span>手机可访问配对地址</span>
        <span>房间保持安静</span>
      </div>

      <button class="btn btn-primary" @click="start">开始校准</button>
      <p v-if="!isPro" class="free-note">免费版可完成测量与结果预览，系统应用和命名方案需专业版。</p>
    </section>
  </div>
</template>

<script setup lang="ts">
import { computed, onMounted, ref } from 'vue'
import { useRouter } from 'vue-router'
import {
  applySavedProfile,
  deleteSavedProfile,
  listSavedProfiles,
  loadSavedProfile,
  type SavedProfile,
  type SavedProfileSummary,
} from '../services/backend'
import { authStatus, isPro } from '../stores/account'
import { platformCapabilities } from '../stores/platform'
import {
  activeProfileId,
  activeProfileName,
  calibrationResult,
  config,
  correctionEnabled,
  distanceCompensation,
  failedMeasurements,
  hasResumableMeasurement,
  loadedProfileId,
  loadedProfileName,
  measurementRecordResults,
  measurementRecoveryUpdatedAt,
  subwooferIntegration,
} from '../stores/tuning'

const router = useRouter()
const profiles = ref<SavedProfileSummary[]>([])
const profileError = ref('')
const profileBusy = ref('')
const start = () => router.push('/device')
const recoveredRecordCount = computed(
  () => Object.keys(measurementRecordResults.value).length,
)
const resumeMeasurement = () => router.push({ path: '/connect', query: { resume: '1' } })

async function refreshProfiles() {
  profileError.value = ''
  try {
    profiles.value = await listSavedProfiles()
    const active = profiles.value.find((profile) => profile.active)
    activeProfileId.value = active?.id ?? null
    activeProfileName.value = active?.name ?? ''
  } catch (error) {
    profileError.value = error instanceof Error ? error.message : String(error)
  }
}

function restoreProfileState(profile: SavedProfile, activated: boolean) {
  calibrationResult.value = profile.correction
  distanceCompensation.value = profile.correction.distance_compensation ?? null
  subwooferIntegration.value = null
  config.outputDeviceId = profile.output_device_id
  config.listeningMode = profile.listening_mode
  config.useMixedPhase = profile.correction.fir_channels.length > 0
  if (['wired', 'bluetooth-pc', 'bluetooth-phone', '2.1', '4.0', '5.1'].includes(profile.device_type)) {
    config.deviceType = profile.device_type as typeof config.deviceType
  }
  if (profile.upmix_config) {
    config.upmixEnabled = true
    config.upmixMode = profile.upmix_config.mode
    config.upmixCenterGain = profile.upmix_config.center_gain_db
    config.upmixSurroundGain = profile.upmix_config.surround_gain_db
    config.upmixAmbience = profile.upmix_config.ambience
    config.upmixLfeEnabled = profile.upmix_config.lfe_enabled
  } else {
    config.upmixEnabled = false
  }
  loadedProfileId.value = profile.id
  loadedProfileName.value = profile.name
  if (activated) {
    activeProfileId.value = profile.id
    activeProfileName.value = profile.name
  }
}

async function openProfile(id: string) {
  profileBusy.value = id
  profileError.value = ''
  try {
    restoreProfileState(await loadSavedProfile(id), false)
    await router.push('/complete')
  } catch (error) {
    profileError.value = error instanceof Error ? error.message : String(error)
  } finally {
    profileBusy.value = ''
  }
}

async function activateProfile(id: string) {
  if (!platformCapabilities.supports_system_eq_apply) return
  profileBusy.value = id
  profileError.value = ''
  try {
    await applySavedProfile(id)
    const profile = await loadSavedProfile(id)
    restoreProfileState(profile, true)
    correctionEnabled.value = true
    await router.push('/complete')
  } catch (error) {
    profileError.value = error instanceof Error ? error.message : String(error)
  } finally {
    profileBusy.value = ''
  }
}

async function removeProfile(id: string) {
  if (!window.confirm('确定删除这个本地方案？')) return
  try {
    await deleteSavedProfile(id)
    await refreshProfiles()
  } catch (error) {
    profileError.value = error instanceof Error ? error.message : String(error)
  }
}

const formatDate = (timestamp: number) => new Date(timestamp * 1000).toLocaleDateString()
onMounted(refreshProfiles)
</script>

<style scoped>
.welcome { width: 100%; height: 100%; display: grid; place-items: center; padding: 36px; }
section { width: min(760px, 100%); }
.account-link { float: right; border: 0; background: transparent; color: #0066cc; cursor: pointer; font-size: 13px; }
.eyebrow { color: #0066cc; font-size: 12px; font-weight: 700; letter-spacing: .9px; }
h1 { max-width: 600px; margin: 10px 0 12px; color: #1d1d1f; font-size: 48px; line-height: 1.08; letter-spacing: -1.5px; }
.lead { max-width: 650px; margin: 0; color: #6e6e73; font-size: 20px; line-height: 1.5; }
.features { display: grid; grid-template-columns: repeat(3, 1fr); gap: 10px; margin: 34px 0 18px; }
.resume-session { display: flex; align-items: center; justify-content: space-between; gap: 18px; margin: 18px 0; padding: 14px 16px; border: 1px solid #b8dfc2; border-radius: 14px; background: #f4fbf6; }
.resume-session h2 { margin: 4px 0; font-size: 18px; }
.resume-session p { margin: 0; font-size: 12px; }
.resume-session small { color: #6e6e73; font-size: 10px; }
.resume-session .btn { flex: none; }
article { min-height: 132px; padding: 18px; border: 1px solid #e5e5e7; border-radius: 14px; background: #fff; }
article strong, article span { display: block; }
article strong { margin-bottom: 8px; color: #1d1d1f; }
article span { color: #6e6e73; font-size: 13px; line-height: 1.5; }
.saved-profiles { margin-top: 18px; padding: 16px; border: 1px solid #d8d8dc; border-radius: 14px; background: #fff; }
.profiles-heading { display: flex; align-items: flex-start; justify-content: space-between; gap: 16px; }
.profiles-heading h2 { margin: 5px 0 0; font-size: 19px; font-weight: 500; }
.profiles-heading > span { color: #6e6e73; font-size: 11px; }
.profile-list { display: grid; gap: 7px; max-height: 210px; margin-top: 13px; overflow-y: auto; }
.profile-item { display: flex; min-height: 0; align-items: center; justify-content: space-between; gap: 14px; padding: 11px 12px; border: 1px solid #e5e5e7; border-radius: 9px; }
.profile-item.active { border-color: #80c990; background: #f5fbf7; }
.profile-item strong, .profile-item span, .profile-item small { display: block; }
.profile-item strong { margin: 0; font-size: 13px; }
.profile-item span { margin-top: 3px; font-size: 10px; }
.profile-item small { margin-top: 3px; color: #8e8e93; font-size: 9px; }
.profile-actions { display: flex; gap: 6px; align-items: center; }
.profile-actions .btn { min-width: 0; min-height: 32px; padding: 6px 10px; font-size: 10px; }
.delete-profile { border: 0; background: transparent; color: #b42318; cursor: pointer; font-size: 10px; }
.profile-error { color: #b42318; font-size: 11px; }
.requirements { display: flex; gap: 18px; align-items: center; padding: 14px 0 24px; color: #6e6e73; font-size: 13px; }
.requirements strong { color: #1d1d1f; }
.btn { min-width: 150px; }
.free-note { display: inline-block; margin: 0 0 0 14px; color: #6e6e73; font-size: 12px; }
@media (max-width: 680px) {
  .features { grid-template-columns: 1fr; }
  .profile-item { align-items: flex-start; flex-direction: column; }
}
</style>
