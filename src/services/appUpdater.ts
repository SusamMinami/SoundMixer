import { isTauri } from '@tauri-apps/api/core'
import { getVersion } from '@tauri-apps/api/app'
import { relaunch } from '@tauri-apps/plugin-process'
import { check } from '@tauri-apps/plugin-updater'
import { reactive } from 'vue'
import { createUpdateController, createUpdateState } from './updateController'

export const appUpdate = reactive(createUpdateState())

export const {
  checkForUpdates,
  openUpdateReview,
  dismissUpdate,
  confirmUpdate,
} = createUpdateController(appUpdate, {
  available: isTauri,
  check: () => check({ timeout: 15_000 }),
  relaunch,
})

let automaticCheckStarted = false

export async function initializeUpdater(): Promise<void> {
  if (automaticCheckStarted || !isTauri()) return
  automaticCheckStarted = true
  appUpdate.currentVersion = await getVersion().catch(() => '')
  window.setTimeout(() => {
    void checkForUpdates(false)
  }, 3_000)
}
