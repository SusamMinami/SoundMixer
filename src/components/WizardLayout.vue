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
      <button 
        v-if="showSkip" 
        class="btn btn-secondary skip-btn"
        @click="$emit('skip')"
      >
        跳过此步骤
      </button>
      <div class="spacer"></div>
      <button 
        v-if="currentStep > 1" 
        class="btn btn-secondary back-btn"
        @click="$emit('back')"
      >
        上一步
      </button>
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
  padding: 40px;
}

.wizard-header {
  margin-bottom: 32px;
}

.wizard-title {
  font-size: 28px;
  font-weight: 600;
  margin-bottom: 16px;
  text-align: center;
}

.step-indicator {
  text-align: center;
  margin-top: 8px;
  font-size: 14px;
  color: rgba(255, 255, 255, 0.6);
}

.wizard-content {
  flex: 1;
  display: flex;
  align-items: flex-start;
  justify-content: center;
  overflow-y: auto;
  padding-top: 20px;
}

.wizard-footer {
  display: flex;
  align-items: center;
  gap: 16px;
  padding-top: 24px;
}

.spacer {
  flex: 1;
}
</style>
