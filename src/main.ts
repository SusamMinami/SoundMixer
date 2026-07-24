import { createApp } from 'vue'
import { createRouter, createWebHashHistory } from 'vue-router'
import App from './App.vue'
import { refreshAuthStatus } from './stores/account'
import './style.css'

document.documentElement.dataset.platform = navigator.userAgent.includes('Windows')
  ? 'windows'
  : 'macos'

const routes = [
  { path: '/login', component: () => import('./views/Login.vue'), meta: { public: true } },
  { path: '/', component: () => import('./views/Welcome.vue') },
  { path: '/account', component: () => import('./views/Account.vue') },
  { path: '/device', component: () => import('./views/DeviceSelect.vue') },
  { path: '/connect', component: () => import('./views/ConnectPhone.vue') },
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

router.beforeEach(async (to) => {
  if (to.meta.public) return true
  const status = await refreshAuthStatus()
  if (!status.signed_in) {
    return {
      path: '/login',
      query: { redirect: to.fullPath },
    }
  }
  return true
})

createApp(App).use(router).mount('#app')
