<template>
  <div class="wizard-container">
    <div class="wizard-header">
      <div class="wizard-title">{{ title }}</div>
      <div class="progress-bar">
        <div class="progress-fill" :style="{ width: `${progress}%` }"></div>
      </div>
      <div class="step-indicator">步骤 {{ currentStep }} / {{ totalSteps }}</div>
    </div>

    <div class="wizard-content">
      <slot></slot>
    </div>

    <div class="wizard-footer">
      <PageBackButton
        :label="currentStep > 1 ? '上一步' : '返回首页'"
        @click="$emit('back')"
      />
      <button 
        v-if="showSkip" 
        class="btn btn-secondary skip-btn"
        @click="$emit('skip')"
      >
        跳过此步骤
      </button>
      <div class="spacer"></div>
      <button 
        class="btn btn-primary next-btn"
        :disabled="!canProceed"
        @click="$emit('next')"
      >
        {{ nextText }}
      </button>
    </div>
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

const progress = computed(() => (props.currentStep / props.totalSteps) * 100)
</script>

<style scoped>
.wizard-container {
  width: 100%;
  height: 100%;
  display: flex;
  flex-direction: column;
  padding: 28px 36px;
}

.wizard-header {
  width: min(760px, 100%);
  margin: 0 auto 20px;
}

.wizard-title {
  font-size: 26px;
  font-weight: 600;
  margin-bottom: 12px;
  color: #1d1d1f;
  letter-spacing: -.3px;
}

.step-indicator {
  margin-top: 7px;
  font-size: 12px;
  color: #8e8e93;
}

.wizard-content {
  flex: 1;
  display: flex;
  align-items: flex-start;
  justify-content: center;
  overflow-y: auto;
  padding-top: 8px;
}

.wizard-footer {
  display: flex;
  align-items: center;
  gap: 16px;
  width: min(760px, 100%);
  margin: 0 auto;
  padding-top: 18px;
}

.spacer {
  flex: 1;
}
</style>
