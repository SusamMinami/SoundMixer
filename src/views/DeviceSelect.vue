<template>
  <WizardLayout
    title="选择你的音响类型"
    :current-step="1"
    :total-steps="6"
    :can-proceed="!!selectedType"
    @next="next"
    @back="back"
  >
    <div class="device-select">
      <div class="device-grid">
        <div 
          v-for="device in deviceTypes" 
          :key="device.id"
          class="device-card card"
          :class="{ active: selectedType === device.id }"
          @click="selectedType = device.id"
        >
          <div class="device-icon">{{ device.icon }}</div>
          <div class="device-name">{{ device.name }}</div>
          <div class="device-desc">{{ device.desc }}</div>
        </div>
      </div>

      <div v-if="selectedType" class="capabilities card">
        <h3>请选择音响具备的功能</h3>
        
        <div class="checkbox-item">
          <input 
            type="checkbox" 
            id="hasKnobs" 
            v-model="config.hasKnobs"
          />
          <label for="hasKnobs">音响本体带有高低音调节旋钮</label>
        </div>

        <div class="checkbox-item">
          <input 
            type="checkbox" 
            id="hasApp" 
            v-model="config.hasOfficialApp"
          />
          <label for="hasApp">有官方调音App（可通过蓝牙调节EQ）</label>
        </div>

        <div v-if="config.hasOfficialApp" class="eq-bands">
          <label>App支持几段EQ调节：</label>
          <select v-model.number="config.eqBands">
            <option :value="3">3段（高/中/低）</option>
            <option :value="5">5段</option>
            <option :value="7">7段</option>
            <option :value="10">10段</option>
            <option :value="31">自定义/更多</option>
          </select>
        </div>
      </div>
    </div>
  </WizardLayout>
</template>

<script setup lang="ts">
import { ref } from 'vue'
import { useRouter } from 'vue-router'
import WizardLayout from '../components/WizardLayout.vue'
import { config } from '../App.vue'

const router = useRouter()

const deviceTypes = [
  { id: 'wired', icon: '🔊', name: '2.0 有线音响', desc: '普通双声道音响，通过AUX/USB连接电脑' },
  { id: '2.1', icon: '🔉', name: '2.1 音响（带低音炮）', desc: '包含独立低音炮的2.1声道系统' },
  { id: 'bluetooth-pc', icon: '🖥️', name: '蓝牙音响（电脑连接）', desc: '电脑通过蓝牙连接音响输出' },
  { id: 'bluetooth-phone', icon: '📱', name: '蓝牙音响（手机连接）', desc: '手机直接蓝牙连接音响播放' },
]

const selectedType = ref<string | null>(null)

const next = () => {
  config.deviceType = selectedType.value as any
  router.push('/connect')
}

const back = () => {
  router.push('/')
}
</script>

<style scoped>
.device-select {
  width: 700px;
  max-width: 100%;
}

.device-grid {
  display: grid;
  grid-template-columns: repeat(2, 1fr);
  gap: 16px;
  margin-bottom: 24px;
}

.device-card {
  cursor: pointer;
  text-align: center;
  transition: all 0.2s ease;
  padding: 24px;
}

.device-card:hover {
  transform: translateY(-2px);
  border-color: rgba(102, 126, 234, 0.5);
}

.device-card.active {
  border-color: #667eea;
  background: rgba(102, 126, 234, 0.15);
}

.device-icon {
  font-size: 48px;
  margin-bottom: 12px;
}

.device-name {
  font-size: 18px;
  font-weight: 600;
  margin-bottom: 8px;
}

.device-desc {
  font-size: 13px;
  color: rgba(255, 255, 255, 0.6);
  line-height: 1.5;
}

.capabilities {
  margin-bottom: 16px;
}

.capabilities h3 {
  font-size: 16px;
  margin-bottom: 16px;
  font-weight: 500;
}

.checkbox-item {
  display: flex;
  align-items: center;
  gap: 10px;
  margin-bottom: 12px;
  cursor: pointer;
  font-size: 15px;
}

.eq-bands {
  margin-top: 16px;
  padding-left: 28px;
  display: flex;
  align-items: center;
  gap: 12px;
  font-size: 14px;
}
</style>
