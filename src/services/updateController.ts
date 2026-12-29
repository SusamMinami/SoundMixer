// Updater state machine: metadata checks and reviewing are separate from
// downloading/installing. Keep this independent of Tauri for offline tests.
export type UpdateStatus =
  | 'idle'
  | 'checking'
  | 'available'
  | 'downloading'
  | 'installing'
  | 'error'

export interface UpdateState {
  status: UpdateStatus
  currentVersion: string
  availableVersion: string
  notes: string
  downloadedBytes: number
  totalBytes: number
  error: string
  dismissed: boolean
  reviewId: number | null
}

type DownloadEvent =
  | { event: 'Started'; data: { contentLength?: number } }
  | { event: 'Progress'; data: { chunkLength: number } }
  | { event: 'Finished' }

interface UpdateCandidate {
  currentVersion: string
  version: string
  body?: string
  close(): Promise<void>
  downloadAndInstall(onEvent: (event: DownloadEvent) => void): Promise<void>
}

interface UpdateAdapter {
  available(): boolean
  check(): Promise<UpdateCandidate | null>
  relaunch(): Promise<void>
}

export function createUpdateState(): UpdateState {
  return {
    status: 'idle',
    currentVersion: '',
    availableVersion: '',
    notes: '',
    downloadedBytes: 0,
    totalBytes: 0,
    error: '',
    dismissed: false,
    reviewId: null,
  }
}

/** Display the publisher's release notes as plain text, preserving line breaks. */
export function displayUpdateNotes(notes: string): string {
  return notes.trim() ? notes : '发布者未提供更新说明。'
}

export function createUpdateController(state: UpdateState, adapter: UpdateAdapter) {
  let pending: { id: number; update: UpdateCandidate } | null = null
  let nextId = 0
  let inFlight: Promise<boolean> | null = null
  let manualRequested = false
  let hasChecked = false
  let activeInstall: number | null = null
  // A second review of the same artifact also receives a fresh confirmation
  // token; an event from a dismissed or superseded dialog cannot authorize it.
  let reviewed: { token: number; candidateId: number } | null = null

  const errorMessage = (error: unknown) => error instanceof Error ? error.message : String(error)

  async function closeCandidate(candidate: UpdateCandidate | undefined) {
    // A closed/consumed resource must not prevent a fresh metadata check.
    try { await candidate?.close() } catch { /* no pending resource is retained */ }
  }

  function clearReview() {
    reviewed = null
    state.reviewId = null
  }

  function openUpdateReview(): boolean {
    if (!pending || state.status !== 'available') return false
    if (!reviewed) reviewed = { token: ++nextId, candidateId: pending.id }
    state.reviewId = reviewed.token
    state.dismissed = false
    return true
  }

  function dismissUpdate(): void {
    clearReview()
    state.dismissed = true
  }

  function checkForUpdates(manual = true): Promise<boolean> {
    if (!adapter.available() || state.status === 'downloading' || state.status === 'installing') {
      return Promise.resolve(false)
    }
    // A manual click during an automatic metadata check requests its result,
    // never launches a duplicate request or closes the other check's resource.
    if (inFlight) {
      if (manual) manualRequested = true
      return inFlight
    }
    // A delayed startup check cannot replace a manually reviewed candidate.
    if (!manual && hasChecked) return Promise.resolve(state.status === 'available')
    hasChecked = true
    manualRequested = manual
    const previous = pending
    pending = null
    clearReview()
    state.status = 'checking'
    state.error = ''
    state.dismissed = false
    state.availableVersion = ''
    state.notes = ''
    state.downloadedBytes = 0
    state.totalBytes = 0

    const task = Promise.resolve().then(async () => {
      try {
        await closeCandidate(previous?.update)
        const result = await adapter.check()
        if (!result) {
          state.status = 'idle'
          if (manualRequested) state.error = '当前已经是最新版本'
          return false
        }
        pending = { id: ++nextId, update: result }
        state.currentVersion = result.currentVersion
        state.availableVersion = result.version
        state.notes = typeof result.body === 'string' ? result.body : ''
        state.status = 'available'
        if (manualRequested) openUpdateReview()
        return true
      } catch (error) {
        state.status = manualRequested ? 'error' : 'idle'
        if (manualRequested) state.error = errorMessage(error)
        return false
      } finally {
        inFlight = null
        manualRequested = false
      }
    })
    inFlight = task
    return task
  }

  async function confirmUpdate(reviewToken: number | null): Promise<boolean> {
    // Only the visible review dialog's explicit confirm button passes a token.
    // Opening the review, inspecting notes, dismissing, and checking versions
    // cannot reach the installer; stale or duplicate confirmations are denied.
    if (
      reviewToken === null
      || !pending
      || !reviewed
      || reviewed.token !== reviewToken
      || reviewed.candidateId !== pending.id
      || state.reviewId !== reviewToken
      || state.status !== 'available'
    ) return false

    const chosen = pending
    pending = null
    clearReview()
    activeInstall = chosen.id
    state.status = 'downloading'
    state.dismissed = false
    state.downloadedBytes = 0
    state.totalBytes = 0
    state.error = ''

    try {
      // The same metadata resource that was reviewed is handed to Tauri's
      // existing signed download+install implementation. No alternate URL,
      // signature check or updater permission is introduced here.
      await chosen.update.downloadAndInstall((event) => {
        if (activeInstall !== chosen.id) return
        if (event.event === 'Started') {
          state.totalBytes = event.data.contentLength ?? 0
        } else if (event.event === 'Progress') {
          state.downloadedBytes += event.data.chunkLength
        } else {
          state.status = 'installing'
        }
      })
    } catch (error) {
      state.status = 'error'
      state.error = errorMessage(error)
      return false
    } finally {
      activeInstall = null
      await closeCandidate(chosen.update)
    }

    state.status = 'installing'
    try {
      await adapter.relaunch()
      return true
    } catch {
      state.status = 'error'
      state.error = '安装已完成，但未能自动重启。请手动重启应用。'
      return false
    }
  }

  return { checkForUpdates, openUpdateReview, dismissUpdate, confirmUpdate }
}
