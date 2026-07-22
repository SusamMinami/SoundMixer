<template>
  <WizardLayout
    title="连接手机麦克风"
    :current-step="2"
    :total-steps="6"
    :can-proceed="phoneConnected"
    next-text="继续：摆位引导"
    @next="next"
    @back="back"
  >
    <div class="connect-phone">
      <div class="connection-methods card">
        <h3>选择连接方式</h3>
        <div class="method-tabs">
          <button 
            class="method-tab" 
            :class="{ active: config.connectionMode === 'web' }"
            @click="config.connectionMode = 'web'"
          >
            <span class="method-icon">🌐</span>
            <span class="method-name">网页扫码（推荐）</span>
            <span class="method-desc">无需下载App</span>
          </button>
          <button 
            class="method-tab"
            :class="{ active: config.connectionMode === 'app' }"
            @click="config.connectionMode = 'app'"
          >
            <span class="method-icon">📱</span>
            <span class="method-name">调音专家App</span>
            <span class="method-desc">蓝牙有线场景使用</span>
          </button>
          <button 
            class="method-tab"
            :class="{ active: config.connectionMode === 'usb' }"
            @click="config.connectionMode = 'usb'"
          >
            <span class="method-icon">🎤</span>
            <span class="method-name">USB测量麦克风</span>
            <span class="method-desc">专业级精度</span>
          </button>
        </div>
      </div>

      <!-- 网页扫码模式 -->
      <div v-if="config.connectionMode === 'web'" class="qrcode-section card">
        <h3>用手机浏览器扫描二维码</h3>
        <div class="qrcode-container">
          <div class="qrcode-wrapper">
            <canvas ref="qrcodeCanvas" width="256" height="256"></canvas>
            <div v-if="!qrcodeReady" class="qrcode-loading">
              生成中...
            </div>
          </div>
          <div class="connection-status">
            <div class="status-indicator" :class="phoneConnected ? 'connected' : 'waiting'">
              {{ phoneConnected ? '✓' : '○' }}
            </div>
            <div class="status-text">
              <div v-if="phoneConnected" class="connected-text">
                <strong>手机已连接</strong>
                <p>可以开始调音了</p>
              </div>
              <div v-else class="waiting-text">
                <strong>等待手机连接...</strong>
                <p>扫码后请在手机上允许麦克风权限</p>
              </div>
            </div>
          </div>
        </div>
        <div class="url-info">
          <p>或者手动在手机浏览器打开：</p>
          <code class="url-code">{{ serverUrl }}</code>
          <button class="btn btn-secondary btn-small" @click="copyUrl">复制链接</button>
        </div>
        <div class="browser-hint">
          <p>💡 提示：请使用系统自带浏览器或Chrome打开，微信内置浏览器可能无法获得麦克风权限</p>
        </div>
      </div>

      <!-- App模式 -->
      <div v-if="config.connectionMode === 'app'" class="app-section card">
        <h3>调音专家手机App</h3>
        <p class="app-desc">下载手机App后打开，App会自动发现同一局域网内的电脑端</p>
        <div class="download-buttons">
          <button class="download-btn ios">
            <span class="btn-icon">🍎</span>
            <span class="btn-text">App Store</span>
          </button>
          <button class="download-btn android">
            <span class="btn-icon">🤖</span>
            <span class="btn-text">Android下载</span>
          </button>
        </div>
        <div class="app-connection-status">
          <div class="status-indicator" :class="phoneConnected ? 'connected' : 'waiting'">
            {{ phoneConnected ? '✓' : '○' }}
          </div>
          <span v-if="phoneConnected">App已连接</span>
          <span v-else>等待App连接...</span>
        </div>
      </div>

      <!-- USB麦克风模式 -->
      <div v-if="config.connectionMode === 'usb'" class="usb-section card">
        <h3>USB测量麦克风</h3>
        <p class="usb-desc">请将USB测量麦克风插入电脑，并选择输入设备：</p>
        <select class="mic-select">
          <option>miniDSP UMIK-1 (推荐)</option>
          <option>Dayton Audio UMM-6</option>
          <option>其他USB麦克风</option>
        </select>
        <div class="mic-calibration">
          <label>
            <input type="checkbox" /> 我有麦克风校准文件
          </label>
        </div>
        <div class="usb-level">
          <p>麦克风电平：</p>
          <div class="level-meter">
            <div class="level-fill" :style="{ width: micLevel + '%' }"></div>
          </div>
        </div>
      </div>
    </div>
  </WizardLayout>
</template>

<script setup lang="ts">
import { ref, onMounted, onUnmounted } from 'vue'
import { useRouter } from 'vue-router'
import QRCode from 'qrcode'
import WizardLayout from '../components/WizardLayout.vue'
import { config, phoneConnected, serverUrl } from '../App.vue'

const router = useRouter()
const qrcodeCanvas = ref<HTMLCanvasElement | null>(null)
const qrcodeReady = ref(false)
const micLevel = ref(30)

// 模拟连接检测
let pollInterval: number | null = null

const generateQrCode = async () => {
  // 原型中使用模拟URL
  const url = serverUrl.value || 'http://192.168.1.100:8765/mobile'
  if (qrcodeCanvas.value) {
    try {
      await QRCode.toCanvas(qrcodeCanvas.value, url, {
        width: 256,
        margin: 2,
        color: {
          dark: '#ffffff',
          light: '#1a1a2e'
        }
      })
      qrcodeReady.value = true
    } catch (e) {
      console.error('QR Code generation failed:', e)
    }
  }
}

const copyUrl = () => {
  const url = serverUrl.value || 'http://192.168.1.100:8765/mobile'
  navigator.clipboard.writeText(url).then(() => {
    alert('链接已复制到剪贴板')
  })
}

onMounted(() => {
  // 模拟服务器URL
  serverUrl.value = 'http://192.168.1.100:8765/mobile'
  generateQrCode()

  // 模拟手机连接（3秒后自动连接）
  setTimeout(() => {
    phoneConnected.value = true
  }, 3000)

  // 模拟麦克风电平
  if (config.connectionMode === 'usb') {
    pollInterval = window.setInterval(() => {
      micLevel.value = 20 + Math.random() * 50
    }, 100)
  }
})

onUnmounted(() => {
  if (pollInterval) clearInterval(pollInterval)
})

const next = () => {
  router.push('/placement')
}

const back = () => {
  router.push('/device')
}
</script>

<style scoped>
.connect-phone {
  width: 650px;
  max-width: 100%;
}

.connection-methods {
  margin-bottom: 20px;
}

.connection-methods h3,
.qrcode-section h3,
.app-section h3,
.usb-section h3 {
  font-size: 18px;
  margin-bottom: 20px;
}

.method-tabs {
  display: grid;
  grid-template-columns: repeat(3, 1fr);
  gap: 12px;
}

.method-tab {
  background: rgba(255, 255, 255, 0.05);
  border: 2px solid rgba(255, 255, 255, 0.1);
  border-radius: 12px;
  padding: 20px 12px;
  cursor: pointer;
  color: white;
  text-align: center;
  transition: all 0.2s ease;
}

.method-tab:hover {
  border-color: rgba(102, 126, 234, 0.5);
}

.method-tab.active {
  border-color: #667eea;
  background: rgba(102, 126, 234, 0.15);
}

.method-icon {
  font-size: 32px;
  display: block;
  margin-bottom: 8px;
}

.method-name {
  font-size: 14px;
  font-weight: 600;
  display: block;
  margin-bottom: 4px;
}

.method-desc {
  font-size: 12px;
  color: rgba(255, 255, 255, 0.5);
  display: block;
}

.qrcode-section,
.app-section,
.usb-section {
  text-align: center;
}

.qrcode-container {
  display: flex;
  align-items: center;
  gap: 32px;
  justify-content: center;
  margin-bottom: 24px;
}

.qrcode-wrapper {
  position: relative;
  padding: 16px;
  background: white;
  border-radius: 12px;
}

.qrcode-loading {
  position: absolute;
  inset: 0;
  display: flex;
  align-items: center;
  justify-content: center;
  background: rgba(0,0,0,0.7);
  border-radius: 12px;
}

.connection-status {
  text-align: left;
}

.status-indicator {
  width: 48px;
  height: 48px;
  border-radius: 50%;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  font-size: 24px;
  font-weight: bold;
  margin-bottom: 8px;
}

.status-indicator.connected {
  background: rgba(34, 197, 94, 0.2);
  color: #22c55e;
}

.status-indicator.waiting {
  background: rgba(239, 68, 68, 0.2);
  color: #ef4444;
  animation: pulse 2s infinite;
}

@keyframes pulse {
  0%, 100% { opacity: 1; }
  50% { opacity: 0.5; }
}

.status-text strong {
  font-size: 18px;
  display: block;
  margin-bottom: 4px;
}

.connected-text strong { color: #22c55e; }
.waiting-text strong { color: #ef4444; }

.status-text p {
  font-size: 13px;
  color: rgba(255, 255, 255, 0.6);
}

.url-info {
  display: flex;
  align-items: center;
  justify-content: center;
  gap: 12px;
  margin-bottom: 16px;
  font-size: 14px;
  color: rgba(255,255,255,0.7);
}

.url-code {
  background: rgba(0,0,0,0.3);
  padding: 8px 12px;
  border-radius: 6px;
  font-family: monospace;
  font-size: 13px;
}

.btn-small {
  padding: 8px 16px;
  font-size: 13px;
}

.browser-hint {
  font-size: 13px;
  color: #f59e0b;
  text-align: center;
}

.app-desc {
  color: rgba(255,255,255,0.7);
  margin-bottom: 24px;
}

.download-buttons {
  display: flex;
  gap: 16px;
  justify-content: center;
  margin-bottom: 24px;
}

.download-btn {
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 12px 24px;
  background: rgba(255,255,255,0.1);
  border: 1px solid rgba(255,255,255,0.2);
  border-radius: 8px;
  color: white;
  cursor: pointer;
}

.download-btn:hover {
  background: rgba(255,255,255,0.15);
}

.btn-icon {
  font-size: 24px;
}

.app-connection-status {
  display: flex;
  align-items: center;
  justify-content: center;
  gap: 12px;
}

.usb-desc {
  color: rgba(255,255,255,0.7);
  margin-bottom: 16px;
}

.mic-select {
  width: 100%;
  max-width: 300px;
  margin-bottom: 16px;
}

.mic-calibration {
  margin-bottom: 24px;
}

.mic-calibration label {
  display: flex;
  align-items: center;
  gap: 8px;
  justify-content: center;
  cursor: pointer;
}

.usb-level {
  max-width: 400px;
  margin: 0 auto;
  text-align: left;
}

.usb-level p {
  margin-bottom: 8px;
  font-size: 14px;
}

.level-meter {
  width: 100%;
  height: 16px;
  background: rgba(255,255,255,0.1);
  border-radius: 8px;
  overflow: hidden;
}

.level-fill {
  height: 100%;
  background: linear-gradient(90deg, #22c55e 0%, #eab308 70%, #ef4444 100%);
  border-radius: 8px;
  transition: width 0.1s linear;
}
</style>
