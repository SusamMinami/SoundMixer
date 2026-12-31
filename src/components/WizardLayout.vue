<template>
  <div
    class="wizard-container"
    :class="{ 'is-device-first-step': variant === 'device-first' }"
  >
    <template v-if="variant === 'device-first'">
      <header class="first-step-bar first-step-header">
        <div class="first-step-heading">
          <PageBackButton
            :label="currentStep > 1 ? '上一步' : '返回首页'"
            @click="$emit('back')"
          />
          <span class="wizard-title-divider" aria-hidden="true"></span>
          <div class="wizard-title">{{ title }}</div>
        </div>
        <div class="first-step-progress">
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
          <div class="step-indicator">
            步骤 {{ currentStep }} / {{ totalSteps }}
          </div>
        </div>
      </header>

      <main class="device-first-main">
        <div class="device-first-pane">
          <slot></slot>
        </div>
        <div class="device-first-scene-caption">
          <slot name="scene-caption"></slot>
        </div>
      </main>

      <footer class="first-step-bar first-step-footer">
        <div class="first-step-status">
          <slot name="footer-leading"></slot>
        </div>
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
            <svg class="next-arrow" viewBox="0 0 24 24" aria-hidden="true">
              <path d="M4 12h16" />
              <path d="m13 5 7 7-7 7" />
            </svg>
          </button>
        </div>
      </footer>
    </template>

    <template v-else>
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
            <svg class="next-arrow" viewBox="0 0 24 24" aria-hidden="true">
              <path d="M4 12h16" />
              <path d="m13 5 7 7-7 7" />
            </svg>
          </button>
        </div>
      </footer>
    </template>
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
  variant?: 'default' | 'device-first'
}

const props = withDefaults(defineProps<Props>(), {
  canProceed: true,
  nextText: '下一步',
  showSkip: false,
  variant: 'default',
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

.next-btn {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  gap: 6px;
}

.next-arrow {
  width: 18px;
  height: 18px;
  flex: none;
  fill: none;
  stroke: currentColor;
  stroke-width: 1.8;
  stroke-linecap: round;
  stroke-linejoin: round;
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

.route-frame.is-docked .wizard-header .wizard-title {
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

/* Device setup uses the full viewport for the first step while other wizards stay docked. */
:global(.route-frame.is-docked:has(.wizard-container.is-device-first-step)) {
  padding-left: 0;
}

.wizard-container.is-device-first-step {
  --device-pane-width: clamp(310px, 38.7vw, 360px);
  position: fixed;
  inset: 0;
  z-index: 2;
  display: grid;
  grid-template-rows: 54px minmax(0, 1fr) 54px;
  width: 100%;
  height: 100%;
  padding: 0;
  pointer-events: none;
}

.route-frame.is-docked .wizard-container.is-device-first-step {
  padding: 0;
  pointer-events: none;
}

.first-step-bar {
  width: 100%;
  height: 54px;
  pointer-events: auto;
}

.first-step-header {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 18px;
  padding: 0 20px;
  border-bottom: 1px solid #d7e1ed;
  background: rgba(247, 250, 254, 0.96);
}

.first-step-heading {
  display: flex;
  min-width: 0;
  align-items: center;
  gap: 28px;
}

.wizard-title-divider {
  width: 1px;
  height: 14px;
  flex: none;
  background: var(--metro-accent, #0a64c8);
}

.first-step-heading .wizard-title {
  flex: 0 1 auto;
  min-width: 0;
  margin: 0;
  overflow: hidden;
  color: var(--metro-text, #102a43);
  font-size: 13px;
  font-weight: 500;
  line-height: 1.4;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.first-step-heading :deep(.page-back-button) {
  min-height: 30px;
  padding: 4px 5px 4px 2px;
  border: 0;
  border-radius: 6px;
  background: transparent;
  color: var(--metro-text, #102a43);
  font-size: 13px;
  font-weight: 500;
  line-height: 1.4;
}

.first-step-heading :deep(.page-back-button:hover:not(:disabled)) {
  background: #eef5fc;
  color: var(--metro-accent, #0a64c8);
}

.first-step-progress {
  display: flex;
  flex: 1 1 220px;
  max-width: 252px;
  min-width: 150px;
  align-items: center;
  justify-content: flex-end;
  gap: 12px;
}

.first-step-progress .progress-bar {
  flex: 1 1 auto;
  height: 4px;
  min-width: 72px;
  overflow: hidden;
  border-radius: 999px;
  background: #dfe5f0;
}

.first-step-progress .progress-fill {
  height: 100%;
  border-radius: inherit;
  background: var(--metro-accent, #0a64c8);
}

.first-step-progress .step-indicator {
  flex: none;
  color: var(--metro-muted, #526a82);
  font-size: 11px;
  font-weight: 600;
  font-variant-numeric: tabular-nums;
  white-space: nowrap;
}

.device-first-main {
  position: relative;
  min-width: 0;
  min-height: 0;
  pointer-events: none;
}

.device-first-pane {
  width: var(--device-pane-width);
  height: 100%;
  min-width: 0;
  min-height: 0;
  overflow-x: hidden;
  overflow-y: auto;
  padding: 22px 18px 18px 22px;
  border-right: 1px solid rgba(200, 213, 228, 0.56);
  background: rgba(252, 253, 255, 0.98);
  pointer-events: auto;
  scrollbar-color: #b6c7d8 transparent;
  scrollbar-width: thin;
}

.device-first-scene-caption {
  position: absolute;
  right: 16px;
  bottom: 102px;
  left: calc(var(--rail, 37vw) + 22px);
  overflow: hidden;
  color: #435466;
  font-size: 13px;
  font-weight: 600;
  line-height: 1.4;
  text-align: center;
  text-overflow: ellipsis;
  white-space: nowrap;
  pointer-events: none;
}

.first-step-footer {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 16px;
  padding: 0 16px 0 18px;
  border-top: 1px solid #d7e1ed;
  background: rgba(247, 250, 254, 0.96);
}

.first-step-status {
  min-width: 0;
  flex: 1;
}

.first-step-footer .wizard-footer-actions {
  flex: none;
  justify-content: flex-end;
  gap: 8px;
  flex-wrap: nowrap;
}

.first-step-footer .skip-btn,
.first-step-footer .next-btn {
  min-width: 106px;
  min-height: 32px;
  padding: 5px 16px;
  border-radius: 6px;
  font-size: 13.5px;
}

@media (max-width: 820px) {
  .first-step-header {
    padding-inline: 16px;
  }

  .first-step-heading {
    gap: 18px;
  }

  .first-step-progress {
    flex-basis: 190px;
    min-width: 140px;
  }
}

.signal-step .device-first-pane {
  display: flex;
  width: 100%;
  padding: 20px 0;
  border: 0;
  background: transparent;
}
.signal-step :deep(.signal-monitor) {
  padding: 10px 0;
  border: 0;
  background: transparent;
}
.signal-step :deep(.signal-monitor canvas) { max-height: clamp(96px, 18vh, 180px); }
.signal-step :deep(.microphone-state) { color: #88540a; font-size: 13px; font-weight: 600; }
.signal-step :deep(.microphone-state.ready) { color: #08774d; }
.signal-step :deep(.microphone-state)::before {
  content: "";
  display: inline-block;
  width: 8px;
  height: 8px;
  margin-right: 7px;
  border-radius: 50%;
  background: currentColor;
}
</style>
