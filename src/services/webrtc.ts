import {
  speakerLayouts,
  type SpeakerChannelId,
  type SpeakerLayoutId,
} from '../models/speakerLayouts'
import { parseRoomScan, type RoomScan } from '../stores/roomScan'

export interface PeerStatus {
  connected: boolean
  microphoneReady: boolean
  sampleRate: number | null
  state: RTCPeerConnectionState
}

export interface MeasurementCommand {
  type:
    | 'start-measurement'
    | 'stop-measurement'
    | 'measurement-point'
    | 'start-monitor'
    | 'stop-monitor'
  point?: number
  total?: number
  name?: string
  captureId?: number
}

export type RemoteActionId = 'primary' | 'next' | 'back'
export type MobileLevelMode = 'ambient' | 'signal' | 'inactive'

export interface MobileWorkflowAction {
  id: RemoteActionId
  label: string
  enabled: boolean
  kind?: 'primary' | 'secondary'
}

export interface MobileWorkflowState {
  stage: 'ambient' | 'level' | 'subwoofer' | 'placement' | 'distance' | 'measurement' | 'verification' | 'complete'
  eyebrow: string
  title: string
  instruction: string
  placementHint?: string
  levelMode: MobileLevelMode
  levelReference?: {
    noiseRmsDbfs: number
    minimumSignalRmsDbfs: number
    minimumSignalToNoiseDb: number
    maximumPeakDbfs: number
  }
  busy: boolean
  progress?: {
    current: number
    total: number
    label: string
  }
  actions: MobileWorkflowAction[]
}

interface MobileWorkflowCommand extends MobileWorkflowState {
  type: 'workflow-state'
  revision: number
}

export interface AudioFrame {
  sequence?: number
  samples: Float32Array
  sampleRate: number
}

export type PairedAuthRequest =
  | {
      type: 'paired-auth'
      accessToken: string
      licenseToken: string
    }
  | {
      type: 'guest-session'
    }

export interface PairedAuthContext {
  apiUrl: string | null
  signedIn: boolean
  isGuest: boolean
  displayName: string | null
  plan: 'free' | 'pro'
  message: string
  error?: string
}

export interface ScanConfigChannel {
  id: SpeakerChannelId
  label: string
}

export interface ScanConfigMessage {
  type: 'scan-config'
  layout: SpeakerLayoutId
  channels: ScanConfigChannel[]
}

export interface ScanConfigCancelMessage {
  type: 'scan-config-cancel'
}

interface PairRecord {
  offer?: RTCSessionDescriptionInit
  answer?: RTCSessionDescriptionInit
  expiresAt: number
}

export class DesktopMeasurementPeer {
  private connection: RTCPeerConnection | null = null
  private channel: RTCDataChannel | null = null
  private pairingCode = ''
  private signalingBase = ''
  private pollTimer: number | null = null
  private microphoneReady = false
  private microphoneSampleRate: number | null = null
  private readonly statusListeners = new Set<(status: PeerStatus) => void>()
  private readonly audioListeners = new Set<(frame: AudioFrame) => void>()
  private readonly remoteActionListeners = new Set<(action: RemoteActionId) => void>()
  private readonly authRequestListeners = new Set<(request: PairedAuthRequest) => void>()
  private readonly roomScanListeners = new Set<(scan: RoomScan) => void>()
  private scanConfig: ScanConfigMessage | null = null
  private workflowRevision = 0
  private readonly pendingStops = new Map<number, {
    resolve: () => void
    reject: (error: Error) => void
    timeout: number
  }>()

  async createPairing(
    signalingBase: string,
    mobilePageBase = signalingBase,
  ): Promise<{ code: string; url: string }> {
    this.close()
    this.signalingBase = signalingBase.replace(/\/$/, '')
    this.pairingCode = createPairingCode()
    const signalingHost = new URL(this.signalingBase).hostname
    const localSignaling = signalingHost === '127.0.0.1' || signalingHost === 'localhost'
    this.connection = new RTCPeerConnection({
      iceServers: localSignaling ? [] : [{ urls: 'stun:stun.cloudflare.com:3478' }],
    })
    this.channel = this.connection.createDataChannel('measurement', {
      ordered: true,
    })
    this.channel.binaryType = 'arraybuffer'
    this.channel.onopen = () => {
      this.sendScanConfig()
      this.emitStatus()
    }
    this.channel.onclose = () => this.emitStatus()
    this.channel.onmessage = (event) => {
      if (typeof event.data === 'string') {
        try {
          const message = JSON.parse(event.data)
          if (message.type === 'microphone-ready') {
            this.microphoneReady = true
            this.microphoneSampleRate = Number(message.sampleRate) || null
            this.emitStatus()
          } else if (message.type === 'measurement-stopped') {
            const captureId = Number(message.captureId)
            const pending = this.pendingStops.get(captureId)
            if (pending) {
              window.clearTimeout(pending.timeout)
              this.pendingStops.delete(captureId)
              pending.resolve()
            }
          } else if (
            message.type === 'remote-action'
            && Number(message.revision) === this.workflowRevision
            && isRemoteActionId(message.action)
          ) {
            this.remoteActionListeners.forEach((listener) => listener(message.action))
          } else if (
            message.type === 'paired-auth'
            && typeof message.accessToken === 'string'
            && typeof message.licenseToken === 'string'
          ) {
            this.authRequestListeners.forEach((listener) => listener({
              type: 'paired-auth',
              accessToken: message.accessToken,
              licenseToken: message.licenseToken,
            }))
          } else if (message.type === 'guest-session') {
            this.authRequestListeners.forEach((listener) => listener({
              type: 'guest-session',
            }))
          } else if (message.type === 'room-scan') {
            if (!this.scanConfig) return
            const scan = parseRoomScan(message, this.scanConfig.layout)
            if (scan) {
              this.roomScanListeners.forEach((listener) => listener(scan))
            }
          }
        } catch {
          // Ignore malformed control messages.
        }
        return
      }
      if (event.data instanceof ArrayBuffer) {
        const view = new DataView(event.data)
        if (view.byteLength < 16 || view.getUint32(0, true) !== 0x544d5043) return
        const sampleRate = view.getUint32(8, true)
        const sampleCount = view.getUint32(12, true)
        const payload = event.data.slice(16)
        const samples = new Float32Array(payload, 0, Math.min(sampleCount, payload.byteLength / 4))
        this.audioListeners.forEach((listener) => listener({ samples, sampleRate, sequence: view.getUint32(4, true) }))
      }
    }
    this.connection.onconnectionstatechange = () => this.emitStatus()

    const offer = await this.connection.createOffer()
    await this.connection.setLocalDescription(offer)
    await waitForIceGathering(this.connection)
    await this.putPairRecord({ offer: this.connection.localDescription! })
    this.pollForAnswer()

    return {
      code: this.pairingCode,
      url: `${mobilePageBase.replace(/\/$/, '')}/?pair=${encodeURIComponent(this.pairingCode)}`,
    }
  }

  onStatus(listener: (status: PeerStatus) => void): () => void {
    this.statusListeners.add(listener)
    listener(this.currentStatus())
    return () => this.statusListeners.delete(listener)
  }

  onAudio(listener: (frame: AudioFrame) => void): () => void {
    this.audioListeners.add(listener)
    return () => this.audioListeners.delete(listener)
  }

  onRemoteAction(listener: (action: RemoteActionId) => void): () => void {
    this.remoteActionListeners.add(listener)
    return () => this.remoteActionListeners.delete(listener)
  }

  onPairedAuthRequest(listener: (request: PairedAuthRequest) => void): () => void {
    this.authRequestListeners.add(listener)
    return () => this.authRequestListeners.delete(listener)
  }

  onRoomScan(listener: (scan: RoomScan) => void): () => void {
    this.roomScanListeners.add(listener)
    return () => this.roomScanListeners.delete(listener)
  }

  publishScanConfig(layout: SpeakerLayoutId): void {
    const definition = speakerLayouts[layout]
    if (!definition) {
      this.cancelScanConfig()
      return
    }
    this.scanConfig = {
      type: 'scan-config',
      layout,
      channels: definition.speakers.map((speaker) => ({
        id: speaker.id,
        label: speaker.label,
      })),
    }
    this.sendScanConfig()
  }

  cancelScanConfig(): void {
    const hadConfig = this.scanConfig !== null
    this.scanConfig = null
    if (!hadConfig || this.channel?.readyState !== 'open') return
    const message: ScanConfigCancelMessage = { type: 'scan-config-cancel' }
    try {
      this.channel.send(JSON.stringify(message))
    } catch {
      // Pairing and measurement continue even if the scan hint cannot be sent.
    }
  }

  send(command: MeasurementCommand): void {
    if (this.channel?.readyState !== 'open') {
      throw new Error('手机测量端尚未连接')
    }
    this.channel.send(JSON.stringify(command))
  }

  publishWorkflow(state: MobileWorkflowState): void {
    if (this.channel?.readyState !== 'open') return
    const command: MobileWorkflowCommand = {
      type: 'workflow-state',
      revision: ++this.workflowRevision,
      ...state,
    }
    this.channel.send(JSON.stringify(command))
  }

  publishAuthContext(context: PairedAuthContext): void {
    if (this.channel?.readyState !== 'open') return
    this.channel.send(JSON.stringify({
      type: 'auth-context',
      ...context,
    }))
  }

  stopMeasurement(captureId: number, timeoutMs = 3000): Promise<void> {
    if (this.pendingStops.has(captureId)) {
      return Promise.reject(new Error('录音停止请求重复'))
    }
    return new Promise((resolve, reject) => {
      const timeout = window.setTimeout(() => {
        this.pendingStops.delete(captureId)
        reject(new Error('手机未确认录音结束，请检查连接后重试'))
      }, timeoutMs)
      this.pendingStops.set(captureId, { resolve, reject, timeout })
      try {
        this.send({ type: 'stop-measurement', captureId })
      } catch (error) {
        window.clearTimeout(timeout)
        this.pendingStops.delete(captureId)
        reject(error instanceof Error ? error : new Error(String(error)))
      }
    })
  }

  close(): void {
    if (this.pollTimer !== null) window.clearTimeout(this.pollTimer)
    this.pollTimer = null
    this.channel?.close()
    this.connection?.close()
    this.channel = null
    this.connection = null
    this.microphoneReady = false
    this.microphoneSampleRate = null
    this.scanConfig = null
    this.workflowRevision = 0
    for (const pending of this.pendingStops.values()) {
      window.clearTimeout(pending.timeout)
      pending.reject(new Error('手机测量连接已关闭'))
    }
    this.pendingStops.clear()
    this.emitStatus()
  }

  private sendScanConfig(): void {
    if (!this.scanConfig || this.channel?.readyState !== 'open') return
    try {
      this.channel.send(JSON.stringify(this.scanConfig))
    } catch {
      // The pending config is retried when the channel next opens.
    }
  }

  private pollForAnswer = async (): Promise<void> => {
    if (!this.connection || this.connection.remoteDescription) return
    try {
      const response = await fetch(this.pairEndpoint(), { cache: 'no-store' })
      if (response.ok) {
        const record = await response.json() as PairRecord
        if (record.answer) {
          await this.connection.setRemoteDescription(record.answer)
          return
        }
      }
    } finally {
      this.pollTimer = window.setTimeout(this.pollForAnswer, 1000)
    }
  }

  private async putPairRecord(patch: Partial<PairRecord>): Promise<void> {
    const response = await fetch(this.pairEndpoint(), {
      method: 'PUT',
      headers: { 'content-type': 'application/json' },
      body: JSON.stringify(patch),
    })
    if (!response.ok) throw new Error(`配对服务返回 ${response.status}`)
  }

  private pairEndpoint(): string {
    return `${this.signalingBase}/api/pair/${encodeURIComponent(this.pairingCode)}`
  }

  private emitStatus(): void {
    const status = this.currentStatus()
    this.statusListeners.forEach((listener) => listener(status))
  }

  private currentStatus(): PeerStatus {
    return {
      connected: this.channel?.readyState === 'open',
      microphoneReady: this.microphoneReady,
      sampleRate: this.microphoneSampleRate,
      state: this.connection?.connectionState ?? 'closed',
    }
  }
}

function isRemoteActionId(value: unknown): value is RemoteActionId {
  return value === 'primary' || value === 'next' || value === 'back'
}

function createPairingCode(): string {
  const bytes = crypto.getRandomValues(new Uint8Array(24))
  return btoa(String.fromCharCode(...bytes))
    .replace(/\+/g, '-')
    .replace(/\//g, '_')
    .replace(/=+$/, '')
}

function waitForIceGathering(connection: RTCPeerConnection): Promise<void> {
  if (connection.iceGatheringState === 'complete') return Promise.resolve()
  return new Promise((resolve) => {
    let settled = false
    const finish = () => {
      if (settled) return
      settled = true
      window.clearTimeout(timeout)
      connection.removeEventListener('icegatheringstatechange', listener)
      resolve()
    }
    const listener = () => {
      if (connection.iceGatheringState === 'complete') {
        finish()
      }
    }
    const timeout = window.setTimeout(finish, 5000)
    connection.addEventListener('icegatheringstatechange', listener)
  })
}

export const measurementPeer = new DesktopMeasurementPeer()
