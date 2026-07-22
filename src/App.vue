<template>
  <router-view />
</template>

<script setup lang="ts">
import { ref } from 'vue'

export interface TuningConfig {
  deviceType: 'wired' | 'bluetooth-pc' | 'bluetooth-phone' | '2.1' | null
  connectionMode: 'web' | 'app' | 'usb'
  hasKnobs: boolean
  hasOfficialApp: boolean
  eqBands: number
  targetCurve: 'harman' | 'bk' | 'flat'
  customCurve: number[]
  measurementPoints: number
  useMixedPhase: boolean
  bassAdjust: number
  trebleAdjust: number
}

export const config = ref<TuningConfig>({
  deviceType: null,
  connectionMode: 'web',
  hasKnobs: false,
  hasOfficialApp: false,
  eqBands: 5,
  targetCurve: 'harman',
  customCurve: [],
  measurementPoints: 5,
  useMixedPhase: true,
  bassAdjust: 3,
  trebleAdjust: -2,
})

export const phoneConnected = ref(false)
export const serverUrl = ref('')
</script>
