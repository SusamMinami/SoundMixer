"""
混合相位FIR滤波器设计模块：
1. 同时校正幅度响应和相位/群延迟响应
2. 对齐各频率的时间到达，改善瞬态响应
3. 收紧脉冲响应，提升声像聚焦
4. 预延迟处理避免因果性问题
"""
import numpy as np
from scipy import signal
from typing import Tuple, Optional, List
from dataclasses import dataclass


@dataclass
class MixedPhaseFIR:
    """混合相位FIR滤波器"""
    taps: np.ndarray           # FIR系数
    pre_delay_ms: float        # 预延迟(ms)
    filter_length_ms: float    # 滤波器长度(ms)
    magnitude_correction_db: np.ndarray  # 幅度校正量
    group_delay_correction_ms: np.ndarray  # 群延迟校正量

    def to_wav(self, sample_rate: int, filename: str):
        """导出为WAV文件供Equalizer APO卷积使用"""
        import soundfile as sf
        # 归一化
        max_val = np.max(np.abs(self.taps))
        if max_val > 0:
            normalized = self.taps / max_val * 0.9
        else:
            normalized = self.taps
        sf.write(filename, normalized.astype(np.float32), sample_rate, subtype='PCM_FLOAT')

    def to_apo_config(self, wav_path: str, channel: int = 0) -> str:
        """生成Equalizer APO卷积配置"""
        lines = [
            f"# 混合相位FIR校正",
            f"# 滤波器长度: {self.filter_length_ms:.1f}ms, 预延迟: {self.pre_delay_ms:.1f}ms",
            f"Channel: {channel+1}",
            f"Convolution: {wav_path}",
            ""
        ]
        return "\n".join(lines)


class MixedPhaseCorrector:
    """
    混合相位校正器
    
    核心思想：
    - 传统最小相位EQ只校正幅度，不改变相位/群延迟
    - 房间不仅改变了频率响应的幅度，还因为不同频率的反射时间不同，
      造成群延迟不一致，导致瞬态模糊、声像散开
    - 混合相位FIR同时校正幅度和群延迟，让所有频率的声音同时到达听音位
    """
    
    def __init__(self, sample_rate: int = 48000):
        self.sample_rate = sample_rate
        
    def design_correction_filter(
        self,
        impulse_response: np.ndarray,
        target_magnitude_db: Optional[np.ndarray] = None,
        target_freqs: Optional[np.ndarray] = None,
        filter_length_ms: float = 150.0,  # 150ms滤波器长度，约7200 taps@48kHz
        pre_delay_ms: float = 20.0,       # 20ms预延迟，容纳非因果部分
        max_group_delay_correction_ms: float = 15.0,
        regularization: float = 0.01,     # 正则化参数避免过度提升
        smooth_octaves: float = 1/12,
        schroeder_freq: float = 300.0,    # 施罗德频率，以下做激进相位校正
    ) -> MixedPhaseFIR:
        """
        设计混合相位校正滤波器
        
        Args:
            impulse_response: 测量得到的房间脉冲响应
            target_magnitude_db: 目标幅度响应(dB)
            target_freqs: 目标响应频率点
            filter_length_ms: FIR滤波器长度(ms)
            pre_delay_ms: 预延迟(ms)，用于容纳非因果校正部分
            max_group_delay_correction_ms: 最大群延迟校正量(ms)
            regularization: 正则化参数
            smooth_octaves: 倍频程平滑宽度
            schroeder_freq: 施罗德频率，区分房间模态区域和频谱区域
            
        Returns:
            MixedPhaseFIR对象
        """
        fs = self.sample_rate
        
        # 1. 预处理IR：截断到合适长度
        ir = impulse_response.copy()
        max_ir_len = int(fs * filter_length_ms / 1000)
        if len(ir) > max_ir_len:
            # 自动截断：找到能量最集中的窗口
            ir = self._truncate_ir(ir, max_ir_len)
        else:
            ir = np.pad(ir, (0, max_ir_len - len(ir)))
            
        # 2. 计算频率响应
        n_fft = max(8192, 1 << (max_ir_len * 2 - 1).bit_length())
        H = np.fft.rfft(ir, n=n_fft)
        freqs = np.fft.rfftfreq(n_fft, 1/fs)
        
        measured_mag_db = 20 * np.log10(np.abs(H) + 1e-10)
        measured_phase = np.unwrap(np.angle(H))
        
        # 3. 平滑幅度响应
        measured_mag_db = self._smooth_response(freqs, measured_mag_db, smooth_octaves)
        
        # 4. 计算目标幅度响应
        if target_magnitude_db is None:
            target_mag_interp = np.zeros_like(freqs)
        elif target_freqs is not None:
            target_mag_interp = np.interp(freqs, target_freqs, target_magnitude_db)
        else:
            target_mag_interp = np.asarray(target_magnitude_db, dtype=np.float64)
            if target_mag_interp.shape != freqs.shape:
                raise ValueError(
                    "target_magnitude_db must match the FFT bins when target_freqs is omitted"
                )
            
        # 5. 计算需要的幅度校正
        mag_correction_db = target_mag_interp - measured_mag_db
        
        # 在施罗德频率之后平滑收紧校正，避免硬切换产生长时域振铃。
        high_frequency_weight = self._transition_weight(
            freqs, schroeder_freq, schroeder_freq * 2, 0.4
        )
        mag_correction_db *= high_frequency_weight
        mag_correction_db = np.clip(mag_correction_db, -12, 6)
        
        # 6. 计算群延迟并校正
        # 群延迟 = -d(phase)/dω
        omega_radians_per_second = 2 * np.pi * freqs
        group_delay_seconds = -np.gradient(
            measured_phase, omega_radians_per_second, edge_order=1
        )
        group_delay_ms = group_delay_seconds * 1000
        
        # 平滑群延迟
        group_delay_ms = self._smooth_response(freqs, group_delay_ms, 1/6)
        
        # 目标群延迟：平直（所有频率同时到达）
        # 参考低频平均延迟作为基准
        low_freq_mask = (freqs >= 20) & (freqs < 200)
        reference_delay = np.median(group_delay_ms[low_freq_mask])
        target_group_delay_ms = np.ones_like(freqs) * reference_delay
        
        # 计算群延迟校正量
        gd_correction_ms = target_group_delay_ms - group_delay_ms
        
        # 限制校正量，避免过长的非因果部分
        gd_correction_ms = np.clip(gd_correction_ms, 
                                   -max_group_delay_correction_ms, 
                                   max_group_delay_correction_ms/2)
        
        # 高频群延迟校正也使用连续过渡，避免在分界频率引入相位拐点。
        gd_correction_ms *= self._transition_weight(
            freqs, schroeder_freq, schroeder_freq * 2, 0.5
        )
        
        # 7. 直接构造混合相位校正响应。
        # 群延迟转相位：gd = -d(phi)/d(omega)。
        correction_phase = np.zeros_like(freqs)
        omega = 2 * np.pi * freqs
        delta_omega = np.diff(omega)
        delta_gd = gd_correction_ms / 1000  # 转回秒
        
        for i in range(1, len(freqs)):
            correction_phase[i] = (
                correction_phase[i-1] - delta_gd[i-1] * delta_omega[i-1]
            )

        # 8. 维纳风格置信度只抑制不可靠的提升，不改变目标相位。
        H_mag_sq = np.abs(H) ** 2
        max_power = np.max(H_mag_sq)
        
        # 频率相关正则化：高频正则化更强，避免噪声放大
        reg = regularization * max_power * (1 + (freqs / (fs/4)) ** 2)
        reliability = H_mag_sq / (H_mag_sq + reg)
        correction_magnitude = (
            10 ** (mag_correction_db / 20) * reliability
        )
        correction_magnitude[0] = 1.0
        correction_H = correction_magnitude * np.exp(1j * correction_phase)

        # 9. IFFT是循环序列：索引0之后为正时间，尾部为负时间。
        # 将零时刻映射到pre_delay位置，保留可控的非因果部分。
        circular_taps = np.fft.irfft(correction_H, n=n_fft)
        pre_delay_samples = int(pre_delay_ms * fs / 1000)
        target_len = int(filter_length_ms * fs / 1000)
        output_indices = np.arange(target_len) - pre_delay_samples
        fir_taps = circular_taps[output_indices % n_fft].copy()
        
        # 10. 只淡化截断边缘，保留中心校正脉冲。
        window = np.ones(len(fir_taps))
        fade_len = max(1, int(0.05 * len(fir_taps)))
        window[:fade_len] = np.linspace(0, 1, fade_len)
        window[-fade_len:] = np.linspace(1, 0, fade_len)
        fir_taps *= window
        
        # 11. 中频归一化只修正整体电平，不改变校正形状。
        w, h = signal.freqz(fir_taps, worN=n_fft, fs=fs)
        mid_gain = np.mean(np.abs(h[(w > 200) & (w < 1000)]))
        if mid_gain > 0:
            fir_taps /= mid_gain
        
        return MixedPhaseFIR(
            taps=fir_taps,
            pre_delay_ms=pre_delay_ms,
            filter_length_ms=filter_length_ms,
            magnitude_correction_db=mag_correction_db,
            group_delay_correction_ms=gd_correction_ms
        )
    
    def _truncate_ir(self, ir: np.ndarray, target_len: int) -> np.ndarray:
        """智能截断脉冲响应到目标长度，保留能量最集中部分"""
        if len(ir) <= target_len:
            return ir
            
        # 计算能量包络
        window = 1024
        energy = np.convolve(ir ** 2, np.ones(window)/window, mode='same')
        
        # 找到能量最集中的起始位置
        best_start = 0
        best_energy = 0
        step = window // 4
        
        for start in range(0, len(ir) - target_len, step):
            e = np.sum(energy[start:start + target_len])
            if e > best_energy:
                best_energy = e
                best_start = start
        
        return ir[best_start:best_start + target_len]
    
    def _smooth_response(self, freqs: np.ndarray, response: np.ndarray, 
                         n_octave: float) -> np.ndarray:
        """倍频程平滑"""
        smoothed = np.zeros_like(response)
        
        for i, f in enumerate(freqs):
            if f < 20:
                smoothed[i] = response[i]
                continue
                
            f_low = f / (2 ** (n_octave / 2))
            f_high = f * (2 ** (n_octave / 2))
            
            mask = (freqs >= f_low) & (freqs <= f_high)
            if np.any(mask):
                if response.dtype == complex:
                    smoothed[i] = np.mean(response[mask])
                else:
                    smoothed[i] = np.mean(response[mask])
            else:
                smoothed[i] = response[i]
                
        return smoothed

    @staticmethod
    def _transition_weight(
        freqs: np.ndarray,
        start_hz: float,
        end_hz: float,
        high_frequency_weight: float,
    ) -> np.ndarray:
        """在频段边界间生成连续的一阶导数平滑权重。"""
        if end_hz <= start_hz:
            return np.where(freqs > start_hz, high_frequency_weight, 1.0)
        position = np.clip((freqs - start_hz) / (end_hz - start_hz), 0.0, 1.0)
        smoothstep = position * position * (3.0 - 2.0 * position)
        return 1.0 + (high_frequency_weight - 1.0) * smoothstep
    
    def _min_phase_from_magnitude(self, mag: np.ndarray, n_fft: int, fs: int) -> np.ndarray:
        """从单边幅度谱通过实倒谱构造最小相位FIR。"""
        del fs
        log_magnitude = np.log(np.maximum(mag[:n_fft // 2 + 1], 1e-10))
        real_cepstrum = np.fft.irfft(log_magnitude, n=n_fft)

        minimum_phase_cepstrum = np.zeros_like(real_cepstrum)
        minimum_phase_cepstrum[0] = real_cepstrum[0]
        minimum_phase_cepstrum[1:n_fft // 2] = (
            2 * real_cepstrum[1:n_fft // 2]
        )
        minimum_phase_cepstrum[n_fft // 2] = real_cepstrum[n_fft // 2]

        minimum_phase_response = np.exp(
            np.fft.rfft(minimum_phase_cepstrum, n=n_fft)
        )
        taps = np.fft.irfft(minimum_phase_response, n=n_fft)
        return taps[:n_fft // 2]
    
    def _design_allpass_for_groupdelay(
        self, 
        freqs: np.ndarray, 
        gd_correction_ms: np.ndarray,
        filter_length_ms: float,
        fs: int
    ) -> np.ndarray:
        """设计全通滤波器校正群延迟"""
        n_taps = int(filter_length_ms * fs / 1000)
        n_taps = min(n_taps, 4096)  # 限制全通长度
        
        # 目标相位：从群延迟校正积分得到
        omega = 2 * np.pi * freqs
        target_phase = np.zeros_like(freqs)
        d_omega = np.diff(omega)
        gd_sec = gd_correction_ms / 1000
        
        for i in range(1, len(freqs)):
            target_phase[i] = target_phase[i-1] - gd_sec[i-1] * d_omega[i-1]
        
        # 构造全通响应（幅度=1，相位=目标相位）
        n_fft = 8192
        full_freqs = np.fft.rfftfreq(n_fft, 1/fs)
        target_phase_interp = np.interp(full_freqs, freqs, target_phase)
        
        allpass_H = np.exp(1j * target_phase_interp)
        
        # IFFT结果是循环序列，先移到中心再截取因果窗口。
        circular_taps = np.fft.irfft(allpass_H, n=n_fft)
        centered_taps = np.fft.fftshift(circular_taps)

        window = signal.windows.kaiser(n_taps, beta=6)
        center = len(centered_taps) // 2
        start = center - n_taps // 2
        taps = centered_taps[start:start + n_taps] * window

        _, response = signal.freqz(taps, worN=2048, fs=fs)
        audible = np.abs(response)
        reference_gain = np.median(audible[audible > 1e-8])
        if reference_gain > 0:
            taps /= reference_gain
        
        return taps
    
    def apply_fir(self, signal_in: np.ndarray, fir: MixedPhaseFIR) -> np.ndarray:
        """将FIR滤波器应用到信号"""
        return signal.fftconvolve(signal_in, fir.taps, mode='same')
    
    def get_corrected_ir(
        self, 
        original_ir: np.ndarray, 
        fir: MixedPhaseFIR
    ) -> Tuple[np.ndarray, np.ndarray, np.ndarray]:
        """
        获取校正后的脉冲响应和频响
        返回 (corrected_ir, corrected_freqs, corrected_mag_db)
        """
        corrected_ir = signal.fftconvolve(original_ir, fir.taps, mode='full')
        # 对齐时间（去掉预延迟偏移）
        pre_delay_samples = int(fir.pre_delay_ms * self.sample_rate / 1000)
        corrected_ir = corrected_ir[pre_delay_samples:]
        
        n_fft = 8192
        H = np.fft.rfft(corrected_ir, n=n_fft)
        freqs = np.fft.rfftfreq(n_fft, 1/self.sample_rate)
        mag_db = 20 * np.log10(np.abs(H) + 1e-10)
        
        return corrected_ir, freqs, mag_db
    
    def design_hybrid_correction(
        self,
        impulse_response: np.ndarray,
        measured_freqs: np.ndarray,
        measured_mag_db: np.ndarray,
        target_magnitude_db: np.ndarray,
        target_freqs: np.ndarray,
        use_mixed_phase: bool = True,
        fir_length_ms: float = 100.0
    ) -> Tuple[List, Optional[MixedPhaseFIR]]:
        """
        混合校正策略：
        - IIR PEQ处理大的峰谷（最小相位，低延迟）
        - FIR混合相位处理精细校正和群延迟对齐（仅在启用时）
        
        Returns:
            (peq_filters, fir_filter)
        """
        from .filter_design import FilterDesigner, BiquadFilter
        
        peq_designer = FilterDesigner(self.sample_rate)
        
        if not use_mixed_phase:
            # 仅使用PEQ
            peq = peq_designer.design_parametric_eq(
                measured_freqs, measured_mag_db,
                target_magnitude_db, target_freqs
            )
            return peq, None
        
        # 混合模式：
        # 1. 先用PEQ处理300Hz以下大的房间模态（IIR效率高）
        low_freq_mask = measured_freqs < 300
        low_peq = peq_designer.design_parametric_eq(
            measured_freqs[low_freq_mask], measured_mag_db[low_freq_mask],
            target_magnitude_db[np.searchsorted(target_freqs, measured_freqs[low_freq_mask])] 
            if len(target_freqs) == len(measured_freqs) else np.interp(measured_freqs[low_freq_mask], target_freqs, target_magnitude_db),
            measured_freqs[low_freq_mask],
            max_filters=8, max_gain=9, max_cut=-15
        )
        
        # 2. 应用PEQ后的残差由FIR混合相位校正
        # （简化实现：直接从原始IR设计FIR处理剩余部分）
        fir = self.design_correction_filter(
            impulse_response,
            target_magnitude_db,
            target_freqs,
            filter_length_ms=fir_length_ms,
            pre_delay_ms=15.0,
            max_group_delay_correction_ms=12.0,
            schroeder_freq=250.0
        )
        
        return low_peq, fir
