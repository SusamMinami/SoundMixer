"""
混合相位FIR滤波器设计模块
实现Dirac Live风格的混合相位校正：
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
        n_fft = 8192
        H = np.fft.rfft(ir, n=n_fft)
        freqs = np.fft.rfftfreq(n_fft, 1/fs)
        
        measured_mag_db = 20 * np.log10(np.abs(H) + 1e-10)
        measured_phase = np.unwrap(np.angle(H))
        
        # 3. 平滑幅度响应
        measured_mag_db = self._smooth_response(freqs, measured_mag_db, smooth_octaves)
        
        # 4. 计算目标幅度响应
        if target_magnitude_db is None:
            target_mag_db = np.zeros_like(freqs)  # 默认平直
        if target_freqs is not None:
            target_mag_interp = np.interp(freqs, target_freqs, target_magnitude_db)
        else:
            target_mag_interp = target_magnitude_db
            
        # 5. 计算需要的幅度校正
        mag_correction_db = target_mag_interp - measured_mag_db
        
        # 施罗德频率以上限制校正量（保护音色）
        high_freq_mask = freqs > schroeder_freq
        mag_correction_db[high_freq_mask] *= 0.4  # 高频只做40%校正
        mag_correction_db = np.clip(mag_correction_db, -12, 9)
        
        # 6. 计算群延迟并校正
        # 群延迟 = -d(phase)/dω
        group_delay = -np.gradient(measured_phase, 2 * np.pi * freqs / fs)
        group_delay_ms = group_delay * 1000
        
        # 平滑群延迟
        group_delay_ms = self._smooth_response(freqs, group_delay_ms, 1/6)
        
        # 目标群延迟：平直（所有频率同时到达）
        # 参考低频平均延迟作为基准
        low_freq_mask = freqs < 200
        reference_delay = np.median(group_delay_ms[low_freq_mask])
        target_group_delay_ms = np.ones_like(freqs) * reference_delay
        
        # 计算群延迟校正量
        gd_correction_ms = target_group_delay_ms - group_delay_ms
        
        # 限制校正量，避免过长的非因果部分
        gd_correction_ms = np.clip(gd_correction_ms, 
                                   -max_group_delay_correction_ms, 
                                   max_group_delay_correction_ms/2)
        
        # 施罗德频率以上减少群延迟校正（高频相位感知弱）
        gd_correction_ms[high_freq_mask] *= 0.5
        
        # 7. 从幅度和相位校正构造期望频率响应
        # 校正后的幅度
        desired_mag = 10 ** ((measured_mag_db + mag_correction_db) / 20)
        # 校正后的相位（对消原有群延迟偏差）
        # 群延迟转相位：积分 -group_delay * dω
        desired_phase = np.zeros_like(freqs)
        omega = 2 * np.pi * freqs
        delta_omega = np.diff(omega)
        delta_gd = gd_correction_ms / 1000  # 转回秒
        
        for i in range(1, len(freqs)):
            desired_phase[i] = desired_phase[i-1] - delta_gd[i-1] * delta_omega[i-1]
        
        # 构造复数频率响应
        desired_H = desired_mag * np.exp(1j * desired_phase)
        
        # 8. 添加正则化（维纳滤波风格）避免深度零极点
        # H_inv = conj(H) * desired / (|H|^2 + regularization)
        H_conj = np.conj(H[:len(desired_H)])
        H_mag_sq = np.abs(H[:len(desired_H)]) ** 2
        
        # 频率相关正则化：高频正则化更强，避免噪声放大
        reg = regularization * (1 + (freqs / (fs/4)) ** 2)
        
        inverse_H = (H_conj * desired_H) / (H_mag_sq + reg)
        
        # 9. 转换为最小相位 + 全通分解（混合相位设计）
        # 先做最小相位逆滤波器
        min_phase_taps = self._min_phase_from_magnitude(
            np.abs(inverse_H), n_fft, fs
        )
        
        # 再设计全通滤波器校正群延迟
        allpass_taps = self._design_allpass_for_groupdelay(
            freqs, gd_correction_ms, filter_length_ms, fs
        )
        
        # 10. 卷积最小相位部分和全通部分，加上预延迟
        fir_taps = signal.convolve(min_phase_taps, allpass_taps, mode='same')
        
        # 添加预延迟（将脉冲峰移到预延迟位置，容纳非因果部分）
        pre_delay_samples = int(pre_delay_ms * fs / 1000)
        fir_taps = np.pad(fir_taps, (pre_delay_samples, 0))
        
        # 截断到目标长度
        target_len = int(filter_length_ms * fs / 1000)
        if len(fir_taps) > target_len:
            fir_taps = fir_taps[:target_len]
        else:
            fir_taps = np.pad(fir_taps, (0, target_len - len(fir_taps)))
        
        # 11. 加窗减少振铃
        window = signal.windows.hann(len(fir_taps))
        # 只在两端施加窗
        fade_len = int(0.1 * len(fir_taps))
        window[:fade_len] = np.linspace(0, 1, fade_len)
        window[-fade_len:] = np.linspace(1, 0, fade_len)
        window[fade_len:-fade_len] = 1
        fir_taps *= window
        
        # 12. 归一化增益
        # 计算直流增益并归一化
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
    
    def _min_phase_from_magnitude(self, mag: np.ndarray, n_fft: int, fs: int) -> np.ndarray:
        """从幅度响应构造最小相位滤波器（希尔伯特变换法）"""
        # 确保长度一致
        mag = mag[:n_fft//2 + 1]
        
        # 对数幅度
        log_mag = np.log(np.maximum(mag, 1e-10))
        
        # 最小相位实部和虚部（希尔伯特变换关系）
        # 创建完整谱用于希尔伯特变换
        full_log_mag = np.concatenate([log_mag, np.flip(log_mag[1:-1])])
        
        # FFT希尔伯特变换
        fft_log = np.fft.fft(full_log_mag)
        n = len(full_log_mag)
        h = np.zeros(n)
        h[0] = 1
        h[1:n//2] = 2
        if n % 2 == 0:
            h[n//2] = 1
        
        min_phase_spectrum = -np.fft.ifft(fft_log * 1j * h).real
        
        # 构造最小相位频率响应
        min_phase_H = mag[:n_fft//2 + 1] * np.exp(1j * min_phase_spectrum[:n_fft//2 + 1])
        
        # 对称化用于IFFT
        full_H = np.concatenate([min_phase_H, np.conj(np.flip(min_phase_H[1:-1]))])
        
        # IFFT得到时域系数
        taps = np.fft.irfft(min_phase_H, n=n_fft)
        
        # 截取前半部分（最小相位能量集中在开头）
        taps = taps[:n_fft//2]
        
        # 移除以循环卷积前缀
        taps = np.roll(taps, n_fft//4)
        
        return taps
    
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
        
        # 对称化
        full_H = np.concatenate([allpass_H, np.conj(np.flip(allpass_H[1:-1]))])
        
        # IFFT
        taps = np.fft.irfft(allpass_H, n=n_fft)
        
        # 加窗截取
        window = signal.windows.kaiser(n_taps, beta=6)
        center = len(taps) // 2
        start = center - n_taps // 2
        taps = taps[start:start + n_taps] * window
        
        # 归一化
        taps /= np.max(np.abs(taps)) + 1e-10
        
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
