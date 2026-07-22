"""
目标曲线生成模块
实现哈曼曲线、B&K曲线、平直曲线等标准目标曲线
"""
import numpy as np
from typing import Literal

class TargetCurves:
    STANDARD_FREQS = np.array([
        20, 25, 31.5, 40, 50, 63, 80, 100, 125, 160, 200, 250, 315, 400, 500,
        630, 800, 1000, 1250, 1600, 2000, 2500, 3150, 4000, 5000, 6300, 8000,
        10000, 12500, 16000, 20000
    ])
    
    @classmethod
    def harman_curve(cls, bass_boost: float = 3.0, treble_rolloff: float = -2.0) -> np.ndarray:
        freqs = cls.STANDARD_FREQS
        curve = np.zeros_like(freqs, dtype=np.float64)
        
        bass_mask = freqs <= 200
        log_freqs = np.log10(freqs[bass_mask])
        log_200 = np.log10(200)
        log_20 = np.log10(20)
        t = (log_freqs - log_20) / (log_200 - log_20)
        curve[bass_mask] = bass_boost * (1 - t**1.5)
        
        treble_mask = freqs >= 2000
        log_freqs_t = np.log10(freqs[treble_mask])
        log_2k = np.log10(2000)
        log_20k = np.log10(20000)
        t_t = (log_freqs_t - log_2k) / (log_20k - log_2k)
        curve[treble_mask] = treble_rolloff * t_t
        
        return curve
    
    @classmethod
    def bk_curve(cls) -> np.ndarray:
        return cls.harman_curve(bass_boost=1.5, treble_rolloff=-4.0)
    
    @classmethod
    def flat_curve(cls) -> np.ndarray:
        return np.zeros_like(cls.STANDARD_FREQS, dtype=np.float64)
    
    @classmethod
    def get_curve(cls, curve_type: Literal['harman', 'bk', 'flat'], 
                  bass_adjust: float = 0.0, treble_adjust: float = 0.0) -> np.ndarray:
        if curve_type == 'harman':
            base = cls.harman_curve()
        elif curve_type == 'bk':
            base = cls.bk_curve()
        elif curve_type == 'flat':
            base = cls.flat_curve()
        else:
            base = cls.harman_curve()
        
        freqs = cls.STANDARD_FREQS
        adjustment = np.zeros_like(base)
        
        bass_mask = freqs <= 200
        adjustment[bass_mask] += bass_adjust
        
        treble_mask = freqs >= 2000
        log_freqs = np.log10(freqs[treble_mask])
        log_2k = np.log10(2000)
        log_20k = np.log10(20000)
        t = (log_freqs - log_2k) / (log_20k - log_2k)
        adjustment[treble_mask] += treble_adjust * t
        
        return base + adjustment
