<template>
  <button
    type="button"
    class="page-back-button"
    :aria-label="label"
    :disabled="disabled"
    @click="$emit('click')"
  >
    <svg viewBox="0 0 24 24" aria-hidden="true">
      <path d="M20 12H4" />
      <path d="m10.5 5.5-6.5 6.5 6.5 6.5" />
    </svg>
    <span>{{ label }}</span>
  </button>
</template>

<script setup lang="ts">
withDefaults(defineProps<{
  label?: string
  disabled?: boolean
}>(), {
  label: '上一步',
  disabled: false,
})

defineEmits<{
  click: []
}>()
</script>

<style scoped>
.page-back-button {
  display: inline-flex;
  min-height: 36px;
  flex: none;
  align-items: center;
  justify-content: center;
  gap: 6px;
  padding: 8px 11px;
  border: 1px solid var(--metro-border, #c5d2e0);
  border-radius: 0;
  background: var(--metro-surface, #fff);
  box-shadow: none;
  color: var(--metro-text, #102a43);
  cursor: pointer;
  font: inherit;
  font-size: 12px;
  font-weight: 600;
  white-space: nowrap;
  transition: border-color .15s ease, background-color .15s ease, color .15s ease;
}

.page-back-button:hover:not(:disabled) {
  border-color: var(--metro-accent, #0a64c8);
  background: #eef5fc;
  color: var(--metro-accent, #0a64c8);
}

.page-back-button:disabled {
  cursor: not-allowed;
  opacity: .42;
}

.page-back-button svg {
  width: 18px;
  height: 18px;
  fill: none;
  stroke: currentColor;
  stroke-width: 1.8;
  stroke-linecap: round;
  stroke-linejoin: round;
}
</style>
