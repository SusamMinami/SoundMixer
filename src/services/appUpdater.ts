import { isTauri } from '@tauri-apps/api/core'
import { getVersion } from '@tauri-apps/api/app'
import { relaunch } from '@tauri-apps/plugin-process'
import { check, type Update } from '@tauri-apps/plugin-updater'
import { reactive } from 'vue'

export type UpdateStatus =
  | 'idle'
  | 'checking'
  | 'available'
  | 'downloading'
  | 'installing'
  | 'error'

export const appUpdate = reactive({
  status: 'idle' as UpdateStatus,
  currentVersion: '',
  availableVersion: '',
  notes: '',
  downloadedBytes: 0,
  totalBytes: 0,
  error: '',
  dismissed: false,
})

let pendingUpdate: Update | null = null
let automaticCheckStarted = false

export async function initializeUpdater(): Promise<void> {
  if (automaticCheckStarted || !isTauri()) return
  automaticCheckStarted = true
  appUpdate.currentVersion = await getVersion().catch(() => '')
  window.setTimeout(() => {
    void checkForUpdates(false)
  }, 3_000)
}

export async function checkForUpdates(manual = true): Promise<boolean> {
  if (!isTauri() || appUpdate.status === 'downloading' || appUpdate.status === 'installing') {
    return false
  }
  appUpdate.status = 'checking'
  appUpdate.error = ''
  appUpdate.dismissed = false
  try {
    await pendingUpdate?.close()
    pendingUpdate = await check({ timeout: 15_000 })
    if (!pendingUpdate) {
      appUpdate.status = 'idle'
      if (manual) appUpdate.error = '当前已经是最新版本'
      return false
    }
    appUpdate.currentVersion = pendingUpdate.currentVersion
    appUpdate.availableVersion = pendingUpdate.version
    appUpdate.notes = pendingUpdate.body ?? ''
    appUpdate.status = 'available'
    return true
  } catch (error) {
    appUpdate.status = manual ? 'error' : 'idle'
    if (manual) {
      appUpdate.error = error instanceof Error ? error.message : String(error)
    }
    return false
  }
}

export async function installAvailableUpdate(): Promise<void> {
  if (!pendingUpdate || appUpdate.status !== 'available') return
  appUpdate.status = 'downloading'
  appUpdate.downloadedBytes = 0
  appUpdate.totalBytes = 0
  appUpdate.error = ''
  try {
    await pendingUpdate.downloadAndInstall((event) => {
      if (event.event === 'Started') {
        appUpdate.totalBytes = event.data.contentLength ?? 0
      } else if (event.event === 'Progress') {
        appUpdate.downloadedBytes += event.data.chunkLength
      } else {
        appUpdate.status = 'installing'
      }
    })
    appUpdate.status = 'installing'
    await relaunch()
  } catch (error) {
    appUpdate.status = 'error'
    appUpdate.error = error instanceof Error ? error.message : String(error)
  }
}

export function dismissUpdate(): void {
  appUpdate.dismissed = true
}
