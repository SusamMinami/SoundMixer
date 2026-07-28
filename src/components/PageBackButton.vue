<template>
  <button
    type="button"
    class="page-back-button"
    :aria-label="label"
    :disabled="disabled"
    @click="$emit('click')"
  >
    <svg viewBox="0 0 24 24" aria-hidden="true">
      <path d="m14.5 6.5-5.5 5.5 5.5 5.5" />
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
  min-width: 108px;
  min-height: 44px;
  align-items: center;
  justify-content: center;
  gap: 7px;
  padding: 9px 16px 9px 13px;
  border: 1px solid #b9d0d7;
  border-radius: 999px;
  background: rgba(255, 255, 255, .92);
  box-shadow: 0 6px 18px rgba(21, 61, 76, .08);
  color: #245c6d;
  cursor: pointer;
  font: inherit;
  font-size: 13px;
  font-weight: 650;
  backdrop-filter: blur(12px);
}

.page-back-button:hover:not(:disabled) {
  border-color: #77afbc;
  background: #f4fbfc;
  color: #0d7188;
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
  stroke-width: 2;
  stroke-linecap: round;
  stroke-linejoin: round;
}

:global(html[data-platform="windows"]) .page-back-button {
  border-radius: 2px;
  box-shadow: none;
}
</style>
