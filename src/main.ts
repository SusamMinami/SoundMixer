import { createApp } from 'vue'
import { createRouter, createWebHashHistory } from 'vue-router'
import App from './App.vue'
import Welcome from './views/Welcome.vue'
import DeviceSelect from './views/DeviceSelect.vue'
import ConnectPhone from './views/ConnectPhone.vue'
import LevelCalibration from './views/LevelCalibration.vue'
import PlacementGuide from './views/PlacementGuide.vue'
import Measure from './views/Measure.vue'
import CurveEdit from './views/CurveEdit.vue'
import Complete from './views/Complete.vue'
import Login from './views/Login.vue'
import Account from './views/Account.vue'
import { refreshAuthStatus } from './stores/account'
import './style.css'

const routes = [
  { path: '/login', component: Login, meta: { public: true } },
  { path: '/', component: Welcome },
  { path: '/account', component: Account },
  { path: '/device', component: DeviceSelect },
  { path: '/connect', component: ConnectPhone },
  { path: '/level', component: LevelCalibration },
  { path: '/placement', component: PlacementGuide },
  { path: '/measure', component: Measure },
  { path: '/curve', component: CurveEdit },
  { path: '/complete', component: Complete },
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
