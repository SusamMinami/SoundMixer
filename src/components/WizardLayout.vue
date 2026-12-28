<template>
  <div class="wizard-container">
    <header class="wizard-header">
      <div class="wizard-title">{{ title }}</div>
      <div class="wizard-progress-row">
        <div
          class="progress-bar"
          role="progressbar"
          aria-label="流程进度"
          aria-valuemin="0"
          aria-valuemax="100"
          :aria-valuenow="Math.round(progress)"
        >
          <div class="progress-fill" :style="{ width: `${progress}%` }"></div>
        </div>
        <div class="step-indicator">步骤 {{ currentStep }} / {{ totalSteps }}</div>
      </div>
    </header>

    <main class="wizard-content">
      <slot></slot>
    </main>

    <footer class="wizard-footer">
      <PageBackButton
        :label="currentStep > 1 ? '上一步' : '返回首页'"
        @click="$emit('back')"
      />
      <div class="wizard-footer-actions">
        <button
          v-if="showSkip"
          type="button"
          class="btn btn-secondary skip-btn"
          @click="$emit('skip')"
        >
          跳过此步骤
        </button>
        <button
          type="button"
          class="btn btn-primary next-btn"
          :disabled="!canProceed"
          @click="$emit('next')"
        >
          {{ nextText }}
        </button>
      </div>
    </footer>
  </div>
</template>

<script setup lang="ts">
import { computed } from 'vue'
import PageBackButton from './PageBackButton.vue'

interface Props {
  title: string
  currentStep: number
  totalSteps: number
  canProceed?: boolean
  nextText?: string
  showSkip?: boolean
}

const props = withDefaults(defineProps<Props>(), {
  canProceed: true,
  nextText: '下一步',
  showSkip: false,
})

defineEmits(['next', 'back', 'skip'])

const progress = computed(() => (
  Math.min(100, Math.max(0, (props.currentStep / Math.max(1, props.totalSteps)) * 100))
))
</script>

<style scoped>
.wizard-container {
  width: 100%;
  height: 100%;
  display: flex;
  flex-direction: column;
  min-width: 0;
  min-height: 0;
  padding: 20px 24px 18px;
  color: var(--metro-text, #102a43);
}

.wizard-header {
  width: min(760px, 100%);
  flex: none;
  margin: 0 auto 14px;
}

.wizard-title {
  margin-bottom: 10px;
  color: inherit;
  font-size: 23px;
  font-weight: 650;
  line-height: 1.25;
  letter-spacing: 0;
}

.wizard-progress-row {
  display: grid;
  grid-template-columns: minmax(0, 1fr) auto;
  align-items: center;
  gap: 12px;
}

.progress-bar {
  height: 4px;
  border-radius: 0;
  background: #dbe5ef;
}

.progress-fill {
  border-radius: 0;
  background: var(--metro-accent, #0a64c8);
  transition: width 240ms cubic-bezier(.2, .72, .2, 1);
}

.step-indicator {
  color: var(--metro-muted, #526a82);
  font-size: 11px;
  font-weight: 600;
  font-variant-numeric: tabular-nums;
  white-space: nowrap;
}

.wizard-content {
  flex: 1;
  min-width: 0;
  min-height: 0;
  display: flex;
  align-items: flex-start;
  justify-content: center;
  overflow-y: auto;
  padding: 2px 4px 2px 0;
  scrollbar-width: thin;
  scrollbar-color: #b6c7d8 transparent;
}

.wizard-footer {
  flex: none;
  display: flex;
  align-items: center;
  gap: 10px;
  width: min(760px, 100%);
  margin: 0 auto;
  padding-top: 12px;
  border-top: 1px solid var(--metro-border, #c5d2e0);
}

.wizard-footer-actions {
  display: flex;
  flex: 1;
  min-width: 0;
  align-items: center;
  justify-content: flex-end;
  gap: 8px;
  flex-wrap: wrap;
}

.wizard-footer .skip-btn,
.wizard-footer .next-btn {
  min-height: 36px;
  padding: 7px 13px;
  font-size: 12px;
  white-space: nowrap;
}

.wizard-footer .skip-btn {
  color: var(--metro-muted, #526a82);
}

.route-frame.is-docked .wizard-container {
  padding: 16px 0;
  pointer-events: none;
}

.route-frame.is-docked .wizard-header,
.route-frame.is-docked .wizard-content,
.route-frame.is-docked .wizard-footer {
  width: var(--rail);
  max-width: 100%;
  margin-inline: 0;
  pointer-events: auto;
}

.route-frame.is-docked .wizard-header {
  margin-bottom: 10px;
  padding: 0 22px;
}

.route-frame.is-docked .wizard-title {
  margin-bottom: 8px;
  font-size: 21px;
}

.route-frame.is-docked .wizard-content {
  padding: 2px 18px 2px 22px;
  pointer-events: auto;
  container-type: inline-size;
}

.route-frame.is-docked .wizard-footer {
  gap: 8px;
  padding: 10px 22px 0;
  pointer-events: auto;
}

.route-frame.is-docked .wizard-footer-actions {
  gap: 6px;
}

.route-frame.is-docked .wizard-footer .skip-btn,
.route-frame.is-docked .wizard-footer .next-btn {
  padding-inline: 10px;
}
</style>
