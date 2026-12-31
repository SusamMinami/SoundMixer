<template>
  <div
    class="wizard-container"
    :class="{ 'is-device-first-step': variant === 'device-first' }"
  >
    <PageTopBar
      class="wizard-top-bar"
      :title="title"
      :back-label="backLabel || (currentStep > 1 ? '上一步' : '返回首页')"
      :current-step="showProgress ? currentStep : undefined"
      :total-steps="showProgress ? totalSteps : undefined"
      @back="$emit('back')"
    />
    <template v-if="variant === 'device-first'">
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
      <main class="wizard-content">
        <slot></slot>
      </main>

      <footer class="wizard-footer">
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
import PageTopBar from './PageTopBar.vue'

interface Props {
  title: string
  currentStep: number
  totalSteps: number
  canProceed?: boolean
  nextText?: string
  showSkip?: boolean
  showProgress?: boolean
  backLabel?: string
  variant?: 'default' | 'device-first'
}

withDefaults(defineProps<Props>(), {
  canProceed: true,
  nextText: '下一步',
  showSkip: false,
  showProgress: true,
  variant: 'default',
})

defineEmits(['next', 'back', 'skip'])

</script>

<style scoped>
.wizard-container {
  width: 100%;
  height: 100%;
  display: flex;
  flex-direction: column;
  min-width: 0;
  min-height: 0;
  padding: 68px 24px 18px;
  color: var(--metro-text, #102a43);
}

.wizard-container:not(.is-device-first-step) > .wizard-top-bar {
  position: absolute;
  top: 0;
  left: 0;
  right: 0;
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
  padding: 68px 0 16px;
  pointer-events: none;
}

.route-frame.is-docked .wizard-content,
.route-frame.is-docked .wizard-footer {
  width: var(--rail);
  max-width: 100%;
  margin-inline: 0;
  pointer-events: auto;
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
