<template>
  <router-view />
  <button
    v-if="route.path !== '/login'"
    type="button"
    class="global-account"
    @click="openAccount"
  >
    <span class="account-dot" :class="{ pro: isPro, guest: isGuest }"></span>
    {{ accountLabel }}
  </button>
  <UpdateNotice />
</template>

<script setup lang="ts">
import { computed } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import UpdateNotice from './components/UpdateNotice.vue'
import {
  authStatus,
  isGuest,
  isPro,
  isSignedIn,
} from './stores/account'

const route = useRoute()
const router = useRouter()
const accountLabel = computed(() => {
  if (isPro.value) return `${authStatus.value.display_name || authStatus.value.email} · 专业版`
  if (isSignedIn.value) return `${authStatus.value.display_name || authStatus.value.email} · 免费版`
  if (isGuest.value) return '游客模式'
  return '登录 / 注册'
})

function openAccount() {
  if (isSignedIn.value || isGuest.value) {
    void router.push('/account')
    return
  }
  void router.push({ path: '/login', query: { redirect: route.fullPath } })
}
</script>

<style scoped>
.global-account {
  position: fixed;
  z-index: 40;
  top: 13px;
  right: 22px;
  display: flex;
  min-height: 34px;
  align-items: center;
  gap: 7px;
  padding: 7px 11px;
  border: 1px solid rgba(129, 153, 161, .35);
  border-radius: 999px;
  background: rgba(250, 253, 254, .92);
  box-shadow: 0 5px 18px rgba(21, 61, 76, .1);
  color: #17627a;
  cursor: pointer;
  font-size: 11px;
  backdrop-filter: blur(14px);
}
.account-dot {
  width: 7px;
  height: 7px;
  border-radius: 50%;
  background: #8a9ba1;
}
.account-dot.guest { background: #ff9f0a; }
.account-dot.pro { background: #22a447; }
</style>
