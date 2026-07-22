"""
声学测量引擎
实现对数扫频信号生成、脉冲响应测量、频响分析
"""
import numpy as np
from scipy import signal
from typing import Tuple, Optional

class MeasurementEngine:
    def __init__(self, sample_rate: int = 48000):
        self.sample_rate = sample_rate
        self.sweep_duration = 5.0
        self.f0 = 20.0
        self.f1 = 20000.0
        self.sweep = None
        self.inv_filter = None
        self._generate_sweep()
    
    def _generate_sweep(self):
        fs = self.sample_rate
        T = self.sweep_duration
        t = np.linspace(0, T, int(fs * T), endpoint=False)
        
        w1 = 2 * np.pi * self.f0
        w2 = 2 * np.pi * self.f1
        K = T * w1 / np.log(w2 / w1)
        L = T / np.log(w2 / w1)
        
        self.sweep = np.sin(K * (np.exp(t / L) - 1))
        self.inv_filter = np.flip(self.sweep) * np.exp(t / L) * (w1 / (2 * np.pi * (w2 - w1)))
    
    def get_sweep_signal(self, amplitude: float = 0.8) -> np.ndarray:
        fade_samples = int(0.01 * self.sample_rate)
        sig = self.sweep * amplitude
        sig[:fade_samples] *= np.linspace(0, 1, fade_samples)
        sig[-fade_samples:] *= np.linspace(1, 0, fade_samples)
        return sig
    
    def analyze_recording(self, recorded: np.ndarray) -> Tuple[np.ndarray, Tuple[np.ndarray, np.ndarray]]:
        fs = self.sample_rate
        
        corr = signal.correlate(recorded, self.sweep, mode='valid')
        start_idx = np.argmax(np.abs(corr))
        
        sweep_len = len(self.sweep)
        recorded_segment = recorded[start_idx:start_idx + sweep_len]
        
        if len(recorded_segment) < sweep_len:
            recorded_segment = np.pad(recorded_segment, (0, sweep_len - len(recorded_segment)))
        
        impulse_response = signal.convolve(recorded_segment, self.inv_filter, mode='same')
        
        ir_length = int(fs * 0.5)
        impulse_response = impulse_response[:ir_length]
        
        n_fft = 32768
        freq_response = np.fft.rfft(impulse_response, n=n_fft)
        freqs = np.fft.rfftfreq(n_fft, 1/fs)
        mag_db = 20 * np.log10(np.abs(freq_response) + 1e-10)
        
        return impulse_response, (freqs, mag_db)
    
    def smooth_frequency_response(self, freqs: np.ndarray, mag_db: np.ndarray, 
                                   n_octave: float = 1/3) -> Tuple[np.ndarray, np.ndarray]:
        smoothed = np.zeros_like(mag_db)
        
        for i, f in enumerate(freqs):
            if f < 20 or f > 20000:
                smoothed[i] = mag_db[i]
                continue
            
            f_low = f / (2 ** (n_octave / 2))
            f_high = f * (2 ** (n_octave / 2))
            
            mask = (freqs >= f_low) & (freqs <= f_high)
            if np.any(mask):
                smoothed[i] = np.mean(mag_db[mask])
            else:
                smoothed[i] = mag_db[i]
        
        return freqs, smoothed
    
    @staticmethod
    def average_measurements(measurements: list, freq_points: Optional[np.ndarray] = None) -> Tuple[np.ndarray, np.ndarray]:
        if freq_points is None:
            freq_points = measurements[0][0]
        
        mags_linear = []
        for freqs, mag_db in measurements:
            mag_resampled = np.interp(freq_points, freqs, mag_db)
            mags_linear.append(10 ** (mag_resampled / 20))
        
        avg_mag_linear = np.mean(mags_linear, axis=0)
        avg_mag_db = 20 * np.log10(avg_mag_linear + 1e-10)
        
        return freq_points, avg_mag_db
