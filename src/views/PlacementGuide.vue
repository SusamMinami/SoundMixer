<template>
  <WizardLayout
    title="先检查音响摆位"
    :current-step="3"
    :total-steps="6"
    :can-proceed="checkedCount === checks.length"
    next-text="开始测量"
    show-skip
    @next="next"
    @back="back"
    @skip="next"
  >
    <div class="placement">
      <p class="intro">物理摆位通常比大幅 EQ 更有效。完成下面三项检查后，再测量剩余的房间问题。</p>
      <button
        v-for="(check, index) in checks"
        :key="check.title"
        class="check"
        :class="{ done: completed[index] }"
        @click="completed[index] = !completed[index]"
      >
        <span class="indicator">{{ completed[index] ? '✓' : index + 1 }}</span>
        <div>
          <strong>{{ check.title }}</strong>
          <p>{{ check.detail }}</p>
        </div>
      </button>
      <p class="counter">{{ checkedCount }} / {{ checks.length }} 已确认</p>
    </div>
  </WizardLayout>
</template>

<script setup lang="ts">
import { computed, ref } from 'vue'
import { useRouter } from 'vue-router'
import WizardLayout from '../components/WizardLayout.vue'

const router = useRouter()
const completed = ref([false, false, false])
const checks = [
  {
    title: '左右距离尽量对称',
    detail: '主听音位到左右音箱的距离接近，两个音箱高度一致，正负极连接正确。',
  },
  {
    title: '与墙面留出空间',
    detail: '先从 20–50 cm 开始。若低频轰鸣，优先增加距墙距离或避开墙角。',
  },
  {
    title: '轻微内倾并保持无遮挡',
    detail: '高音单元朝向耳朵附近，音箱前方不要被显示器、桌面物品或家具遮挡。',
  },
]
const checkedCount = computed(() => completed.value.filter(Boolean).length)
const next = () => router.push('/measure')
const back = () => router.push('/connect')
</script>

<style scoped>
.placement { width: 650px; max-width: 100%; }
.intro { margin: 0 0 16px; color: #6e6e73; line-height: 1.55; }
.check { display: flex; gap: 14px; width: 100%; margin-bottom: 9px; padding: 18px; border: 1px solid #e5e5e7; border-radius: 14px; background: #fff; color: #1d1d1f; text-align: left; cursor: pointer; }
.check.done { border-color: #80c990; background: #f3fbf5; }
.indicator { display: grid; place-items: center; flex: 0 0 32px; height: 32px; border-radius: 50%; background: #e8e8ed; color: #6e6e73; font-size: 13px; font-weight: 700; }
.check.done .indicator { background: #34c759; color: #fff; }
.check strong { display: block; margin: 2px 0 6px; font-size: 16px; }
.check p { margin: 0; color: #6e6e73; font-size: 13px; line-height: 1.5; }
.counter { margin: 14px 2px 0; color: #8e8e93; font-size: 12px; text-align: right; }
</style>
