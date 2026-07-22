<template>
  <div class="welcome-container">
    <div class="welcome-card card">
      <div class="logo">🎵</div>
      <h1 class="title">调音专家</h1>
      <p class="subtitle">让你的音响在任何房间都能发挥最佳效果</p>
      
      <div class="features">
        <div class="feature-item">
          <span class="icon">📱</span>
          <span>手机充当麦克风，扫码即用无需下载App</span>
        </div>
        <div class="feature-item">
          <span class="icon">🎚️</span>
          <span>自动测量房间声学，智能生成校正EQ</span>
        </div>
        <div class="feature-item">
          <span class="icon">📐</span>
          <span>引导音响最佳摆位，扩大最佳听音区</span>
        </div>
        <div class="feature-item">
          <span class="icon">🎯</span>
          <span>支持多种目标曲线，支持自定义调音</span>
        </div>
      </div>

      <div class="notice">
        <p>💡 开始前请确保：</p>
        <ul>
          <li>手机和电脑连接在同一个WiFi局域网下</li>
          <li>使用手机自带浏览器扫描二维码即可连接</li>
          <li>房间保持安静，关闭空调、风扇等噪音源</li>
          <li>音响已连接电脑并能正常播放声音</li>
        </ul>
      </div>

      <button class="btn btn-primary start-btn" @click="start">
        开始调音
      </button>
    </div>
  </div>
</template>

<script setup lang="ts">
import { useRouter } from 'vue-router'

const router = useRouter()

const start = () => {
  router.push('/device')
}
</script>

<style scoped>
.welcome-container {
  width: 100%;
  height: 100%;
  display: flex;
  align-items: center;
  justify-content: center;
  padding: 20px;
}

.welcome-card {
  width: 560px;
  max-width: 100%;
  text-align: center;
}

.logo {
  font-size: 64px;
  margin-bottom: 16px;
}

.title {
  font-size: 36px;
  font-weight: 700;
  margin-bottom: 8px;
  background: linear-gradient(135deg, #667eea 0%, #764ba2 100%);
  -webkit-background-clip: text;
  -webkit-text-fill-color: transparent;
  background-clip: text;
}

.subtitle {
  font-size: 16px;
  color: rgba(255, 255, 255, 0.7);
  margin-bottom: 32px;
}

.features {
  text-align: left;
  margin-bottom: 24px;
}

.feature-item {
  display: flex;
  align-items: center;
  gap: 12px;
  padding: 10px 0;
  font-size: 15px;
  color: rgba(255, 255, 255, 0.9);
}

.icon {
  font-size: 20px;
}

.notice {
  background: rgba(102, 126, 234, 0.1);
  border: 1px solid rgba(102, 126, 234, 0.3);
  border-radius: 8px;
  padding: 16px;
  text-align: left;
  margin-bottom: 24px;
}

.notice p {
  font-weight: 500;
  margin-bottom: 8px;
  color: #a5b4fc;
}

.notice ul {
  list-style: none;
  font-size: 14px;
  color: rgba(255, 255, 255, 0.7);
}

.notice li {
  padding: 4px 0;
  padding-left: 16px;
  position: relative;
}

.notice li::before {
  content: '•';
  position: absolute;
  left: 0;
  color: #667eea;
}

.start-btn {
  width: 100%;
  padding: 16px;
  font-size: 18px;
}
</style>
