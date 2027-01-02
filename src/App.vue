<template>
  <div
    class="workspace"
    :class="[
      `scene-${sceneMode}`,
      {
        docked,
        overlay,
        inspecting,
        'is-device-setup': isDeviceSetupPage,
        'is-channel-verification': isChannelVerificationPage,
        'is-connect-page': isMicrophonePage,
        'is-placement-page': isPlacementPage,
      },
    ]"
  >
    <SpeakerLayout3D
      v-if="!isCompletePage && !isMicrophonePage"
      class="scene"
      embedded
      v-bind="speakerScene"
      :layout="sceneLayout"
      :audition-output-device-id="auditionOutputDeviceId"
      :room-scan="scan"
      :targets="advice.targets"
      :show-targets="showTargets && canCompare"
      :placement-hints="sceneHints"
      :placement-summary="speakerScene.placementSummary"
      :placement-mode="isPlacementPage"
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
    <button v-if="canCompare && !isCompletePage && !isChannelVerificationPage && !isMicrophonePage && !isPlacementPage" class="scan-toggle" type="button" :aria-pressed="showTargets"
      @click="showTargets = !showTargets">
      {{ showTargets ? '隐藏建议摆位' : '叠加建议摆位' }}
    </button>
    <button
      v-if="overlay && !isCompletePage"
      class="inspect-toggle"
      type="button"
      :aria-pressed="inspecting"
      @click="inspecting = !inspecting"
    >
      {{ inspecting ? '返回' + (route.path === '/curve' ? '目标曲线' : '方案详情') : placementHints.length ? '查看摆位建议' : '查看音响布局' }}
    </button>
  </div>
  <button
    v-if="isHomePage"
    type="button"
    class="account-entry"
    :title="accountHint"
    :aria-label="accountHint"
    @click="openAccount"
  >
    <svg viewBox="0 0 24 24" aria-hidden="true" focusable="false">
      <circle cx="12" cy="7.1" r="5.2" />
      <path d="M1.5 22.7v-1.3c0-3.45 4.15-5.4 10.5-5.4s10.5 1.95 10.5 5.4v1.3Z" />
    </svg>
    <span>v{{ appUpdate.currentVersion || '—' }}</span>
    <span v-if="appUpdate.status === 'available'" class="home-update-dot" aria-hidden="true"></span>
  </button>
  <UpdateNotice v-if="!isCompletePage && !isDeviceSetupPage && !isChannelVerificationPage && !isMicrophonePage && !isPlacementPage" />
</template>

<script setup lang="ts">
import { isTauri } from '@tauri-apps/api/core'
import { getCurrentWindow } from '@tauri-apps/api/window'
import { computed, defineAsyncComponent, onMounted, onUnmounted, ref, watch } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import UpdateNotice from './components/UpdateNotice.vue'
import {
  appUpdate,
  initializeUpdater,
} from './services/appUpdater'
import { placementHints } from './stores/placement'
import { getRoomScan } from './stores/roomScan'
import { config } from './stores/tuning'
import { suggestTargets } from './models/roomTargets'
import { platformCapabilities } from './stores/platform'
import { speakerScene, workspaceOutput } from './stores/speakerScene'

const SpeakerLayout3D = defineAsyncComponent(() => import('./components/SpeakerLayout3D.vue'))
const nativeTitlebarOverlay = isTauri() && platformCapabilities.platform === 'macos'
if (nativeTitlebarOverlay) {
  document.documentElement.dataset.nativeTitlebar = 'overlay'
} else {
  delete document.documentElement.dataset.nativeTitlebar
}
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
const OVERLAY_ROUTES = new Set(['/curve'])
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
  '/account': 1,
}

const route = useRoute()
const router = useRouter()
const inWorkspace = computed(() => true)
const isCompletePage = computed(() => route.path === '/complete')
const isHomePage = computed(() => route.path === '/')
const isAccountPage = computed(() => route.path === '/account')
const isDeviceSetupPage = computed(() => route.path === '/device')
const isChannelVerificationPage = computed(() => route.path === '/channels')
const isMicrophonePage = computed(() => ['/connect', '/ambient', '/level'].includes(route.path))
const isPlacementPage = computed(() => route.path === '/placement')
const docked = computed(() => inWorkspace.value && DOCKED_ROUTES.has(route.path))
const overlay = computed(() => inWorkspace.value && OVERLAY_ROUTES.has(route.path))
const sceneMode = computed(() => {
  if (!inWorkspace.value) return 'hidden'
  if (route.path === '/curve') return 'chart'
  if (route.path === '/complete') return 'results'
  if (isAccountPage.value) return 'hidden'
  if (isMicrophonePage.value) return 'hidden'
  if (docked.value) return 'wizard'
  return 'home'
})
const transitionDirection = ref<'forward' | 'back'>('forward')
const inspecting = ref(false)
const showTargets = ref(true)
const sceneLayout = computed(() => ['/connect', '/ambient', '/level'].includes(route.path) && route.query.hdmi ? '5.0' : speakerScene.value.layout)
const auditionOutputDeviceId = computed(() => {
  // Home and setup have a display-selected endpoint independent of an old
  // measurement. Never implicitly audition the stale session or OS default.
  if (isAccountPage.value) return null
  if (route.path === '/' || route.path === '/device') {
    return speakerScene.value.auditionOutputDeviceId || null
  }
  // A compressed transport scene is not a direct PCM speaker-addressing test.
  if (route.path === '/hdmi-50' || route.query.hdmi) return null
  return config.outputDeviceId || null
})
const scan = computed(() => {
  if (
    !inWorkspace.value
    || route.path === '/device'
    || isAccountPage.value
    || isChannelVerificationPage.value
    || isPlacementPage.value
  ) return null
  const id = route.path === '/' ? workspaceOutput.value :
    typeof route.query.hdmi === 'string' ? route.query.hdmi : config.outputDeviceId
  return id ? getRoomScan(id, sceneLayout.value) : null
})
const acousticHints = computed(() => route.path === '/measure' || inspecting.value
  ? placementHints.value : speakerScene.value.placementHints ?? [])
const advice = computed(() => scan.value ? suggestTargets(scan.value, acousticHints.value) : {targets: [], hints: [], checked: acousticHints.value})
const canCompare = computed(() => !!advice.value.targets.length && (!overlay.value || inspecting.value)
  && !isCompletePage.value && !isAccountPage.value && !isChannelVerificationPage.value
  && !isMicrophonePage.value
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

const accountHint = computed(() => {
  const version = appUpdate.currentVersion ? ` · v${appUpdate.currentVersion}` : ''
  const notice = appUpdate.status === 'available' ? ' · 有新版本' : ''
  return `账户与授权${version}${notice}`
})

function openAccount() {
  void router.push('/account')
}

const TITLEBAR_DRAG_BAR_SELECTOR = '.page-top-bar, .dashboard > .top-layer'
const TITLEBAR_INTERACTIVE_SELECTOR = [
  'a',
  'button',
  'input',
  'select',
  'textarea',
  'label',
  'summary',
  '[contenteditable]:not([contenteditable="false"])',
  '[tabindex]:not([tabindex="-1"])',
  '[role="button"]',
  '[role="link"]',
  '[role="menuitem"]',
  '[role="tab"]',
  '[role="checkbox"]',
  '[role="radio"]',
  '[role="switch"]',
  '[role="option"]',
  '[role="combobox"]',
  '[data-titlebar-no-drag]',
].join(',')

function handleMacTitlebarMouseDown(event: MouseEvent) {
  if (!nativeTitlebarOverlay || event.button !== 0) return
  const target = event.target
  if (!(target instanceof Element)) return
  const inTopBar = target.closest(TITLEBAR_DRAG_BAR_SELECTOR)
  const titlebarHeight = Number.parseFloat(
    getComputedStyle(document.documentElement).getPropertyValue('--titlebar-height'),
  ) || 34
  const inAccountTopStrip = event.clientY <= titlebarHeight && target.closest('.account-page')
  if (!inTopBar && !inAccountTopStrip) return
  if (target.closest(TITLEBAR_INTERACTIVE_SELECTOR)) return
  event.preventDefault()
  void getCurrentWindow().startDragging().catch(() => {})
}

onMounted(() => {
  void initializeUpdater()
  window.addEventListener('mousedown', handleMacTitlebarMouseDown, true)
})
onUnmounted(() => window.removeEventListener('mousedown', handleMacTitlebarMouseDown, true))

function routeFrameClass(path: string) {
  if (!inWorkspace.value) return 'is-page'
  if (path === '/complete') return 'is-complete'
  if (DOCKED_ROUTES.has(path)) return 'is-docked'
  if (OVERLAY_ROUTES.has(path)) return 'is-overlay'
  if (path === '/') return 'is-home'
  return 'is-page'
}

</script>

<style scoped>
.workspace {
  --callout-bottom: 96px;
  --drawer-width: clamp(312px, 38.5vw, 720px);
  --home-motion-duration: 360ms;
  --home-motion-ease: cubic-bezier(.22, .61, .36, 1);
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
.workspace.scene-home {
  background: var(--scene-canvas);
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
  --scan-top: 78px;
  --note-bottom: 122px;
  --callout-bottom: 77px;
}
.workspace.inspecting > .scene { --scan-top: 50px; }
.workspace.scene-home:has(.upmix-trigger[aria-expanded="true"]) > .scene {
  right: var(--drawer-width);
}
.workspace.scene-wizard > .scene {
  --callout-bottom: 10px;
  left: calc(var(--rail) + 22px);
  top: 46px;
  right: 18px;
  bottom: clamp(100px, 15vh, 118px);
}
.workspace.scene-wizard.is-device-setup > .scene {
  left: calc(var(--rail) + 22px);
  top: calc(var(--titlebar-height, 34px) + 8px);
  right: 16px;
  bottom: 62px;
}
.workspace.scene-wizard.is-channel-verification {
  background: var(--scene-canvas);
}
.workspace.is-connect-page {
  background: var(--scene-canvas);
}
.workspace.scene-wizard.is-placement-page {
  background: var(--scene-canvas);
}
.workspace.scene-wizard.is-channel-verification > .scene {
  --callout-bottom: 20px;
  left: 0;
  top: var(--titlebar-height, 34px);
  right: 0;
  bottom: 54px;
  transform: none;
}
.workspace.scene-wizard.is-placement-page > .scene {
  --callout-bottom: 0px;
  left: 0;
  top: 145px;
  right: 0;
  bottom: 185px;
  transform: none;
}
.workspace.scene-wizard.is-placement-page:has(.wizard-container.placement-passed) > .scene,
.workspace.scene-wizard.is-placement-page:has(.wizard-container.placement-warning) > .scene {
  top: 175px;
  bottom: 205px;
}
.workspace.scene-wizard.is-placement-page:has(.wizard-container.placement-failed) > .scene {
  visibility: hidden;
  opacity: 0;
  pointer-events: none;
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
.route-frame.is-complete {
  pointer-events: auto;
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
      top var(--home-motion-duration) var(--home-motion-ease),
      right var(--home-motion-duration) var(--home-motion-ease),
      bottom var(--home-motion-duration) var(--home-motion-ease),
      left var(--home-motion-duration) var(--home-motion-ease),
      opacity 220ms ease,
      transform var(--home-motion-duration) var(--home-motion-ease);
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

.account-entry {
  position: fixed;
  z-index: 40;
  inset: 0 0 auto auto;
  display: flex;
  align-items: center;
  justify-content: center;
  gap: 6px;
  width: var(--home-tools-space, clamp(104px, 12vw, 136px));
  height: var(--titlebar-height, 34px);
  padding: 0 6px;
  background: transparent;
  border: 0;
  border-radius: 0;
  color: var(--metro-text, #102a43);
  font: 500 clamp(13px, 1.2vw, 16px) "Segoe UI", "PingFang SC", sans-serif;
  font-variant-numeric: tabular-nums;
  cursor: pointer;
}
.account-entry:hover, .account-entry:focus-visible {
  background: #e7f2fc;
  color: var(--metro-accent, #0a64c8);
}
.account-entry svg {
  flex: none;
  width: 16px;
  height: 16px;
  fill: none;
  stroke: currentColor;
  stroke-width: 1.8;
  stroke-linejoin: round;
}
.home-update-dot {
  width: 6px;
  height: 6px;
  border-radius: 50%;
  background: var(--metro-accent, #0a64c8);
}
</style>
