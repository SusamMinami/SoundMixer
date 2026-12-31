(() => {
  if (!/^https?:$/.test(location.protocol)) return

  window.isTauri = true

  const STATE_KEY = 'soundmixer-acceptance-state-v1'
  const GRAPHIC_FREQUENCIES = [
    20, 25, 31.5, 40, 50, 63, 80, 100,
    125, 160, 200, 250, 315, 400, 500, 630,
    800, 1000, 1250, 1600, 2000, 2500, 3150, 4000,
    5000, 6300, 8000, 10000, 12500, 16000, 18000, 20000,
  ]
  const CHANNELS = {
    '2.0': [
      ['front-left', '左前置音箱', 0, 'L', false],
      ['front-right', '右前置音箱', 1, 'R', false],
    ],
    '4.0': [
      ['front-left', '左前置音箱', 0, '1', false],
      ['front-right', '右前置音箱', 1, '2', false],
      ['surround-left', '左后环绕音箱', 2, '3', false],
      ['surround-right', '右后环绕音箱', 3, '4', false],
    ],
    '5.1': [
      ['front-left', '左前置音箱', 0, '1', false],
      ['front-right', '右前置音箱', 1, '2', false],
      ['center', '中置音箱', 2, '3', false],
      ['subwoofer', '低频效果声道', 3, '4', true],
      ['surround-left', '左环绕音箱', 4, '5', false],
      ['surround-right', '右环绕音箱', 5, '6', false],
    ],
  }
  const DEVICES = [
    {
      id: 'hdmi-living',
      name: '客厅 HDMI',
      is_default: true,
      sample_rate: 48000,
      channels: 6,
      endpoint_id: 'hdmi-living',
      apo_enabled: null,
      is_hdmi: true,
      is_usb: false,
      speaker_mask: 63,
      speaker_positions: ['FL', 'FR', 'C', 'LFE', 'SL', 'SR'],
    },
    {
      id: 'usb-studio',
      name: '书房 USB 声卡',
      is_default: false,
      sample_rate: 48000,
      channels: 4,
      endpoint_id: 'usb-studio',
      apo_enabled: null,
      is_hdmi: false,
      is_usb: true,
      speaker_mask: 15,
      speaker_positions: ['FL', 'FR', 'SL', 'SR'],
    },
    {
      id: 'mac-speakers',
      name: 'Mac 扬声器',
      is_default: false,
      sample_rate: 48000,
      channels: 2,
      endpoint_id: null,
      apo_enabled: null,
      is_hdmi: false,
      is_usb: false,
      speaker_mask: null,
      speaker_positions: ['FL', 'FR'],
    },
  ]

  const round = (value, digits = 3) => Number(value.toFixed(digits))
  const clamp = (value, low, high) => Math.max(low, Math.min(high, value))
  const calibrationFrequencies = Array.from({ length: 61 }, (_, index) => (
    round(20 * (1000 ** (index / 60)), 2)
  ))

  function targetFor(frequency) {
    const log = Math.log10(frequency)
    const lowShelf = 2.4 * clamp((Math.log10(220) - log) / Math.log10(11), 0, 1) ** 1.35
    const highShelf = -2.8 * clamp((log - Math.log10(2600)) / Math.log10(7.7), 0, 1) ** 1.15
    return lowShelf + highShelf
  }

  function bump(frequency, center, width, gain) {
    const distance = Math.log2(frequency / center) / width
    return gain * Math.exp(-0.5 * distance * distance)
  }

  const CHANNEL_VOICING = {
    'front-left': [[74, 0.5, 2.3], [175, 0.55, -1.3], [1200, 0.65, -1.15], [5100, 0.5, 1.5]],
    'front-right': [[83, 0.48, 2.0], [235, 0.55, -1.6], [1800, 0.58, -1.0], [7200, 0.48, 1.8]],
    center: [[125, 0.55, -1.2], [780, 0.48, 1.5], [2800, 0.44, -1.35], [8500, 0.45, 0.9]],
    subwoofer: [[38, 0.42, 2.8], [72, 0.48, -1.6], [110, 0.4, 1.2]],
    'surround-left': [[145, 0.55, 1.3], [920, 0.52, -1.55], [3900, 0.5, 1.2], [10500, 0.45, -1.1]],
    'surround-right': [[155, 0.52, 1.1], [1040, 0.5, -1.35], [4500, 0.48, 1.45], [11500, 0.45, -0.9]],
  }

  function makeCalibration(layout = '5.1') {
    const channelRows = CHANNELS[layout] || CHANNELS['5.1']
    const channelResults = channelRows.map(([id, label, outputChannel, apoChannel, isLfe], channelIndex) => {
      const voicing = CHANNEL_VOICING[id] || []
      const target = calibrationFrequencies.map((frequency) => (
        isLfe ? targetFor(frequency) - 1.2 : targetFor(frequency)
      ))
      const measured = calibrationFrequencies.map((frequency) => {
        const error = voicing.reduce(
          (sum, [center, width, gain]) => sum + bump(frequency, center, width, gain),
          0,
        )
        const broadDrift = 0.22 * Math.sin(Math.log10(frequency) * 1.8 + channelIndex * 0.9)
        return round(targetFor(frequency) + error + broadDrift)
      })
      const predicted = calibrationFrequencies.map((frequency, index) => {
        const residual = 0.16 * Math.sin(Math.log10(frequency) * 3.2 + channelIndex * 0.6)
        return round(target[index] + residual)
      })
      return {
        id,
        label,
        output_channel: outputChannel,
        is_lfe: isLfe,
        measured_magnitude_db: measured,
        target_magnitude_db: target.map((value) => round(value)),
        predicted_magnitude_db: predicted,
        residual_db: round(0.28 + channelIndex * 0.035, 2),
      }
    })

    const measuredAverage = calibrationFrequencies.map((_, index) => round(
      channelResults
        .filter((channel) => !channel.is_lfe)
        .reduce((sum, channel) => sum + channel.measured_magnitude_db[index], 0)
        / channelResults.filter((channel) => !channel.is_lfe).length,
    ))
    const targetAverage = calibrationFrequencies.map((_, index) => round(
      channelResults
        .filter((channel) => !channel.is_lfe)
        .reduce((sum, channel) => sum + channel.target_magnitude_db[index], 0)
        / channelResults.filter((channel) => !channel.is_lfe).length,
    ))
    const predictedAverage = calibrationFrequencies.map((_, index) => round(
      channelResults
        .filter((channel) => !channel.is_lfe)
        .reduce((sum, channel) => sum + channel.predicted_magnitude_db[index], 0)
        / channelResults.filter((channel) => !channel.is_lfe).length,
    ))

    return {
      session_id: `acceptance-${layout.replace('.', '-')}`,
      listening_mode: 'fixed-position',
      frequencies_hz: calibrationFrequencies,
      measured_magnitude_db: measuredAverage,
      target_magnitude_db: targetAverage,
      predicted_magnitude_db: predictedAverage,
      channel_results: channelResults,
      peq_channels: channelResults.map((_, index) => [
        { filter_type: 'peak', frequency_hz: 92 + index * 8, gain_db: -1.2, q: 2.4 },
        { filter_type: 'high-shelf', frequency_hz: 6200, gain_db: -1.1, q: 0.7 },
      ]),
      preamp_db: -3.5,
      fir_channels: channelResults.map(() => ({
        taps: [0.02, 0.12, 0.34, 0.21, -0.18, -0.31, -0.09, 0.03],
        sample_rate: 48000,
        pre_delay_ms: 7.5,
      })),
      noise_profile: null,
      level_trim_channels_db: channelResults.map((_, index) => round(-0.25 * index, 2)),
      delay_channels_ms: channelResults.map((_, index) => round(index * 0.18, 2)),
      distance_compensation: null,
    }
  }

  function zeroBands() {
    return GRAPHIC_FREQUENCIES.map((frequency) => ({ frequency_hz: frequency, gain_db: 0 }))
  }

  function presetBands(kind) {
    return GRAPHIC_FREQUENCIES.map((frequency) => {
      let gain = 0
      if (kind === 'warm') {
        if (frequency <= 80) gain = 2
        else if (frequency <= 200) gain = 1
        else if (frequency >= 8000) gain = -0.5
      } else if (kind === 'vocal') {
        if (frequency <= 125) gain = -0.5
        else if (frequency >= 1000 && frequency <= 4000) gain = 1.5
        else if (frequency > 4000 && frequency <= 8000) gain = 0.5
      } else if (kind === 'air') {
        if (frequency >= 8000) gain = 1.5
        else if (frequency >= 4000) gain = 0.5
      }
      return { frequency_hz: frequency, gain_db: gain }
    })
  }

  function eveningBands() {
    return GRAPHIC_FREQUENCIES.map((frequency) => ({
      frequency_hz: frequency,
      gain_db: frequency === 125 ? 2 : 0,
    }))
  }

  function makeProfile({
    id,
    name,
    deviceType,
    outputDeviceId,
    outputDeviceName,
    userEq = zeroBands(),
    active = false,
    updatedAt,
  }) {
    const correction = makeCalibration(deviceType)
    const start = updatedAt - 80000
    return {
      schema_version: 1,
      id,
      name,
      created_at: start,
      updated_at: updatedAt,
      output_device_id: outputDeviceId,
      output_device_name: outputDeviceName,
      device_type: deviceType,
      listening_mode: 'fixed-position',
      upmix_config: null,
      user_eq: userEq,
      channel_names: CHANNELS[deviceType].map((row) => row[3]),
      correction,
      active,
    }
  }

  function initialState() {
    return {
      devices: DEVICES,
      profiles: [
        makeProfile({
          id: '11111111-1111-4111-8111-111111111111',
          name: '晚间影院',
          deviceType: '5.1',
          outputDeviceId: 'hdmi-living',
          outputDeviceName: '客厅 HDMI',
          userEq: eveningBands(),
          active: true,
          updatedAt: 1798566400,
        }),
        makeProfile({
          id: '22222222-2222-4222-8222-222222222222',
          name: '周末影院',
          deviceType: '5.1',
          outputDeviceId: 'hdmi-living',
          outputDeviceName: '客厅 HDMI',
          userEq: presetBands('warm'),
          updatedAt: 1798566000,
        }),
        makeProfile({
          id: '33333333-3333-4333-8333-333333333333',
          name: '书房监听',
          deviceType: '4.0',
          outputDeviceId: 'usb-studio',
          outputDeviceName: '书房 USB 声卡',
          userEq: presetBands('vocal'),
          updatedAt: 1798565600,
        }),
      ],
      runtime: {
        enabled: true,
        configured: true,
        loadedProfileId: '11111111-1111-4111-8111-111111111111',
        nextProfileNumber: 4,
        lastApply: null,
      },
      counters: {
        save: 0,
        load: 0,
        apply: 0,
        toggle: 0,
      },
    }
  }

  function readState() {
    const url = new URL(location.href)
    const reset = url.searchParams.has('resetMock')
    if (reset) {
      try {
        localStorage.removeItem(STATE_KEY)
      } catch {}
      url.searchParams.delete('resetMock')
      try {
        history.replaceState(null, '', `${url.pathname}${url.search}${url.hash}`)
      } catch {}
    }
    try {
      const stored = localStorage.getItem(STATE_KEY)
      if (stored) return JSON.parse(stored)
    } catch {}
    return initialState()
  }

  let state = readState()
  let calls = []

  function persist() {
    try {
      localStorage.setItem(STATE_KEY, JSON.stringify(state))
    } catch {}
  }

  function clone(value) {
    return value === undefined ? undefined : JSON.parse(JSON.stringify(value))
  }

  function summary(profile) {
    return {
      id: profile.id,
      name: profile.name,
      created_at: profile.created_at,
      updated_at: profile.updated_at,
      output_device_id: profile.output_device_id,
      output_device_name: profile.output_device_name,
      device_type: profile.device_type,
      listening_mode: profile.listening_mode,
      upmix_config: profile.upmix_config,
      user_eq_enabled: profile.user_eq.some((band) => Math.abs(band.gain_db) >= 0.05),
      channel_count: profile.channel_names.length,
      active: profile.active,
    }
  }

  function nextProfileId() {
    const suffix = String(state.runtime.nextProfileNumber).padStart(12, '0')
    state.runtime.nextProfileNumber += 1
    return `40000000-0000-4000-8000-${suffix}`
  }

  function eqStatus(args = {}) {
    const deviceId = args.outputDeviceId || state.runtime.lastOutputDeviceId || 'hdmi-living'
    const device = state.devices.find((candidate) => candidate.id === deviceId)
    return {
      backend: 'core-audio-process-tap',
      installed: true,
      configured: state.runtime.configured,
      enabled: state.runtime.enabled,
      upmix_enabled: false,
      selected_device_id: deviceId,
      selected_device_name: device?.name || '客厅 HDMI',
      device_apo_enabled: null,
      root_include_registered: true,
      message: '系统校正已就绪',
    }
  }

  function saveProfile(request) {
    if (!request || typeof request.name !== 'string' || !request.name.trim()) {
      throw new Error('方案名称需为 1 至 48 个字符')
    }
    const name = request.name.trim()
    if (name.length > 48) throw new Error('方案名称需为 1 至 48 个字符')
    if (/[\u0000-\u001f\u007f]/.test(name)) throw new Error('方案名称包含无效字符')
    if (request.create_only && request.profile_id) {
      throw new Error('另存为新方案时不能指定原方案')
    }
    if (request.profile_id
      && !/^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i.test(request.profile_id)) {
      throw new Error('方案 ID 无效')
    }
    state.counters.save += 1
    const sameName = state.profiles.find(
      (profile) => profile.name.toLocaleLowerCase() === name.toLocaleLowerCase(),
    )
    let targetProfile = null
    if (request.create_only) {
      if (sameName) throw new Error(`已存在同名方案“${name}”，请更换名称`)
    } else if (request.profile_id) {
      targetProfile = state.profiles.find((profile) => profile.id === request.profile_id)
      if (!targetProfile) throw new Error('原方案不存在，可能已被删除')
      if (sameName && sameName.id !== targetProfile.id) {
        throw new Error(`已存在同名方案“${name}”，请更换名称`)
      }
    } else {
      targetProfile = sameName || null
    }
    const existingIndex = targetProfile
      ? state.profiles.findIndex((profile) => profile.id === targetProfile.id)
      : -1
    const now = 1798567000 + state.counters.save
    // The desktop backend persists the exact calibration snapshot carried by
    // the save request. Keep that round trip intact in the acceptance store.
    const correction = request.correction
      ? clone(request.correction)
      : makeCalibration(request.device_type || '5.1')
    const requestedChannelNames = Array.isArray(request.channel_names)
      ? clone(request.channel_names)
      : null
    let profile
    if (existingIndex >= 0) {
      const previous = state.profiles[existingIndex]
      profile = {
        ...previous,
        name,
        updated_at: now,
        output_device_id: request.output_device_id,
        output_device_name: request.output_device_name || request.output_device_id,
        device_type: request.device_type,
        listening_mode: correction.listening_mode,
        upmix_config: request.upmix_config ?? null,
        user_eq: clone(request.user_eq || []),
        channel_names: requestedChannelNames ?? previous.channel_names,
        correction,
      }
      state.profiles.splice(existingIndex, 1, profile)
    } else {
      if (state.profiles.length >= 64) throw new Error('最多保存 64 个方案')
      profile = {
        schema_version: 1,
        id: nextProfileId(),
        name,
        created_at: now,
        updated_at: now,
        output_device_id: request.output_device_id,
        output_device_name: request.output_device_name || request.output_device_id,
        device_type: request.device_type,
        listening_mode: correction.listening_mode,
        upmix_config: request.upmix_config ?? null,
        user_eq: clone(request.user_eq || []),
        channel_names: requestedChannelNames
          ?? (CHANNELS[request.device_type] || CHANNELS['5.1']).map((row) => row[3]),
        correction,
        active: false,
      }
      state.profiles.push(profile)
    }
    if (request.mark_active) {
      for (const candidate of state.profiles) candidate.active = candidate.id === profile.id
      state.runtime.loadedProfileId = profile.id
    }
    persist()
    return clone(profile)
  }

  async function handle(command, args = {}) {
    calls.push({ command, args: clone(args), at: Date.now() })
    switch (command) {
      case 'plugin:app|version':
        return '0.1.1'
      case 'plugin:updater|check':
        return null
      case 'plugin:event|listen':
        return 1
      case 'plugin:event|unlisten':
        return null
      case 'get_platform_capabilities':
        return {
          platform: 'macos',
          display_name: 'macOS',
          audio_backend: 'core-audio-process-tap',
          supports_system_eq_apply: true,
          supports_system_eq_toggle: true,
          supports_system_upmix: true,
          supports_device_selector: true,
          supports_endpoint_metadata: true,
          supports_embedded_local_pairing: true,
          supports_native_input_capture: true,
          supports_channel_verification: true,
          supports_post_correction_verification: true,
        }
      case 'get_auth_status':
        return {
          signed_in: true,
          is_guest: false,
          user_id: 'acceptance-user',
          email: null,
          display_name: '验收用户',
          plan: 'pro',
          is_pro: true,
          offline: false,
          offline_expires_at: null,
          api_configured: false,
          message: '全部功能已开放',
        }
      case 'get_server_info':
        return {
          transport: 'webrtc-datachannel',
          secure_mobile_url: null,
          local_api_url: null,
          local_ca_url: null,
          lan_address: null,
          local_error: null,
          cloud_mobile_url: 'https://example.invalid',
          cloud_api_url: 'https://example.invalid',
        }
      case 'get_measurement_recovery':
        return null
      case 'hdmi_pairing_output':
        return null
      case 'get_output_devices':
        return clone(state.devices)
      case 'get_input_devices':
        return []
      case 'get_eq_status':
        state.runtime.lastOutputDeviceId = args.outputDeviceId || null
        return eqStatus(args)
      case 'list_saved_profiles':
        return clone(
          [...state.profiles]
            .sort((left, right) => right.updated_at - left.updated_at)
            .map(summary),
        )
      case 'load_saved_profile': {
        const profile = state.profiles.find((candidate) => candidate.id === args.profileId)
        if (!profile) throw new Error('方案不存在')
        state.runtime.loadedProfileId = profile.id
        state.counters.load += 1
        persist()
        return clone(profile)
      }
      case 'save_current_profile':
        return saveProfile(args.request)
      case 'save_profile_as':
      case 'duplicate_saved_profile': {
        const request = args.request || args
        if (!request.device_type) {
          const source = state.profiles.find((candidate) => candidate.id === args.sourceProfileId)
            || state.profiles.find((candidate) => candidate.active)
          request.device_type = source?.device_type || '5.1'
        }
        return saveProfile(request)
      }
      case 'update_saved_profile':
      case 'rename_saved_profile': {
        const request = args.request || args
        return saveProfile(request)
      }
      case 'apply_saved_profile': {
        const profile = state.profiles.find((candidate) => candidate.id === args.profileId)
        if (!profile) throw new Error('方案不存在')
        for (const candidate of state.profiles) candidate.active = candidate.id === profile.id
        state.runtime.loadedProfileId = profile.id
        state.runtime.enabled = true
        state.runtime.configured = true
        state.counters.apply += 1
        persist()
        return null
      }
      case 'delete_saved_profile': {
        const index = state.profiles.findIndex((candidate) => candidate.id === args.profileId)
        if (index < 0) throw new Error('方案不存在')
        state.profiles.splice(index, 1)
        persist()
        return null
      }
      case 'apply_correction':
        state.runtime.enabled = true
        state.runtime.configured = true
        state.runtime.lastApply = {
          profileName: args.profileName,
          outputDeviceId: args.outputDeviceId,
          upmixConfig: args.upmixConfig || null,
          userEq: clone(args.userEq || []),
        }
        state.runtime.lastOutputDeviceId = args.outputDeviceId || null
        state.counters.apply += 1
        persist()
        return null
      case 'set_correction_enabled':
        state.runtime.enabled = Boolean(args.enabled)
        state.counters.toggle += 1
        persist()
        return null
      case 'generate_correction': {
        const loaded = state.profiles.find((candidate) => candidate.id === state.runtime.loadedProfileId)
          || state.profiles.find((candidate) => candidate.active)
        return clone(loaded?.correction || makeCalibration('5.1'))
      }
      case 'preview_upmix':
        return {
          output_frames: 96000,
          latency_samples: 2048,
          channel_rms_db: [-20.1, -20.4, -22.3, -28.0, -23.1, -23.6],
          downmix_error_db: -38.2,
        }
      case 'get_encoded_streaming_status':
        return {
          silence_bypass: true,
          phase: 'idle',
          session_id: null,
          codec: null,
          device_name: '客厅 HDMI',
          prefill_target_bursts: 4,
          prefill_actual_bursts: 0,
          capture_callbacks: 0,
          capture_dropped_frames: 0,
          encoder: null,
          output_callbacks: 0,
          output_bytes: 0,
          output_pause_bytes: 0,
          last_error: null,
          prototype_only: false,
        }
      case 'get_encoded_audio_capabilities':
        return {
          platform: 'macos',
          probe_supported: true,
          device_id: 1,
          device_name: '客厅 HDMI',
          stream_count: 1,
          total_format_count: 1,
          truncated: false,
          formats: [],
          has_encoded_physical_format: true,
          supports_ac3_transport: true,
          supports_eac3_transport: false,
          supports_dts_transport: false,
          dts_receiver_test_required: false,
          safe_to_stream: true,
          message: '验收模拟设备',
        }
      case 'probe_encoded_audio_encoders':
        return {
          ffmpeg_available: false,
          executable: null,
          version: null,
          gpl_enabled: false,
          ac3_available: false,
          eac3_available: false,
          dts_core_available: false,
          codecs: [],
          prototype_only: true,
          message: '验收模拟',
        }
      default:
        return null
    }
  }

  window.__acceptance = {
    snapshot() {
      return clone(state)
    },
    calls(command) {
      if (!command) return clone(calls)
      return clone(calls.filter((entry) => entry.command === command))
    },
    clearCalls() {
      calls = []
    },
    profile(id) {
      return clone(state.profiles.find((profile) => profile.id === id) || null)
    },
    activeProfile() {
      return clone(state.profiles.find((profile) => profile.active) || null)
    },
    setRuntimeEnabled(enabled) {
      state.runtime.enabled = Boolean(enabled)
      persist()
    },
  }

  window.__TAURI_INTERNALS__ = {
    transformCallback(callback, once = false) {
      const id = Math.floor(Math.random() * 1_000_000_000)
      window[`_${id}`] = (payload) => {
        if (once) delete window[`_${id}`]
        return callback?.(payload)
      }
      return id
    },
    invoke: (command, args) => Promise.resolve(handle(command, args)),
    convertFileSrc: (path) => path,
    metadata: {
      currentWindow: { label: 'main' },
      currentWebview: { label: 'main' },
    },
  }
})()
