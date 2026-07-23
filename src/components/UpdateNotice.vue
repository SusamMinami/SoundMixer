<template>
  <aside
    v-if="visible"
    class="update-notice"
    :class="appUpdate.status"
    aria-live="polite"
  >
    <div class="update-icon" aria-hidden="true">
      <svg viewBox="0 0 24 24">
        <path d="M12 3v12m0 0 4-4m-4 4-4-4M5 19h14" />
      </svg>
    </div>
    <div class="update-copy">
      <strong>{{ title }}</strong>
      <span>{{ message }}</span>
      <div v-if="showProgress" class="progress">
        <span :style="{ width: `${progressPercent}%` }"></span>
      </div>
    </div>
    <button
      v-if="appUpdate.status === 'available'"
      type="button"
      class="install"
      @click="installAvailableUpdate"
    >
      下载并更新
    </button>
    <button
      v-if="appUpdate.status === 'available' || appUpdate.status === 'error'"
      type="button"
      class="dismiss"
      aria-label="稍后处理更新"
      @click="dismissUpdate"
    >
      稍后
    </button>
  </aside>
</template>

<script setup lang="ts">
import { computed, onMounted } from 'vue'
import {
  appUpdate,
  dismissUpdate,
  initializeUpdater,
  installAvailableUpdate,
} from '../services/appUpdater'

const visible = computed(() => (
  !appUpdate.dismissed
  && ['available', 'downloading', 'installing', 'error'].includes(appUpdate.status)
))
const showProgress = computed(() => (
  appUpdate.status === 'downloading' || appUpdate.status === 'installing'
))
const progressPercent = computed(() => {
  if (appUpdate.status === 'installing') return 100
  if (!appUpdate.totalBytes) return 12
  return Math.min(100, appUpdate.downloadedBytes / appUpdate.totalBytes * 100)
})
const title = computed(() => ({
  idle: '应用更新',
  checking: '正在检查更新',
  available: `发现新版本 ${appUpdate.availableVersion}`,
  downloading: '正在下载签名更新',
  installing: '正在安装并准备重启',
  error: '自动更新暂时不可用',
}[appUpdate.status] ?? '应用更新'))
const message = computed(() => {
  if (appUpdate.status === 'available') {
    return appUpdate.notes || `当前版本 ${appUpdate.currentVersion || '未知'}`
  }
  if (appUpdate.status === 'downloading') {
    return appUpdate.totalBytes
      ? `${formatBytes(appUpdate.downloadedBytes)} / ${formatBytes(appUpdate.totalBytes)}`
      : '正在连接更新服务器'
  }
  if (appUpdate.status === 'installing') return '安装完成后应用会自动重新启动'
  return appUpdate.error
})

const formatBytes = (bytes: number) => (
  bytes >= 1_048_576
    ? `${(bytes / 1_048_576).toFixed(1)} MB`
    : `${Math.max(0, bytes / 1_024).toFixed(0)} KB`
)

onMounted(() => {
  void initializeUpdater()
})
</script>

<style scoped>
.update-notice {
  position: fixed;
  z-index: 50;
  right: 22px;
  bottom: 20px;
  display: grid;
  grid-template-columns: auto minmax(190px, 1fr) auto auto;
  align-items: center;
  gap: 12px;
  width: min(520px, calc(100vw - 44px));
  padding: 13px 14px;
  border: 1px solid #1f526b;
  border-radius: 15px;
  background: rgba(7, 24, 36, .95);
  box-shadow: 0 18px 45px rgba(0, 0, 0, .26);
  color: #effcff;
  backdrop-filter: blur(16px);
}
.update-notice.error { border-color: #8f433c; }
.update-icon { display: grid; place-items: center; width: 34px; height: 34px; border-radius: 10px; background: #113b50; color: #55ddff; }
.update-icon svg { width: 18px; fill: none; stroke: currentColor; stroke-width: 1.8; stroke-linecap: round; stroke-linejoin: round; }
.update-copy { min-width: 0; }
.update-copy strong, .update-copy span { display: block; }
.update-copy strong { color: #fff; font-size: 12px; }
.update-copy > span { overflow: hidden; margin-top: 3px; color: #a8c2ce; font-size: 10px; text-overflow: ellipsis; white-space: nowrap; }
.progress { height: 4px; margin-top: 8px; overflow: hidden; border-radius: 999px; background: #17364a; }
.progress span { display: block; height: 100%; border-radius: inherit; background: #2dd4ff; transition: width .2s ease; }
button { border: 0; cursor: pointer; }
.install { padding: 8px 11px; border-radius: 9px; background: #2dd4ff; color: #062432; font-size: 10px; font-weight: 700; }
.dismiss { padding: 7px; background: transparent; color: #9eb8c5; font-size: 10px; }
button:focus-visible { outline: 2px solid #7ce8ff; outline-offset: 2px; }
@media (max-width: 620px) {
  .update-notice { left: 14px; right: 14px; bottom: 14px; width: auto; grid-template-columns: auto 1fr auto; }
  .install { grid-column: 2; justify-self: start; }
  .dismiss { grid-column: 3; grid-row: 1; }
}
@media (prefers-reduced-motion: reduce) {
  .progress span { transition: none; }
}
</style>
