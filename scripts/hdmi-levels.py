#!/usr/bin/env python3
"""Measure per-route HDMI sweep levels and 1/6-octave frequency response."""

from __future__ import annotations

import argparse
import importlib.util
import json
import math
import sys
from pathlib import Path
from types import ModuleType
from typing import Dict, List, Optional, Sequence, Tuple

import numpy as np


DEFAULT_MEASUREMENTS_DIR = (
    Path.home()
    / "Library/Application Support/com.tuningexpert.desktop/measurements/hdmi-50"
)

FFT_SIZE = 1 << 19
RESPONSE_FFT_SIZE = 48_000
RESPONSE_WINDOW_SAMPLES = 9_600
RESPONSE_PRE_PEAK_SAMPLES = 288
RESPONSE_NOISE_STARTS = range(0, 86_000, RESPONSE_WINDOW_SAMPLES)

LEVEL_LOW_HZ = 300.0
LEVEL_HIGH_HZ = 3000.0
LEVEL_WINDOW_SECONDS = 0.09
LEVEL_NOISE_LIMIT_SAMPLES = 90_000
IMPULSE_OFFSET_SAMPLES = 250

REFERENCE_BASE_SECONDS = 2.0
ANALYSIS_SLOT_SECONDS = 8.0
BAND_CENTERS_HZ = 1000.0 * 2.0 ** (np.arange(-26, 20, dtype=np.float64) / 6.0)
TINY_POWER = 1e-22


class AnalysisError(RuntimeError):
    pass


def load_check_module() -> ModuleType:
    check_path = Path(__file__).resolve().with_name("check-hdmi-sweeps.py")
    if not check_path.is_file():
        raise AnalysisError(f"missing helper script: {check_path}")

    module_name = "_soundmixer_check_hdmi_sweeps"
    spec = importlib.util.spec_from_file_location(module_name, check_path)
    if spec is None or spec.loader is None:
        raise AnalysisError(f"cannot load helper script: {check_path}")

    module = importlib.util.module_from_spec(spec)
    sys.modules[module_name] = module
    previous_dont_write_bytecode = sys.dont_write_bytecode
    sys.dont_write_bytecode = True
    try:
        spec.loader.exec_module(module)
    finally:
        sys.dont_write_bytecode = previous_dont_write_bytecode
    return module


def power_to_db(values: np.ndarray) -> np.ndarray:
    array = np.asarray(values, dtype=np.float64)
    return 10.0 * np.log10(np.maximum(array, TINY_POWER))


def response_band_power(impulse: np.ndarray, start: int) -> np.ndarray:
    window = impulse[start : start + RESPONSE_WINDOW_SAMPLES].copy()
    if window.size != RESPONSE_WINDOW_SAMPLES:
        raise AnalysisError("impulse response is too short for frequency analysis")

    window[:240] *= np.hanning(480)[:240]
    window[-2000:] *= np.hanning(4000)[-2000:]
    power = np.abs(np.fft.rfft(window, RESPONSE_FFT_SIZE)) ** 2

    low_edges = np.rint(BAND_CENTERS_HZ / 2.0 ** (1.0 / 12.0)).astype(int)
    high_edges = np.rint(BAND_CENTERS_HZ * 2.0 ** (1.0 / 12.0)).astype(int)
    return np.array(
        [np.mean(power[low:high], dtype=np.float64) for low, high in zip(low_edges, high_edges)],
        dtype=np.float64,
    )


def rounded(value: float, digits: int = 1) -> float:
    result = round(float(value), digits)
    return 0.0 if result == 0.0 else result


def route_order(check_module: ModuleType) -> Tuple[str, ...]:
    return tuple(str(route) for route in check_module.ROUTE_LABELS)


def analyze_samples(
    samples: np.ndarray,
    reference_sweep: np.ndarray,
    routes: Sequence[str],
    sample_rate: int,
    sweep_step_seconds: float,
) -> Dict[str, object]:
    route_list = list(routes)
    if "C" not in route_list:
        raise AnalysisError("center route C is required for impulse alignment")

    sweep_fft = np.fft.rfft(reference_sweep, FFT_SIZE)
    frequencies = np.fft.rfftfreq(FFT_SIZE, 1.0 / sample_rate)
    slot_samples = int(round(ANALYSIS_SLOT_SECONDS * sample_rate))
    level_window_samples = int(round(LEVEL_WINDOW_SECONDS * sample_rate))

    starts = [
        int(round((REFERENCE_BASE_SECONDS + index * sweep_step_seconds) * sample_rate))
        for index in range(len(route_list))
    ]
    if samples.size < starts[-1] + slot_samples:
        required_seconds = (starts[-1] + slot_samples) / sample_rate
        raise AnalysisError(
            f"recording is too short: {samples.size / sample_rate:.2f}s < {required_seconds:.2f}s"
        )

    cross_spectra = []
    for start in starts:
        segment = samples[start : start + slot_samples]
        cross_spectra.append(
            np.fft.rfft(segment, FFT_SIZE) * np.conj(sweep_fft)
        )

    center_index = route_list.index("C")
    center_impulse = np.fft.irfft(cross_spectra[center_index] * frequencies, n=FFT_SIZE)
    center_peak = int(np.argmax(np.abs(center_impulse[: 3 * sample_rate])))
    impulse_offset = center_peak - IMPULSE_OFFSET_SAMPLES
    response_start = impulse_offset - RESPONSE_PRE_PEAK_SAMPLES
    if response_start < 0:
        raise AnalysisError("impulse alignment fell outside the analysis window")

    raw_response_db: List[np.ndarray] = []
    confidence_db: List[np.ndarray] = []
    absolute_levels_db: List[float] = []
    level_confidence_db: List[float] = []

    level_band = ((frequencies >= LEVEL_LOW_HZ) & (frequencies < LEVEL_HIGH_HZ)).astype(np.float64)
    level_band *= frequencies

    for cross_spectrum in cross_spectra:
        impulse = np.fft.irfft(cross_spectrum * frequencies, n=FFT_SIZE)
        signal_power = response_band_power(impulse, response_start)
        noise_power = np.median(
            np.stack(
                [response_band_power(impulse, start) for start in RESPONSE_NOISE_STARTS],
                axis=0,
            ),
            axis=0,
        )
        raw_response_db.append(power_to_db(signal_power - noise_power))
        confidence_db.append(power_to_db(signal_power / np.maximum(noise_power, TINY_POWER)))

        band_impulse = np.fft.irfft(cross_spectrum * level_band, n=FFT_SIZE)
        signal_energy = float(
            np.sum(band_impulse[impulse_offset : impulse_offset + level_window_samples] ** 2)
        )
        noise_energy = np.array(
            [
                np.sum(band_impulse[start : start + level_window_samples] ** 2)
                for start in range(0, LEVEL_NOISE_LIMIT_SAMPLES - level_window_samples, level_window_samples)
            ],
            dtype=np.float64,
        )
        median_noise_energy = float(np.median(noise_energy))
        signal_energy_clean = max(0.0, signal_energy - median_noise_energy)
        absolute_levels_db.append(
            float(power_to_db(signal_energy_clean / (LEVEL_HIGH_HZ - LEVEL_LOW_HZ)))
        )
        level_confidence_db.append(
            float(power_to_db(signal_energy / max(median_noise_energy, TINY_POWER)))
        )

    response_array = np.stack(raw_response_db, axis=0)
    confidence_array = np.stack(confidence_db, axis=0)
    midrange_mask = (BAND_CENTERS_HZ >= LEVEL_LOW_HZ) & (BAND_CENTERS_HZ <= LEVEL_HIGH_HZ)
    midrange_power = np.average(
        10.0 ** (response_array[:, midrange_mask] / 10.0),
        axis=1,
        weights=BAND_CENTERS_HZ[midrange_mask],
    )
    normalized_response = response_array - power_to_db(midrange_power)[:, None]

    levels_array = np.asarray(absolute_levels_db, dtype=np.float64)
    front_average_db = float(np.mean(levels_array[:2]))
    relative_levels_db = levels_array - front_average_db

    absolute_map = {
        route: rounded(value, 1) for route, value in zip(route_list, absolute_levels_db)
    }
    relative_map = {
        route: rounded(value, 1) for route, value in zip(route_list, relative_levels_db)
    }
    level_confidence_map = {
        route: rounded(value, 1) for route, value in zip(route_list, level_confidence_db)
    }
    response_map = {
        route: [rounded(value, 1) for value in row]
        for route, row in zip(route_list, normalized_response)
    }
    response_confidence_map = {
        route: [rounded(value, 1) for value in row]
        for route, row in zip(route_list, confidence_array)
    }

    return {
        "routes": route_list,
        "uncalibrated_front_average_db": rounded(front_average_db, 1),
        "levels_300_3000": {
            "uncalibrated_db": absolute_map,
            "relative_to_front_db": relative_map,
            "confidence_db": level_confidence_map,
        },
        "frequency_response": {
            "bandwidth_octaves": 1.0 / 6.0,
            "normalization": "relative_to_own_midrange_300_3000_hz",
            "frequencies_hz": [rounded(value, 2) for value in BAND_CENTERS_HZ],
            "relative_db": response_map,
            "confidence_db": response_confidence_map,
        },
    }


def emit_error(message: str, extra: Optional[Dict[str, object]] = None) -> None:
    payload: Dict[str, object] = {"error": message}
    if extra:
        payload.update(extra)
    print(json.dumps(payload, ensure_ascii=False, allow_nan=False), file=sys.stderr)


def parse_args(argv: Optional[Sequence[str]] = None) -> argparse.Namespace:
    parser = argparse.ArgumentParser(
        description=(
            "Measure HDMI 5.0 route levels and 1/6-octave response from a complete "
            "five-sweep WAV capture."
        )
    )
    parser.add_argument("wav", nargs="?", help="input WAV capture")
    parser.add_argument(
        "--latest",
        action="store_true",
        help=(
            "use the newest WAV in "
            "~/Library/Application Support/com.tuningexpert.desktop/measurements/hdmi-50"
        ),
    )
    parser.add_argument("--ffmpeg", help="ffmpeg executable path")
    args = parser.parse_args(argv)
    if args.latest and args.wav:
        parser.error("provide either a WAV path or --latest")
    if not args.latest and not args.wav:
        parser.error("provide a WAV path or --latest")
    return args


def main(argv: Optional[Sequence[str]] = None) -> int:
    args = parse_args(argv)
    try:
        check_module = load_check_module()
        ffmpeg = check_module.find_ffmpeg(args.ffmpeg)
        if args.latest:
            paths = check_module.expand_inputs(
                [str(DEFAULT_MEASUREMENTS_DIR)], keep_order=False
            )
            path = paths[-1]
        else:
            paths = check_module.expand_inputs([args.wav], keep_order=True)
            if len(paths) != 1:
                raise AnalysisError(f"expected one WAV file, got {len(paths)}")
            path = paths[0]

        reference_sweep = check_module.build_reference_sweep()
        integrity = check_module.analyze_file(
            path,
            ffmpeg,
            reference_sweep,
            check_module.DEFAULT_SNR_THRESHOLD_DB,
        )
        if not integrity.complete:
            routes = {
                route.route: {
                    "present": route.present,
                    "snr_db": rounded(route.snr_db, 2),
                }
                for route in integrity.routes
            }
            emit_error(
                "incomplete sweep capture",
                {
                    "file": str(path),
                    "complete": False,
                    "missing": integrity.missing,
                    "routes": routes,
                },
            )
            return 1

        samples = check_module.decode_wav(ffmpeg, path)
        measurement = analyze_samples(
            samples,
            reference_sweep,
            route_order(check_module),
            int(check_module.SAMPLE_RATE),
            float(check_module.SWEEP_STEP),
        )
    except (AnalysisError, RuntimeError) as error:
        emit_error(str(error))
        return 2
    except (OSError, ValueError) as error:
        emit_error(str(error))
        return 2

    payload: Dict[str, object] = {
        "file": str(path),
        "complete": True,
        "missing": [],
        "start_seconds": rounded(integrity.start_seconds, 4),
    }
    payload.update(measurement)
    print(json.dumps(payload, ensure_ascii=False, allow_nan=False, indent=2))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
