"""
Equalizer APO 配置管理模块
支持PEQ滤波器和FIR卷积滤波（混合相位校正）
"""
import os
import numpy as np
import subprocess
from pathlib import Path
from typing import List, Optional, Tuple
from dataclasses import dataclass, field
from .filter_design import BiquadFilter
from .fir_mixed_phase import MixedPhaseFIR

@dataclass
class EqApoConfig:
    preamp: float
    filters: List[BiquadFilter] = field(default_factory=list)
    fir_filters: List[Tuple[MixedPhaseFIR, str]] = field(default_factory=list)  # (fir, wav_path)
    device_id: Optional[str] = None
    notes: str = ""
    use_mixed_phase: bool = False

class EqApoConfigurator:
    def __init__(self, custom_config_dir: Optional[Path] = None):
        self.install_path = self._find_install_path()
        self.config_dir = custom_config_dir
        if self.config_dir is None and self.install_path:
            self.config_dir = self.install_path / "config"
    
    def _find_install_path(self) -> Optional[Path]:
        try:
            import winreg
            key = winreg.OpenKey(
                winreg.HKEY_LOCAL_MACHINE,
                r"SOFTWARE\EqualizerAPO",
                0,
                winreg.KEY_READ | winreg.KEY_WOW64_64KEY
            )
            install_dir, _ = winreg.QueryValueEx(key, "InstallDir")
            winreg.CloseKey(key)
            return Path(install_dir)
        except:
            pass
        
        default_paths = [
            Path(r"C:\Program Files\EqualizerAPO"),
            Path(r"C:\Program Files (x86)\EqualizerAPO"),
        ]
        
        for p in default_paths:
            if p.exists():
                return p
        
        return None
    
    def is_installed(self) -> bool:
        return self.install_path is not None
    
    def _get_config_file(self, device_id: Optional[str] = None) -> Path:
        if self.config_dir is None:
            raise RuntimeError("Config directory not set")
        if device_id:
            return self.config_dir / f"device_{device_id}.txt"
        return self.config_dir / "config.txt"
    
    def _get_fir_dir(self) -> Path:
        """获取FIR滤波器WAV文件存放目录"""
        if self.config_dir is None:
            raise RuntimeError("Config directory not set")
        fir_dir = self.config_dir / "fir_filters"
        fir_dir.mkdir(exist_ok=True)
        return fir_dir
    
    def export_fir_wavs(self, config: EqApoConfig) -> List[Tuple[MixedPhaseFIR, str]]:
        """导出FIR滤波器为WAV文件，返回(fir, 相对路径)列表"""
        fir_dir = self._get_fir_dir()
        result = []
        
        for i, (fir, _) in enumerate(config.fir_filters):
            wav_name = f"correction_ch{i+1}.wav"
            wav_path = fir_dir / wav_name
            
            # 导出WAV
            try:
                import soundfile as sf
                max_val = np_max = np.max(np.abs(fir.taps))
                if max_val > 0:
                    normalized = fir.taps / max_val * 0.9
                else:
                    normalized = fir.taps
                sf.write(str(wav_path), normalized.astype(np.float32), 48000, subtype='FLOAT')
                result.append((fir, f"fir_filters/{wav_name}"))
            except ImportError:
                # soundfile不可用时使用scipy
                from scipy.io import wavfile
                max_val = np_max = np.max(np.abs(fir.taps))
                if max_val > 0:
                    normalized = fir.taps / max_val * 0.9
                else:
                    normalized = fir.taps
                wavfile.write(str(wav_path), 48000, normalized.astype(np.float32))
                result.append((fir, f"fir_filters/{wav_name}"))
        
        return result
    
    def generate_config_text(self, config: EqApoConfig) -> str:
        lines = []
        lines.append("# ==========================================")
        lines.append("# 调音专家自动生成配置")
        if config.use_mixed_phase:
            lines.append("# 校正模式: 混合相位FIR (瞬态优化+声像聚焦)")
        else:
            lines.append("# 校正模式: 参量均衡PEQ")
        lines.append(f"# 生成时间: {os.popen('date /t & time /t').read().strip()}")
        if config.notes:
            lines.append(f"# 备注: {config.notes}")
        lines.append("# TUNING_EXPERT_ENABLED")
        lines.append("# ==========================================")
        lines.append("")
        
        # 前置增益
        lines.append(f"Preamp: {config.preamp:.1f} dB")
        lines.append("")
        
        # FIR卷积滤波器（混合相位模式优先）
        if config.use_mixed_phase and config.fir_filters:
            lines.append("# ==========================================")
            lines.append("# 混合相位FIR卷积 - 瞬态优化+声像聚焦")
            lines.append("# ==========================================")
            lines.append("")
            
            for i, (fir, wav_rel_path) in enumerate(config.fir_filters):
                lines.append(f"# FIR滤波器 #{i+1}")
                lines.append(f"# 长度: {fir.filter_length_ms:.1f}ms, 预延迟: {fir.pre_delay_ms:.1f}ms")
                lines.append(f"Channel: {i+1}")
                lines.append(f"Convolution: {wav_rel_path}")
                lines.append("")
            
            # FIR之后用少量PEQ微调剩余误差
            if config.filters:
                lines.append("# ==========================================")
                lines.append("# PEQ精细微调")
                lines.append("# ==========================================")
                lines.append("")
                
                filter_idx = 1
                for f in config.filters:
                    lines.append(f"Filter {filter_idx}: {f.to_apo_config()}")
                    filter_idx += 1
                lines.append("")
        else:
            # 纯PEQ模式
            if config.filters:
                lines.append("# ==========================================")
                lines.append("# 参量均衡滤波器")
                lines.append("# ==========================================")
                lines.append("")
                
                for i, f in enumerate(config.filters, 1):
                    lines.append(f"Filter {i}: {f.to_apo_config()}")
                lines.append("")
        
        return "\n".join(lines)
    
    def apply_config(self, config: EqApoConfig, export_fir: bool = True) -> bool:
        if not self.is_installed() or self.config_dir is None:
            return False
        
        # 导出FIR WAV文件
        if export_fir and config.use_mixed_phase and config.fir_filters:
            config.fir_filters = self.export_fir_wavs(config)
        
        config_text = self.generate_config_text(config)
        config_file = self._get_config_file(config.device_id)
        
        # 备份原配置
        if config_file.exists():
            backup_file = config_file.with_suffix('.backup.txt')
            if not backup_file.exists():
                import shutil
                shutil.copy2(config_file, backup_file)
        
        # 写入新配置
        with open(config_file, 'w', encoding='utf-8') as f:
            f.write(config_text)
        
        return True
    
    def disable(self, device_id: Optional[str] = None) -> bool:
        if not self.is_installed() or self.config_dir is None:
            return False
        
        config_file = self._get_config_file(device_id)
        backup_file = config_file.with_suffix('.backup.txt')
        
        if backup_file.exists():
            import shutil
            shutil.copy2(backup_file, config_file)
        else:
            with open(config_file, 'w', encoding='utf-8') as f:
                f.write("# EQ已禁用\n")
                f.write("# TUNING_EXPERT_DISABLED\n")
        
        return True
