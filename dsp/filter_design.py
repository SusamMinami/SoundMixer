"""
参量均衡滤波器设计模块
"""
import numpy as np
from scipy import signal
from typing import List, Tuple
from dataclasses import dataclass

@dataclass
class BiquadFilter:
    filter_type: str
    freq: float
    gain: float
    q: float
    
    def to_apo_config(self) -> str:
        type_map = {'PK': 'PK', 'LS': 'LS', 'HS': 'HS', 'HP': 'HP', 'LP': 'LP'}
        return f"Filter: ON {type_map[self.filter_type]} Fc {self.freq:.0f} Hz Gain {self.gain:.1f} dB Q {self.q:.2f}"

class FilterDesigner:
    def __init__(self, sample_rate: int = 48000):
        self.sample_rate = sample_rate
        self.filter_freqs = np.array([
            20, 25, 31.5, 40, 50, 63, 80, 100, 125, 160, 200, 250, 315, 400, 500,
            630, 800, 1000, 1250, 1600, 2000, 2500, 3150, 4000, 5000, 6300, 8000,
            10000, 12500, 16000, 20000
        ])
    
    def design_parametric_eq(self, measured_freqs: np.ndarray, measured_mag_db: np.ndarray,
                              target_curve: np.ndarray, target_freqs: np.ndarray,
                              max_filters: int = 16, max_gain: float = 6.0,
                              max_cut: float = -12.0) -> List[BiquadFilter]:
        target_interp = np.interp(measured_freqs, target_freqs, target_curve)
        error = target_interp - measured_mag_db
        error -= np.mean(error[(measured_freqs > 200) & (measured_freqs < 1000)])
        
        error_on_filter_freqs = np.interp(self.filter_freqs, measured_freqs, error)
        
        filters = []
        
        for i, freq in enumerate(self.filter_freqs):
            gain = error_on_filter_freqs[i]
            
            if freq < 300:
                gain = np.clip(gain, max_cut, max_gain)
                q = 1.0 + (abs(gain) / 12.0) * 0.5
            elif freq < 2000:
                gain = np.clip(gain, max_cut * 0.6, max_gain * 0.6)
                q = 1.4
                if abs(gain) < 1.5:
                    continue
            else:
                gain = np.clip(gain, max_cut * 0.4, max_gain * 0.4)
                q = 1.0
                if abs(gain) < 2.0:
                    continue
            
            if freq <= 63:
                f_type = 'LS'
                q = 0.7
            elif freq >= 12500:
                f_type = 'HS'
                q = 0.7
            else:
                f_type = 'PK'
            
            if abs(gain) < 0.5:
                continue
                
            filters.append(BiquadFilter(
                filter_type=f_type,
                freq=freq,
                gain=round(gain, 1),
                q=round(q, 2)
            ))
            
            if len(filters) >= max_filters:
                break
        
        return filters
    
    def calculate_preamp(self, filters: List[BiquadFilter]) -> float:
        max_boost = 0.0
        for f in filters:
            if f.gain > 0:
                max_boost += f.gain * 0.5
        preamp = -(max_boost + 2.0)
        return round(preamp, 1)
    
    def apply_filters(self, input_signal: np.ndarray, filters: List[BiquadFilter]) -> np.ndarray:
        output = input_signal.copy()
        
        for f in filters:
            if f.filter_type == 'PK':
                b, a = self._peaking_eq(f.freq, f.gain, f.q)
            elif f.filter_type == 'LS':
                b, a = self._low_shelf(f.freq, f.gain, f.q)
            elif f.filter_type == 'HS':
                b, a = self._high_shelf(f.freq, f.gain, f.q)
            else:
                continue
            
            output = signal.lfilter(b, a, output)
        
        return output
    
    def _peaking_eq(self, freq: float, gain_db: float, q: float) -> Tuple[np.ndarray, np.ndarray]:
        A = 10 ** (gain_db / 40)
        w0 = 2 * np.pi * freq / self.sample_rate
        alpha = np.sin(w0) / (2 * q)
        
        b0 = 1 + alpha * A
        b1 = -2 * np.cos(w0)
        b2 = 1 - alpha * A
        a0 = 1 + alpha / A
        a1 = -2 * np.cos(w0)
        a2 = 1 - alpha / A
        
        return np.array([b0/a0, b1/a0, b2/a0]), np.array([1, a1/a0, a2/a0])
    
    def _low_shelf(self, freq: float, gain_db: float, q: float) -> Tuple[np.ndarray, np.ndarray]:
        A = 10 ** (gain_db / 40)
        w0 = 2 * np.pi * freq / self.sample_rate
        alpha = np.sin(w0) / 2 * np.sqrt((A + 1/A)*(1/q - 1) + 2)
        
        b0 = A * ((A+1) - (A-1)*np.cos(w0) + 2*np.sqrt(A)*alpha)
        b1 = 2*A * ((A-1) - (A+1)*np.cos(w0))
        b2 = A * ((A+1) - (A-1)*np.cos(w0) - 2*np.sqrt(A)*alpha)
        a0 = (A+1) + (A-1)*np.cos(w0) + 2*np.sqrt(A)*alpha
        a1 = -2 * ((A-1) + (A+1)*np.cos(w0))
        a2 = (A+1) + (A-1)*np.cos(w0) - 2*np.sqrt(A)*alpha
        
        return np.array([b0/a0, b1/a0, b2/a0]), np.array([1, a1/a0, a2/a0])
    
    def _high_shelf(self, freq: float, gain_db: float, q: float) -> Tuple[np.ndarray, np.ndarray]:
        A = 10 ** (gain_db / 40)
        w0 = 2 * np.pi * freq / self.sample_rate
        alpha = np.sin(w0) / 2 * np.sqrt((A + 1/A)*(1/q - 1) + 2)
        
        b0 = A * ((A+1) + (A-1)*np.cos(w0) + 2*np.sqrt(A)*alpha)
        b1 = -2*A * ((A-1) + (A+1)*np.cos(w0))
        b2 = A * ((A+1) + (A-1)*np.cos(w0) - 2*np.sqrt(A)*alpha)
        a0 = (A+1) - (A-1)*np.cos(w0) + 2*np.sqrt(A)*alpha
        a1 = 2 * ((A-1) - (A+1)*np.cos(w0))
        a2 = (A+1) - (A-1)*np.cos(w0) - 2*np.sqrt(A)*alpha
        
        return np.array([b0/a0, b1/a0, b2/a0]), np.array([1, a1/a0, a2/a0])
