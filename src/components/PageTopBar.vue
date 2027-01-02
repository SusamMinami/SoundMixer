<template>
  <header class="page-top-bar">
    <div class="page-top-leading">
      <PageBackButton :label="backLabel" :disabled="backDisabled" @click="$emit('back')" />
      <span class="page-top-divider" aria-hidden="true"></span>
      <div class="page-top-title">
        <slot name="title">{{ title }}</slot>
      </div>
    </div>
    <div v-if="$slots.trailing" class="page-top-trailing"><slot name="trailing" /></div>
    <div v-if="totalSteps != null && currentStep != null" class="page-top-progress">
      <div class="page-top-progress-track" role="progressbar" aria-label="流程进度"
        aria-valuemin="0" aria-valuemax="100" :aria-valuenow="Math.round(progress)">
        <div class="page-top-progress-fill" :style="{ width: progress + '%' }"></div>
      </div>
      <span class="page-top-step">步骤 {{ currentStep }} / {{ totalSteps }}</span>
    </div>
  </header>
</template>

<script setup lang="ts">
import { computed } from 'vue'
import PageBackButton from './PageBackButton.vue'

const props = withDefaults(defineProps<{
  title?: string
  backLabel?: string
  backDisabled?: boolean
  currentStep?: number
  totalSteps?: number
}>(), {
  title: '',
  backLabel: '上一步',
  backDisabled: false,
})
defineEmits<{ back: [] }>()
const progress = computed(() => Math.min(100, Math.max(0,
  ((props.currentStep ?? 0) / Math.max(1, props.totalSteps ?? 1)) * 100,
)))
</script>

<style scoped>
.page-top-bar {
  box-sizing: border-box;
  position: relative;
  z-index: 4;
  display: flex;
  flex: none;
  align-items: center;
  justify-content: space-between;
  width: 100%;
  height: var(--titlebar-height, 34px);
  min-height: var(--titlebar-height, 34px);
  padding: 0 20px 0 max(20px, var(--titlebar-safe-left, 0px));
  gap: 20px;
  border-bottom: 1px solid var(--titlebar-border, #c5d2e6);
  background: var(--titlebar-background, #f2f5fd);
  color: var(--metro-text, #102a43);
  pointer-events: auto;
}
.page-top-leading {
  display: flex;
  align-items: center;
  min-width: 0;
  flex: 1;
  gap: 20px;
}
.page-top-leading :deep(.page-back-button) {
  justify-content: flex-start;
  width: 88px;
  min-height: 34px;
  padding: 4px 2px;
  gap: 6px;
  border: 0;
  border-radius: 6px;
  background: transparent;
  color: inherit;
  font-size: 13px;
  font-weight: 600;
  line-height: 1.4;
}
.page-top-leading :deep(.page-back-button:hover:not(:disabled)) {
  background: #eef5fc;
  color: var(--metro-accent, #0a64c8);
}
.page-top-leading :deep(.page-back-button:focus-visible) {
  outline: 2px solid var(--metro-accent, #0a64c8);
  outline-offset: 2px;
}
.page-top-divider {
  width: 1px;
  height: 16px;
  flex: none;
  background: #0a64c8;
}
.page-top-title {
  flex: 1;
  min-width: 0;
  overflow: hidden;
  color: inherit;
  font-size: 14px;
  font-weight: 650;
  line-height: 1.4;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.page-top-progress {
  display: flex;
  flex: 0 1 252px;
  min-width: 150px;
  max-width: 252px;
  align-items: center;
  justify-content: flex-end;
  gap: 12px;
}
.page-top-progress-track {
  flex: 1;
  height: 4px;
  min-width: 72px;
  overflow: hidden;
  border-radius: 2px;
  background: #dfe5f0;
}
.page-top-progress-fill {
  height: 100%;
  border-radius: inherit;
  background: #0a64c8;
  transition: width 240ms cubic-bezier(.2, .72, .2, 1);
}
.page-top-step {
  flex: 0 0 66px;
  text-align: right;
  color: var(--metro-muted, #526a82);
  font-size: 11px;
  font-weight: 600;
  font-variant-numeric: tabular-nums;
  white-space: nowrap;
}
.page-top-bar:has(.page-top-progress) .page-top-trailing {
  max-width: 24%;
}
.page-top-trailing {
  min-width: 0;
  max-width: 40%;
  flex: 0 1 auto;
  overflow: hidden;
  color: var(--metro-muted, #526a82);
  font-size: 13px;
  line-height: 1.4;
}
@media (max-width: 820px) {
  .page-top-bar {
    padding-right: 16px;
    padding-left: max(16px, var(--titlebar-safe-left, 0px));
  }
  .page-top-leading { gap: 16px; }
}
@media (prefers-reduced-motion: reduce) {
  .page-top-progress-fill { transition: none; }
}
</style>
