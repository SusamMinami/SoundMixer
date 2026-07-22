import { createApp } from 'vue'
import { createRouter, createWebHashHistory } from 'vue-router'
import App from './App.vue'
import Welcome from './views/Welcome.vue'
import DeviceSelect from './views/DeviceSelect.vue'
import ConnectPhone from './views/ConnectPhone.vue'
import PlacementGuide from './views/PlacementGuide.vue'
import Measure from './views/Measure.vue'
import CurveEdit from './views/CurveEdit.vue'
import Complete from './views/Complete.vue'
import './style.css'

const routes = [
  { path: '/', component: Welcome },
  { path: '/device', component: DeviceSelect },
  { path: '/connect', component: ConnectPhone },
  { path: '/placement', component: PlacementGuide },
  { path: '/measure', component: Measure },
  { path: '/curve', component: CurveEdit },
  { path: '/complete', component: Complete },
]

const router = createRouter({
  history: createWebHashHistory(),
  routes,
})

createApp(App).use(router).mount('#app')
