<template>
  <div class="welcome">
    <section>
      <span class="eyebrow">TUNING EXPERT</span>
      <button class="account-link" @click="router.push('/account')">
        {{ authStatus.display_name || authStatus.email }} · {{ isPro ? '专业版' : '免费版' }}
      </button>
      <h1>让音响适应你的房间</h1>
      <p class="lead">手机充当测量麦克风，自动生成安全的 PEQ 与混合相位 FIR 校正。</p>

      <div class="features">
        <article>
          <strong>硬件优先</strong>
          <span>先检查摆位、左右平衡和距墙距离，再用 DSP 处理剩余问题。</span>
        </article>
        <article>
          <strong>真实多点测量</strong>
          <span>五个听音位置分别采集左右声道，避免单点结果过度校正。</span>
        </article>
        <article>
          <strong>系统级生效</strong>
          <span>Windows 使用 Equalizer APO；macOS 14.2+ 预留 Core Audio Process Tap。</span>
        </article>
      </div>

      <div class="requirements">
        <strong>开始前</strong>
        <span>音响已连接电脑</span>
        <span>手机能访问互联网</span>
        <span>房间保持安静</span>
      </div>

      <button class="btn btn-primary" @click="start">开始校准</button>
      <p v-if="!isPro" class="free-note">免费版可完成测量与结果预览，系统应用和当前校正保存需专业版。</p>
    </section>
  </div>
</template>

<script setup lang="ts">
import { useRouter } from 'vue-router'
import { authStatus, isPro } from '../stores/account'

const router = useRouter()
const start = () => router.push('/device')
</script>

<style scoped>
.welcome { width: 100%; height: 100%; display: grid; place-items: center; padding: 36px; }
section { width: min(760px, 100%); }
.account-link { float: right; border: 0; background: transparent; color: #0066cc; cursor: pointer; font-size: 13px; }
.eyebrow { color: #0066cc; font-size: 12px; font-weight: 700; letter-spacing: .9px; }
h1 { max-width: 600px; margin: 10px 0 12px; color: #1d1d1f; font-size: 48px; line-height: 1.08; letter-spacing: -1.5px; }
.lead { max-width: 650px; margin: 0; color: #6e6e73; font-size: 20px; line-height: 1.5; }
.features { display: grid; grid-template-columns: repeat(3, 1fr); gap: 10px; margin: 34px 0 18px; }
article { min-height: 132px; padding: 18px; border: 1px solid #e5e5e7; border-radius: 14px; background: #fff; }
article strong, article span { display: block; }
article strong { margin-bottom: 8px; color: #1d1d1f; }
article span { color: #6e6e73; font-size: 13px; line-height: 1.5; }
.requirements { display: flex; gap: 18px; align-items: center; padding: 14px 0 24px; color: #6e6e73; font-size: 13px; }
.requirements strong { color: #1d1d1f; }
.btn { min-width: 150px; }
.free-note { display: inline-block; margin: 0 0 0 14px; color: #6e6e73; font-size: 12px; }
</style>
