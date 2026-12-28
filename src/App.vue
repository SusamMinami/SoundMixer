<template>
  <div
    class="workspace"
    :class="[`scene-${sceneMode}`, { docked, overlay, inspecting }]"
  >
    <SpeakerLayout3D
      class="scene"
      embedded
      v-bind="speakerScene"
      :layout="sceneLayout"
      :room-scan="scan"
      :targets="advice.targets"
      :show-targets="showTargets && canCompare"
      :placement-hints="sceneHints"
      :aria-hidden="inWorkspace ? undefined : 'true'"
    />
    <router-view v-slot="{ Component, route: viewRoute }">
      <Transition :name="transitionName">
        <div
          :key="viewRoute.path"
          :hidden="inspecting"
          class="route-frame"
          :class="routeFrameClass(viewRoute.path)"
        >
          <component :is="Component" class="task" />
        </div>
      </Transition>
    </router-view>
    <button v-if="canCompare" class="scan-toggle" type="button" :aria-pressed="showTargets"
      @click="showTargets = !showTargets">
      {{ showTargets ? '隐藏建议摆位' : '叠加建议摆位' }}
    </button>
    <button
      v-if="overlay"
      class="inspect-toggle"
      type="button"
      :aria-pressed="inspecting"
      @click="inspecting = !inspecting"
    >
      {{ inspecting ? '返回' + (route.path === '/curve' ? '目标曲线' : '方案详情') : placementHints.length ? '查看摆位建议' : '查看音响布局' }}
    </button>
  </div>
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
import { computed, defineAsyncComponent, ref, watch } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import UpdateNotice from './components/UpdateNotice.vue'
import {
  authStatus,
  isGuest,
  isPro,
  isSignedIn,
} from './stores/account'
import { placementHints } from './stores/placement'
import { getRoomScan } from './stores/roomScan'
import { config } from './stores/tuning'
import { suggestTargets } from './models/roomTargets'
import { speakerScene, workspaceOutput } from './stores/speakerScene'

const SpeakerLayout3D = defineAsyncComponent(() => import('./components/SpeakerLayout3D.vue'))
const DOCKED_ROUTES = new Set([
  '/connect',
  '/hdmi-50',
  '/ambient',
  '/distance',
  '/device',
  '/channels',
  '/level',
  '/placement',
  '/subwoofer',
  '/measure',
])
const OVERLAY_ROUTES = new Set(['/curve', '/complete'])
const ROUTE_DEPTH: Record<string, number> = {
  '/': 0,
  '/device': 1,
  '/channels': 2,
  '/connect': 3,
  '/hdmi-50': 3,
  '/ambient': 4,
  '/level': 5,
  '/placement': 6,
  '/distance': 7,
  '/subwoofer': 8,
  '/measure': 9,
  '/curve': 10,
  '/complete': 11,
  '/login': 20,
  '/account': 20,
}

const route = useRoute()
const inWorkspace = computed(() => !['/login', '/account'].includes(route.path))
const docked = computed(() => inWorkspace.value && DOCKED_ROUTES.has(route.path))
const overlay = computed(() => inWorkspace.value && OVERLAY_ROUTES.has(route.path))
const sceneMode = computed(() => {
  if (!inWorkspace.value) return 'hidden'
  if (route.path === '/curve') return 'chart'
  if (route.path === '/complete') return 'results'
  if (docked.value) return 'wizard'
  return 'home'
})
const transitionDirection = ref<'forward' | 'back'>('forward')
const inspecting = ref(false)
const showTargets = ref(true)
const sceneLayout = computed(() => route.path === '/connect' && route.query.hdmi ? '5.0' : speakerScene.value.layout)
const scan = computed(() => {
  if (!inWorkspace.value || route.path === '/device') return null
  const id = route.path === '/' ? workspaceOutput.value :
    typeof route.query.hdmi === 'string' ? route.query.hdmi : config.outputDeviceId
  return id ? getRoomScan(id, sceneLayout.value) : null
})
const acousticHints = computed(() => route.path === '/measure' || inspecting.value
  ? placementHints.value : speakerScene.value.placementHints ?? [])
const advice = computed(() => scan.value ? suggestTargets(scan.value, acousticHints.value) : {targets: [], hints: [], checked: acousticHints.value})
const canCompare = computed(() => !!advice.value.targets.length && (!overlay.value || inspecting.value)
  && !speakerScene.value.activeChannels?.length && !speakerScene.value.measurementMarkers?.length)
const sceneHints = computed(() => canCompare.value && showTargets.value
  ? [...advice.value.checked, ...advice.value.hints] : advice.value.checked)
watch(
  () => route.path,
  (nextPath, previousPath) => {
    const nextDepth = ROUTE_DEPTH[nextPath] ?? 0
    const previousDepth = ROUTE_DEPTH[previousPath] ?? 0
    transitionDirection.value = nextDepth >= previousDepth ? 'forward' : 'back'
  },
  { flush: 'sync' },
)
watch(() => route.fullPath, () => { inspecting.value = false }, { flush: 'sync' })
const transitionName = computed(() => `route-${transitionDirection.value}`)
const router = useRouter()
const accountLabel = computed(() => {
  if (isPro.value) return `${authStatus.value.display_name || authStatus.value.email} · 专业版`
  if (isSignedIn.value) return `${authStatus.value.display_name || authStatus.value.email} · 免费版`
  if (isGuest.value) return '游客模式'
  return '登录 / 注册'
})

function routeFrameClass(path: string) {
  if (!inWorkspace.value) return 'is-page'
  if (DOCKED_ROUTES.has(path)) return 'is-docked'
  if (OVERLAY_ROUTES.has(path)) return 'is-overlay'
  if (path === '/') return 'is-home'
  return 'is-page'
}

function openAccount() {
  if (isSignedIn.value || isGuest.value) {
    void router.push('/account')
    return
  }
  void router.push({ path: '/login', query: { redirect: route.fullPath } })
}
</script>

<style scoped>
.workspace {
  --callout-bottom: 96px;
  --drawer-width: clamp(338px, 40vw, 436px);
  --rail: clamp(304px, 37vw, 380px);
  position: relative;
  min-width: 800px;
  min-height: 650px;
  height: 100%;
  overflow: hidden;
  background: var(--metro-canvas, #f3f6fa);
  color: var(--metro-text, #102a43);
  isolation: isolate;
}
.workspace > .scene.embedded {
  position: absolute;
  z-index: 0;
  top: 0;
  right: 0;
  bottom: 0;
  left: 0;
  width: auto;
  height: auto;
  opacity: 1;
  transform-origin: 50% 48%;
}
.workspace.scene-home:has(.placement-note) :deep(.scene-caption),
.workspace.scene-home:has(.scan-readout) :deep(.scene-caption) { visibility: hidden; }
.workspace.scene-home > .scene {
  --scan-top: 108px;
  --note-bottom: 122px;
  --callout-bottom: 124px;
}
.workspace.inspecting > .scene { --scan-top: 50px; }
.workspace.scene-home:has(.upmix-trigger[aria-expanded="true"]) > .scene {
  --scan-top: 24px;
  --note-bottom: 24px;
  right: calc(var(--drawer-width) + 24px);
  top: 86px;
  bottom: 100px;
  --callout-bottom: 4px;
}
.workspace.scene-wizard > .scene {
  --callout-bottom: 10px;
  left: calc(var(--rail) + 22px);
  top: 46px;
  right: 18px;
  bottom: clamp(100px, 15vh, 118px);
}
.workspace.scene-chart > .scene {
  --callout-bottom: 12px;
  top: clamp(-152px, -15vh, -96px);
  right: 9%;
  bottom: 31vh;
  left: 9%;
  opacity: .62;
  transform: scale(.94);
}
.workspace.scene-results > .scene {
  --callout-bottom: 14px;
  top: clamp(-168px, -18vh, -112px);
  right: 12%;
  bottom: 36vh;
  left: 12%;
  opacity: .5;
  transform: scale(.9);
}
.workspace.scene-hidden > .scene {
  opacity: 0;
  pointer-events: none;
}
.workspace.inspecting > .scene {
  --callout-bottom: 24px;
  top: 16px;
  right: 20px;
  bottom: 16px;
  left: 20px;
  opacity: 1;
  transform: scale(1);
}
.route-frame {
  position: absolute;
  inset: 0;
  z-index: 1;
  width: 100%;
  height: 100%;
  min-width: 0;
  min-height: 0;
  overflow: hidden;
}
.route-frame > :deep(.task) {
  width: 100%;
  height: 100%;
  min-width: 0;
  min-height: 0;
}
.route-frame.is-docked { padding-left: 16px; }
.route-frame.is-home,
.route-frame.is-docked {
  pointer-events: none;
}
.route-frame.is-overlay {
  padding: clamp(112px, 17vh, 136px) clamp(24px, 5vw, 52px) 18px;
  pointer-events: none;
}
.route-frame.is-overlay > :deep(.task) {
  pointer-events: auto;
}
.route-frame.is-overlay > :deep(.complete-page) {
  padding: 0;
}
.scan-toggle {
  position: absolute; right: 22px; top: 62px; z-index: 2;
  border: 1px solid #9fbad3; color: #005b99; background: white; padding: 8px; font-size: 12px;
}
.scan-toggle[aria-pressed="true"] { background: #0067b8; color: white; }
.inspect-toggle {
  position: absolute;
  z-index: 3;
  top: 14px;
  left: 18px;
  min-height: 34px;
  padding: 7px 12px;
  border: 1px solid var(--metro-border, #c5d2e0);
  border-radius: 0;
  background: var(--metro-surface, #fff);
  box-shadow: none;
  color: var(--metro-text, #102a43);
  font-size: 12px;
  font-weight: 650;
}
.inspect-toggle:hover {
  border-color: var(--metro-accent, #0a64c8);
  background: #eef5fc;
  color: var(--metro-accent, #0a64c8);
}
@media (prefers-reduced-motion: no-preference) {
  .workspace > .scene.embedded {
    transition:
      top 420ms cubic-bezier(.2, .72, .2, 1),
      right 420ms cubic-bezier(.2, .72, .2, 1),
      bottom 420ms cubic-bezier(.2, .72, .2, 1),
      left 420ms cubic-bezier(.2, .72, .2, 1),
      opacity 220ms ease,
      transform 420ms cubic-bezier(.2, .72, .2, 1);
  }
  .route-forward-enter-active,
  .route-back-enter-active {
    transition: opacity 190ms ease-out, transform 230ms cubic-bezier(.2, .72, .2, 1);
  }
  .route-forward-leave-active,
  .route-back-leave-active {
    transition: opacity 90ms ease-in, transform 110ms ease-in;
  }
  .route-forward-enter-from {
    opacity: 0;
    transform: translate3d(18px, 0, 0);
  }
  .route-forward-leave-to {
    opacity: 0;
    transform: translate3d(-10px, 0, 0);
  }
  .route-back-enter-from {
    opacity: 0;
    transform: translate3d(-18px, 0, 0);
  }
  .route-back-leave-to {
    opacity: 0;
    transform: translate3d(10px, 0, 0);
  }
}

.global-account {
  max-width: 144px;
  overflow: hidden;
  white-space: nowrap;
  text-overflow: ellipsis;
  position: fixed;
  z-index: 40;
  top: 14px;
  right: 18px;
  display: flex;
  min-height: 34px;
  align-items: center;
  gap: 7px;
  padding: 7px 12px;
  border: 1px solid var(--metro-border, #c5d2e0);
  border-radius: 0;
  background: var(--metro-surface, #fff);
  box-shadow: none;
  color: var(--metro-text, #102a43);
  cursor: pointer;
  font-size: 11px;
  font-weight: 600;
}
.global-account:hover {
  border-color: var(--metro-accent, #0a64c8);
  background: #eef5fc;
  color: var(--metro-accent, #0a64c8);
}
.account-dot {
  width: 7px;
  height: 7px;
  border-radius: 50%;
  background: #8a9ba1;
}
.account-dot.guest { background: #b86a00; }
.account-dot.pro { background: #0f7a4a; }
</style>
