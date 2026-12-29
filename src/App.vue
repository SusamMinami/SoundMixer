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
      :audition-output-device-id="auditionOutputDeviceId"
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
    type="button"
    class="version-chip"
    :class="{ available: updateAvailable, failed: updateFailed }"
    :disabled="updateBusy"
    :title="updateHint"
    :aria-label="updateFailed ? updateHint : undefined"
    @click="handleVersionClick"
  >
    <svg
      v-if="updateFailed"
      class="version-icon"
      viewBox="0 0 24 24"
      aria-hidden="true"
      focusable="false"
    >
      <path
        d="M12 3a1 1 0 0 1 .87.5l8.5 14.5A1 1 0 0 1 20.5 19.5h-17A1 1 0 0 1 2.63 18L11.13 3.5A1 1 0 0 1 12 3Z"
        fill="none"
        stroke="currentColor"
        stroke-width="1.6"
        stroke-linejoin="round"
      />
      <path d="M12 9v4.5" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" />
      <circle cx="12" cy="16.2" r="1" fill="currentColor" />
    </svg>
    <template v-else>
      <span class="version-tag">v{{ appUpdate.currentVersion || '—' }}</span>
      <span class="version-state">{{ versionLabel }}</span>
      <span v-if="updateAvailable" class="version-cta">更新</span>
    </template>
  </button>
  <UpdateNotice />
</template>

<script setup lang="ts">
import { computed, defineAsyncComponent, onMounted, ref, watch } from 'vue'
import { useRoute } from 'vue-router'
import UpdateNotice from './components/UpdateNotice.vue'
import {
  appUpdate,
  checkForUpdates,
  initializeUpdater,
  installAvailableUpdate,
} from './services/appUpdater'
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
}

const route = useRoute()
const inWorkspace = computed(() => true)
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
const auditionOutputDeviceId = computed(() => {
  // Home and setup have a display-selected endpoint independent of an old
  // measurement. Never implicitly audition the stale session or OS default.
  if (route.path === '/' || route.path === '/device') {
    return speakerScene.value.auditionOutputDeviceId || null
  }
  // A compressed transport scene is not a direct PCM speaker-addressing test.
  if (route.path === '/hdmi-50' || route.query.hdmi) return null
  return config.outputDeviceId || null
})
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

const updateAvailable = computed(() => appUpdate.status === 'available')
const updateFailed = computed(() => appUpdate.status === 'error')
const updateBusy = computed(() => (
  appUpdate.status === 'checking'
  || appUpdate.status === 'downloading'
  || appUpdate.status === 'installing'
))
const versionLabel = computed(() => {
  switch (appUpdate.status) {
    case 'checking':
      return '正在检查更新…'
    case 'available':
      return appUpdate.availableVersion ? `新版本 v${appUpdate.availableVersion}` : '有新版本'
    case 'downloading':
      return appUpdate.totalBytes
        ? `下载中 ${Math.min(100, Math.round(appUpdate.downloadedBytes / appUpdate.totalBytes * 100))}%`
        : '下载中…'
    case 'installing':
      return '正在安装…'
    case 'error':
      return appUpdate.error || '检查更新失败'
    default:
      return '检查更新'
  }
})
const updateHint = computed(() => {
  if (updateFailed.value) return appUpdate.error || '检查更新失败'
  if (updateAvailable.value) return '下载并安装新版本'
  return appUpdate.error || '检查是否有新版本'
})

async function handleVersionClick() {
  if (appUpdate.status === 'available') {
    await installAvailableUpdate()
    return
  }
  if (updateBusy.value) return
  await checkForUpdates(true)
}

onMounted(() => {
  void initializeUpdater()
})

function routeFrameClass(path: string) {
  if (!inWorkspace.value) return 'is-page'
  if (DOCKED_ROUTES.has(path)) return 'is-docked'
  if (OVERLAY_ROUTES.has(path)) return 'is-overlay'
  if (path === '/') return 'is-home'
  return 'is-page'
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

.version-chip {
  max-width: min(360px, 46vw);
  position: fixed;
  z-index: 40;
  top: 14px;
  right: 18px;
  display: flex;
  min-height: 34px;
  align-items: center;
  gap: 8px;
  padding: 5px 12px;
  border: 1px solid var(--metro-border, #c5d2e0);
  border-radius: 17px;
  background: var(--metro-surface, #fff);
  box-shadow: 0 2px 8px rgba(16, 42, 67, 0.08);
  color: var(--metro-text, #102a43);
  cursor: pointer;
  font-size: 11px;
  font-weight: 600;
}
.version-chip:hover:not(:disabled) {
  border-color: var(--metro-accent, #0a64c8);
  background: #eef5fc;
  color: var(--metro-accent, #0a64c8);
}
.version-chip:disabled {
  cursor: default;
  opacity: 0.85;
}
.version-chip.available {
  border-color: #0a64c8;
  background: #0a64c8;
  color: #fff;
}
.version-chip.available:hover:not(:disabled) {
  background: #0957ad;
  color: #fff;
}
.version-chip.failed {
  width: 34px;
  padding: 0;
  justify-content: center;
  border-color: #c0392b;
  color: #c0392b;
}
.version-chip.failed:hover:not(:disabled) {
  border-color: #c0392b;
  background: #fdf0ee;
  color: #c0392b;
}
.version-icon {
  width: 18px;
  height: 18px;
  flex: none;
}
.version-tag {
  flex: none;
  padding: 2px 7px;
  border-radius: 10px;
  background: rgba(10, 100, 200, 0.1);
  color: inherit;
  font-variant-numeric: tabular-nums;
}
.version-chip.available .version-tag {
  background: rgba(255, 255, 255, 0.2);
}
.version-state {
  overflow: hidden;
  white-space: nowrap;
  text-overflow: ellipsis;
}
.version-cta {
  flex: none;
  padding: 2px 8px;
  border-radius: 10px;
  background: #fff;
  color: #0a64c8;
  font-weight: 700;
}
</style>
