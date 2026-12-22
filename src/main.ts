import { invoke, isTauri } from '@tauri-apps/api/core'
import { createApp } from 'vue'
import { createRouter, createWebHashHistory } from 'vue-router'
import App from './App.vue'
import { installLocalControl } from './services/localControl'
import { installButtonFeedback } from './services/buttonFeedback'
import { refreshAuthStatus } from './stores/account'
import { refreshPlatformCapabilities } from './stores/platform'
import { restoreMeasurementSession } from './stores/tuning'
import './style.css'

const routes = [
  { path: '/login', component: () => import('./views/Login.vue'), meta: { public: true } },
  { path: '/', component: () => import('./views/Welcome.vue') },
  { path: '/account', component: () => import('./views/Account.vue') },
  { path: '/device', component: () => import('./views/DeviceSelect.vue') },
  { path: '/channels', component: () => import('./views/ChannelVerification.vue') },
  { path: '/connect', component: () => import('./views/ConnectPhone.vue') },
  { path: '/hdmi-50', component: () => import('./views/HdmiSweep.vue') },
  { path: '/ambient', component: () => import('./views/AmbientNoise.vue') },
  { path: '/level', component: () => import('./views/LevelCalibration.vue') },
  { path: '/subwoofer', component: () => import('./views/SubwooferCalibration.vue') },
  { path: '/placement', component: () => import('./views/PlacementGuide.vue') },
  { path: '/distance', component: () => import('./views/DistanceCalibration.vue') },
  { path: '/measure', component: () => import('./views/Measure.vue') },
  { path: '/curve', component: () => import('./views/CurveEdit.vue') },
  { path: '/complete', component: () => import('./views/Complete.vue') },
]

const router = createRouter({
  history: createWebHashHistory(),
  routes,
})

async function bootstrap() {
  try {
    await refreshPlatformCapabilities()
  } catch (error) {
    console.error('Unable to read platform capabilities', error)
  }
  try {
    const auth = await refreshAuthStatus()
    if (auth.signed_in) await restoreMeasurementSession()
  } catch (error) {
    console.error('Unable to restore measurement session', error)
  }
  if (isTauri()) {
    const hdmi = await invoke<string | null>('hdmi_pairing_output').catch(() => null)
    if (hdmi) await router.replace({ path: '/connect', query: { hdmi } })
  }
  createApp(App).use(router).mount('#app')
  installButtonFeedback()
  if (isTauri()) await installLocalControl(router).catch(console.error)
}

void bootstrap()
