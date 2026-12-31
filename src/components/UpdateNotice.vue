<template>
  <aside
    v-if="visible"
    class="update-notice"
    :class="appUpdate.status"
    aria-live="polite"
  >
    <div class="update-copy">
      <strong>{{ title }}</strong>
      <span>{{ message }}</span>
      <div
        v-if="showProgress"
        class="progress"
        :class="{ indeterminate: progressPercent === null }"
        role="progressbar"
        aria-label="更新进度"
        aria-valuemin="0"
        aria-valuemax="100"
        :aria-valuenow="progressPercent ?? undefined"
        :aria-valuetext="progressPercent === null ? message : undefined"
      >
        <span v-if="progressPercent !== null" :style="{ width: `${progressPercent}%` }"></span>
        <span v-else class="indeterminate-fill"></span>
      </div>
    </div>
    <div v-if="appUpdate.status === 'available' || appUpdate.status === 'error'" class="update-actions">
      <button
        v-if="appUpdate.status === 'available'"
        type="button"
        class="btn btn-primary install"
        @click="openUpdateReview"
      >
        查看更新
      </button>
      <button
        type="button"
        class="dismiss"
        aria-label="稍后处理更新"
        @click="dismissUpdate"
      >
        稍后
      </button>
    </div>
  </aside>
  <dialog
    ref="reviewDialog"
    class="update-review"
    aria-labelledby="update-review-title"
    aria-describedby="update-review-instruction"
    @cancel.prevent="dismissUpdate"
  >
    <div class="review-header">
      <h2 id="update-review-title">新版本 {{ appUpdate.availableVersion || '—' }}</h2>
      <p>当前版本 {{ appUpdate.currentVersion || '—' }}</p>
    </div>
    <section class="review-notes" aria-labelledby="update-notes-title">
      <h3 id="update-notes-title">更新内容</h3>
      <p class="notes-text" tabindex="0">{{ displayUpdateNotes(appUpdate.notes) }}</p>
    </section>
    <p id="update-review-instruction" class="review-instruction">
      确认后才会下载并安装，完成后应用将重新启动。
    </p>
    <div class="review-actions">
      <button type="button" class="btn btn-secondary later" autofocus @click="dismissUpdate">稍后</button>
      <button
        type="button"
        class="btn btn-primary install-confirm"
        :disabled="appUpdate.reviewId === null || appUpdate.status !== 'available'"
        @click="confirmUpdate(appUpdate.reviewId)"
      >下载并更新</button>
    </div>
  </dialog>
</template>

<script setup lang="ts">
import { computed, onMounted, ref, watch } from 'vue'
import {
  appUpdate,
  dismissUpdate,
  initializeUpdater,
  openUpdateReview,
  confirmUpdate,
} from '../services/appUpdater'
import { displayUpdateNotes } from '../services/updateController'

const visible = computed(() => (
  !appUpdate.dismissed
  && appUpdate.reviewId === null
  && ['available', 'downloading', 'installing', 'error'].includes(appUpdate.status)
))
const showProgress = computed(() => (
  appUpdate.status === 'downloading' || appUpdate.status === 'installing'
))
const progressPercent = computed(() => {
  if (appUpdate.status === 'installing') return 100
  if (!appUpdate.totalBytes) return null
  return Math.min(100, appUpdate.downloadedBytes / appUpdate.totalBytes * 100)
})
const title = computed(() => ({
  idle: '应用更新',
  checking: '正在检查更新',
  available: `发现新版本 ${appUpdate.availableVersion || '—'}`,
  downloading: '正在下载签名更新',
  installing: '正在安装并准备重启',
  error: '自动更新暂时不可用',
}[appUpdate.status] ?? '应用更新'))
const message = computed(() => {
  if (appUpdate.status === 'available') {
    return `当前版本 ${appUpdate.currentVersion || '—'} · 查看更新说明`
  }
  if (appUpdate.status === 'downloading') {
    return appUpdate.totalBytes
      ? `${formatBytes(appUpdate.downloadedBytes)} / ${formatBytes(appUpdate.totalBytes)}`
      : '正在连接更新服务器'
  }
  if (appUpdate.status === 'installing') return '安装完成后应用会自动重新启动'
  return appUpdate.error || '—'
})

const formatBytes = (bytes: number) => {
  const safeBytes = Math.max(0, bytes)
  return safeBytes >= 1_048_576
    ? `${(safeBytes / 1_048_576).toFixed(1)} MB`
    : `${(safeBytes / 1_024).toFixed(0)} KB`
}

const reviewDialog = ref<HTMLDialogElement | null>(null)
// Native modal semantics trap keyboard focus and make the underlying app inert.
// Opening or dismissing the dialog never calls the installer.
watch([reviewDialog, () => appUpdate.reviewId], ([dialog, reviewId]) => {
  if (!dialog) return
  if (reviewId !== null && !dialog.open) dialog.showModal()
  if (reviewId === null && dialog.open) dialog.close()
}, { flush: 'post' })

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
  grid-template-columns: minmax(0, 1fr) auto;
  align-items: center;
  gap: 12px;
  width: min(460px, calc(100vw - 44px));
  padding: 11px 13px;
  border: 1px solid var(--metro-border, #c5d2e0);
  border-radius: 8px;
  background: var(--metro-surface, #fff);
  box-shadow: none;
  color: var(--metro-text, #102a43);
}
.update-notice.error {
  border-color: #e3b4ae;
  border-left: 3px solid var(--metro-error, #b42318);
}
.update-copy { min-width: 0; }
.update-copy strong, .update-copy span { display: block; }
.update-copy strong {
  color: var(--metro-text, #102a43);
  font-size: 12.5px;
  font-weight: 650;
  line-height: 1.4;
}
.update-copy > span {
  overflow: hidden;
  margin-top: 2px;
  color: var(--metro-muted, #526a82);
  font-size: 11px;
  line-height: 1.4;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.update-notice.error .update-copy > span { white-space: normal; }
.update-notice .progress {
  height: 4px;
  margin-top: 8px;
  overflow: hidden;
  border-radius: 2px;
  background: #dbe5ef;
}
.update-notice .progress span {
  display: block;
  height: 100%;
  border-radius: inherit;
  background: var(--metro-accent, #0a64c8);
  transition: width .2s ease;
}
.progress.indeterminate .indeterminate-fill {
  width: 32%;
  animation: update-indeterminate 1.4s ease-in-out infinite;
}
@keyframes update-indeterminate {
  from { transform: translateX(-110%); }
  to { transform: translateX(330%); }
}
.update-actions {
  display: flex;
  align-items: center;
  gap: 4px;
}
.update-notice .install {
  min-height: 30px;
  padding: 5px 10px;
  border-radius: 6px;
  font-size: 11.5px;
  box-shadow: none;
}
.dismiss {
  min-height: 30px;
  padding: 5px 7px;
  border: 0;
  border-radius: 6px;
  background: transparent;
  color: var(--metro-muted, #526a82);
  cursor: pointer;
  font-size: 11.5px;
  font-weight: 600;
}
.dismiss:hover { background: var(--metro-subtle, #edf3f8); color: var(--metro-text, #102a43); }
.update-notice button:focus-visible { outline: 2px solid var(--metro-accent, #0a64c8); outline-offset: 2px; }
.update-review {
  color: var(--metro-text);
  background: var(--metro-surface);
  border: 1px solid var(--metro-border-strong);
  border-radius: 8px;
  padding: 22px;
  width: min(480px, calc(100vw - 40px));
  max-height: calc(100vh - 48px);
  overflow: auto;
  box-shadow: none;
}
.update-review::backdrop { background: rgba(16, 42, 67, .36); }
.review-header h2 { margin: 0; font-size: 19px; line-height: 1.35; font-weight: 650; }
.review-header p { margin: 4px 0 0; font-size: 12px; color: var(--metro-muted); }
.review-notes {
  margin-top: 16px;
  padding: 12px 0;
  border-top: 1px solid #dfe8f1;
  border-bottom: 1px solid #dfe8f1;
  background: transparent;
}
.review-notes h3 { margin: 0 0 8px; font-size: 13px; font-weight: 650; }
.notes-text {
  white-space: pre-wrap;
  overflow-wrap: anywhere;
  max-height: min(40vh, 260px);
  overflow-y: auto;
  margin: 0;
  padding: 0 2px 0 0;
  font-size: 13px;
  line-height: 1.65;
}
.notes-text:focus-visible { outline: 2px solid var(--metro-accent); outline-offset: 3px; }
.review-instruction { margin: 14px 0; color: var(--metro-muted); font-size: 12.5px; line-height: 1.5; }
.review-actions { display: flex; justify-content: flex-end; gap: 10px; flex-wrap: wrap; }
.update-review .btn {
  min-width: 92px;
  min-height: 36px;
  border-radius: 6px;
  box-shadow: none;
}
.update-review .btn:focus-visible { outline: 2px solid var(--metro-accent); outline-offset: 2px; }
.review-actions button:disabled { opacity: .55; cursor: default; }
@media (max-width: 620px) {
  .update-notice {
    left: 14px;
    right: 14px;
    bottom: 14px;
    width: auto;
    grid-template-columns: 1fr;
  }
  .update-actions { justify-content: flex-start; }
}
@media (prefers-reduced-motion: reduce) {
  .progress span { transition: none; }
  .progress.indeterminate .indeterminate-fill {
    width: 100%;
    opacity: .32;
    animation: none;
    transform: none;
  }
}
</style>
