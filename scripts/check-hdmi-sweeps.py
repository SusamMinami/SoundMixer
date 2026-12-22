#!/usr/bin/env python3
"""Check HDMI 5.0 WAV captures for five 40-12000 Hz logarithmic sweeps."""

from __future__ import annotations

import argparse
import datetime as dt
import glob
import json
import math
import os
import shutil
import subprocess
import sys
from dataclasses import dataclass
from pathlib import Path
from typing import Dict, List, Optional, Sequence, Tuple

import numpy as np


SAMPLE_RATE = 48_000
SWEEP_START_HZ = 40.0
SWEEP_END_HZ = 12_000.0
SWEEP_DURATION = 5.0
SWEEP_COUNT = 5
SWEEP_STEP = 6.0
FADE_SECONDS = 0.01

SWEEP_SAMPLES = int(round(SAMPLE_RATE * SWEEP_DURATION))
STEP_SAMPLES = int(round(SAMPLE_RATE * SWEEP_STEP))
SEARCH_TOLERANCE_SECONDS = 0.15
SEARCH_TOLERANCE_SAMPLES = int(round(SAMPLE_RATE * SEARCH_TOLERANCE_SECONDS))

STFT_SIZE = 4096
STFT_HOP = 512
SNR_BAND_EDGES = np.geomspace(SWEEP_START_HZ, SWEEP_END_HZ, 9)
ROUTE_LABELS = ("FL", "FR", "C", "SL", "SR")

DEFAULT_SNR_THRESHOLD_DB = 1.0
MATCH_Z_FOR_REFINEMENT = 8.0
NOISE_GUARD_SECONDS = 0.10


class ToolError(RuntimeError):
    pass


@dataclass
class RouteResult:
    route: str
    present: bool
    snr_db: float
    match_z: float
    peak_seconds: float


@dataclass
class FileResult:
    path: Path
    mtime: float
    start_seconds: float
    routes: List[RouteResult]

    @property
    def missing(self) -> List[str]:
        return [route.route for route in self.routes if not route.present]

    @property
    def complete(self) -> bool:
        return not self.missing


def find_ffmpeg(explicit: Optional[str]) -> str:
    candidates: List[Optional[str]] = [
        explicit,
        os.environ.get("FFMPEG"),
        shutil.which("ffmpeg"),
        "/opt/homebrew/bin/ffmpeg",
        "/usr/local/bin/ffmpeg",
        os.path.expanduser("~/bin/ffmpeg"),
    ]
    for candidate in candidates:
        if not candidate:
            continue
        path = Path(candidate).expanduser()
        if path.is_file() and os.access(str(path), os.X_OK):
            return str(path)
    raise ToolError("ffmpeg not found; pass --ffmpeg or set FFMPEG")


def expand_inputs(raw_paths: Sequence[str], keep_order: bool) -> List[Path]:
    expanded: List[Path] = []
    seen = set()
    for raw in raw_paths:
        text = os.path.expanduser(raw)
        path = Path(text)
        if any(char in text for char in "*?["):
            matches = [Path(item) for item in glob.glob(text)]
            if not matches:
                raise ToolError(f"no files match: {raw}")
        elif path.is_dir():
            matches = [
                item
                for item in path.iterdir()
                if item.is_file() and item.suffix.lower() == ".wav"
            ]
            if not matches:
                raise ToolError(f"no WAV files in directory: {path}")
        else:
            if not path.is_file():
                raise ToolError(f"file not found: {path}")
            matches = [path]

        for item in matches:
            if not item.is_file():
                continue
            key = str(item.resolve())
            if key not in seen:
                seen.add(key)
                expanded.append(item.resolve())

    if not expanded:
        raise ToolError("no input files")
    if not keep_order:
        expanded.sort(key=lambda item: (item.stat().st_mtime_ns, str(item)))
    return expanded


def decode_wav(ffmpeg: str, path: Path) -> np.ndarray:
    command = [
        ffmpeg,
        "-v",
        "error",
        "-nostdin",
        "-i",
        str(path),
        "-map",
        "0:a:0",
        "-vn",
        "-ac",
        "1",
        "-ar",
        str(SAMPLE_RATE),
        "-f",
        "f32le",
        "-",
    ]
    result = subprocess.run(command, stdout=subprocess.PIPE, stderr=subprocess.PIPE)
    if result.returncode != 0:
        message = result.stderr.decode("utf-8", "replace").strip()
        raise ToolError(f"ffmpeg failed for {path}: {message or 'unknown error'}")
    samples = np.frombuffer(result.stdout, dtype="<f4").astype(np.float64)
    if samples.size == 0:
        raise ToolError(f"no audio samples decoded from {path}")
    if not np.all(np.isfinite(samples)):
        raise ToolError(f"non-finite samples in {path}")
    return samples


def build_reference_sweep() -> np.ndarray:
    time = np.arange(SWEEP_SAMPLES, dtype=np.float64) / SAMPLE_RATE
    log_ratio = math.log(SWEEP_END_HZ / SWEEP_START_HZ)
    k = SWEEP_DURATION * 2.0 * math.pi * SWEEP_START_HZ / log_ratio
    scale = SWEEP_DURATION / log_ratio
    reference = np.sin(k * (np.exp(time / scale) - 1.0))

    fade_samples = int(round(SAMPLE_RATE * FADE_SECONDS))
    if fade_samples > 0:
        fade_in = np.arange(fade_samples, dtype=np.float64) / fade_samples
        fade_out = np.arange(fade_samples - 1, -1, -1, dtype=np.float64) / fade_samples
        reference[:fade_samples] *= fade_in
        reference[-fade_samples:] *= fade_out
    return reference


def normalized_correlation(samples: np.ndarray, reference: np.ndarray) -> np.ndarray:
    if samples.size < reference.size:
        raise ToolError(
            f"recording is too short: {samples.size / SAMPLE_RATE:.2f}s < "
            f"{reference.size / SAMPLE_RATE:.2f}s"
        )
    length = 1 << (samples.size + reference.size - 2).bit_length()
    spectrum = np.fft.rfft(samples, length) * np.conj(np.fft.rfft(reference, length))
    correlation = np.fft.irfft(spectrum, length)[: samples.size - reference.size + 1]

    cumulative = np.empty(samples.size + 1, dtype=np.float64)
    cumulative[0] = 0.0
    np.cumsum(samples * samples, out=cumulative[1:])
    window_energy = np.maximum(cumulative[reference.size :] - cumulative[:-reference.size], 0.0)
    reference_energy = float(np.dot(reference, reference))
    denominator = np.sqrt(window_energy * reference_energy)
    normalized = np.zeros_like(correlation)
    np.divide(correlation, denominator, out=normalized, where=denominator > 1e-20)
    return normalized


def top_peaks(values: np.ndarray, count: int, separation_samples: int) -> List[int]:
    top_count = min(4096, values.size)
    if top_count == values.size:
        candidate_indices = np.arange(values.size)
    else:
        candidate_indices = np.argpartition(values, values.size - top_count)[-top_count:]
    ordered = candidate_indices[np.argsort(values[candidate_indices])[::-1]]

    peaks: List[int] = []
    for index in ordered:
        peak = int(index)
        if all(abs(peak - existing) > separation_samples for existing in peaks):
            peaks.append(peak)
            if len(peaks) >= count:
                break
    return peaks


def local_peak(
    absolute_correlation: np.ndarray,
    center: int,
    tolerance: int,
) -> Tuple[int, float]:
    start = max(0, center - tolerance)
    end = min(absolute_correlation.size, center + tolerance + 1)
    if start >= end:
        return max(0, min(center, absolute_correlation.size - 1)), 0.0
    index = start + int(np.argmax(absolute_correlation[start:end]))
    return index, float(absolute_correlation[index])


def find_common_start_and_slots(
    correlation: np.ndarray,
) -> Tuple[int, List[Tuple[int, float]], float]:
    absolute = np.abs(correlation)
    sigma = float(np.median(absolute) / 0.6744897501960817)
    if not math.isfinite(sigma) or sigma < 1e-6:
        sigma = max(1e-6, 1.0 / math.sqrt(float(SWEEP_SAMPLES)))

    max_origin = correlation.size - 1 - (SWEEP_COUNT - 1) * STEP_SAMPLES
    if max_origin < 0:
        minimum = (SWEEP_DURATION + (SWEEP_COUNT - 1) * SWEEP_STEP)
        raise ToolError(f"recording must contain at least {minimum:.1f}s for five sweeps")

    peaks = top_peaks(absolute, count=60, separation_samples=int(0.3 * SAMPLE_RATE))
    candidates = set()
    for peak in peaks:
        for slot in range(SWEEP_COUNT):
            origin = peak - slot * STEP_SAMPLES
            if 0 <= origin <= max_origin:
                candidates.add(origin)
    if not candidates:
        raise ToolError("could not locate a five-sweep candidate sequence")

    best_origin = 0
    best_score = -1.0
    for origin in candidates:
        z_values = []
        for slot in range(SWEEP_COUNT):
            _, peak_value = local_peak(
                absolute,
                origin + slot * STEP_SAMPLES,
                SEARCH_TOLERANCE_SAMPLES,
            )
            z_values.append(peak_value / sigma)
        score = sum(max(0.0, value - 2.0) for value in z_values)
        if score > best_score:
            best_score = score
            best_origin = origin

    coarse_slots = []
    for slot in range(SWEEP_COUNT):
        index, peak_value = local_peak(
            absolute,
            best_origin + slot * STEP_SAMPLES,
            SEARCH_TOLERANCE_SAMPLES,
        )
        coarse_slots.append((index, peak_value / sigma))

    good_offsets = [
        index - slot * STEP_SAMPLES
        for slot, (index, z_value) in enumerate(coarse_slots)
        if z_value >= MATCH_Z_FOR_REFINEMENT
    ]
    if good_offsets:
        origin = int(round(float(np.median(good_offsets))))
    else:
        origin = best_origin

    slots: List[Tuple[int, float]] = []
    for slot in range(SWEEP_COUNT):
        index, peak_value = local_peak(
            absolute,
            origin + slot * STEP_SAMPLES,
            SEARCH_TOLERANCE_SAMPLES,
        )
        slots.append((index, peak_value / sigma))
    return origin, slots, sigma


def compute_stft_power(samples: np.ndarray) -> Tuple[np.ndarray, np.ndarray]:
    if samples.size < STFT_SIZE:
        raise ToolError("recording is too short for STFT analysis")
    window = np.hanning(STFT_SIZE)
    frames = np.lib.stride_tricks.sliding_window_view(samples, STFT_SIZE)[::STFT_HOP]
    power = np.empty((frames.shape[0], STFT_SIZE // 2 + 1), dtype=np.float32)
    chunk_size = 256
    for start in range(0, frames.shape[0], chunk_size):
        end = min(start + chunk_size, frames.shape[0])
        spectrum = np.fft.rfft(frames[start:end] * window, axis=1)
        power[start:end] = (spectrum.real * spectrum.real + spectrum.imag * spectrum.imag).astype(
            np.float32
        )
    centers = (np.arange(frames.shape[0]) * STFT_HOP + STFT_SIZE / 2.0) / SAMPLE_RATE
    return power, centers


def sweep_band_snr(
    power: np.ndarray,
    centers: np.ndarray,
    noise_mask: np.ndarray,
    peak_sample: int,
) -> Tuple[float, List[float]]:
    frequencies = np.fft.rfftfreq(STFT_SIZE, 1.0 / SAMPLE_RATE)
    relative_time = centers - peak_sample / SAMPLE_RATE
    log_ratio = math.log(SWEEP_END_HZ / SWEEP_START_HZ)
    band_snrs: List[float] = []
    tiny = np.finfo(np.float64).tiny

    for band_index in range(SNR_BAND_EDGES.size - 1):
        low = float(SNR_BAND_EDGES[band_index])
        high = float(SNR_BAND_EDGES[band_index + 1])
        t_low = SWEEP_DURATION * math.log(low / SWEEP_START_HZ) / log_ratio
        t_high = SWEEP_DURATION * math.log(high / SWEEP_START_HZ) / log_ratio

        time_mask = (relative_time >= t_low) & (relative_time <= t_high)
        if not np.any(time_mask):
            closest = int(np.argmin(np.abs(relative_time - 0.5 * (t_low + t_high))))
            time_mask = np.zeros(centers.size, dtype=bool)
            time_mask[closest] = True

        if band_index == SNR_BAND_EDGES.size - 2:
            frequency_mask = (frequencies >= low) & (frequencies <= high)
        else:
            frequency_mask = (frequencies >= low) & (frequencies < high)

        signal_value = float(power[time_mask][:, frequency_mask].mean(dtype=np.float64))
        noise_value = float(power[noise_mask][:, frequency_mask].mean(dtype=np.float64))
        signal_value = max(signal_value, tiny)
        noise_value = max(noise_value, tiny)
        band_snrs.append(10.0 * math.log10(signal_value / noise_value))

    return float(np.median(band_snrs)), band_snrs


def analyze_file(
    path: Path,
    ffmpeg: str,
    reference: np.ndarray,
    snr_threshold_db: float,
) -> FileResult:
    samples = decode_wav(ffmpeg, path)
    correlation = normalized_correlation(samples, reference)
    origin, slots, _ = find_common_start_and_slots(correlation)

    power, centers = compute_stft_power(samples)
    in_sweep_window = np.zeros(centers.size, dtype=bool)
    for slot in range(SWEEP_COUNT):
        start_seconds = (origin + slot * STEP_SAMPLES) / SAMPLE_RATE
        in_sweep_window |= (centers >= start_seconds - NOISE_GUARD_SECONDS) & (
            centers <= start_seconds + SWEEP_DURATION + NOISE_GUARD_SECONDS
        )
    noise_mask = ~in_sweep_window
    if int(np.count_nonzero(noise_mask)) < 20:
        raise ToolError(f"not enough non-sweep audio to estimate noise in {path}")

    routes: List[RouteResult] = []
    for route, (peak_sample, match_z) in zip(ROUTE_LABELS, slots):
        snr_db, _ = sweep_band_snr(power, centers, noise_mask, peak_sample)
        routes.append(
            RouteResult(
                route=route,
                present=snr_db >= snr_threshold_db,
                snr_db=snr_db,
                match_z=match_z,
                peak_seconds=peak_sample / SAMPLE_RATE,
            )
        )

    return FileResult(
        path=path,
        mtime=path.stat().st_mtime,
        start_seconds=origin / SAMPLE_RATE,
        routes=routes,
    )


def format_mtime(timestamp: float) -> str:
    return dt.datetime.fromtimestamp(timestamp).astimezone().strftime("%Y-%m-%d %H:%M:%S")


def build_summary(results: Sequence[FileResult]) -> Dict[str, object]:
    missing_counts: Dict[str, int] = {}
    for result in results:
        for route in result.missing:
            missing_counts[route] = missing_counts.get(route, 0) + 1
    complete_count = sum(1 for result in results if result.complete)
    return {
        "files": len(results),
        "complete": complete_count,
        "with_missing": len(results) - complete_count,
        "missing_counts": {
            route: missing_counts[route] for route in ROUTE_LABELS if route in missing_counts
        },
    }


def print_human_report(
    results: Sequence[FileResult],
    ffmpeg: str,
    snr_threshold_db: float,
) -> None:
    print("HDMI 5.0 sweep check")
    print(
        f"Pattern: {SWEEP_COUNT} x {SWEEP_DURATION:.1f}s LOG sweeps, "
        f"{SWEEP_START_HZ:.0f}-{SWEEP_END_HZ:.0f} Hz, {SWEEP_STEP:.1f}s start spacing"
    )
    print(f"FFmpeg: {ffmpeg}")
    print(
        f"Decision: sweep-band SNR >= {snr_threshold_db:+.1f} dB "
        "(median across log-spaced bands vs non-sweep noise)"
    )
    print()

    for number, result in enumerate(results, start=1):
        missing_text = ",".join(result.missing) if result.missing else "none"
        status = "COMPLETE" if result.complete else "MISSING"
        print(
            f"[{number}] {result.path.name} ({format_mtime(result.mtime)}) "
            f"start={result.start_seconds:.3f}s status={status} missing={missing_text}"
        )
        route_text = " | ".join(
            f"{route.route} {'OK' if route.present else 'MISS'} {route.snr_db:+.1f}dB"
            for route in result.routes
        )
        print(f"    {route_text}")

    summary = build_summary(results)
    missing_counts = summary["missing_counts"]
    if isinstance(missing_counts, dict) and missing_counts:
        missing_summary = ", ".join(f"{route}={count}" for route, count in missing_counts.items())
    else:
        missing_summary = "none"
    print()
    print(
        f"Summary: {summary['files']} files | {summary['complete']} complete | "
        f"{summary['with_missing']} with missing routes | missing: {missing_summary}"
    )


def build_json_report(
    results: Sequence[FileResult],
    ffmpeg: str,
    snr_threshold_db: float,
) -> Dict[str, object]:
    return {
        "pattern": {
            "sweep_count": SWEEP_COUNT,
            "sweep_duration_seconds": SWEEP_DURATION,
            "start_hz": SWEEP_START_HZ,
            "end_hz": SWEEP_END_HZ,
            "start_spacing_seconds": SWEEP_STEP,
            "routes": list(ROUTE_LABELS),
        },
        "ffmpeg": ffmpeg,
        "snr_threshold_db": snr_threshold_db,
        "files": [
            {
                "path": str(result.path),
                "mtime": format_mtime(result.mtime),
                "start_seconds": round(result.start_seconds, 4),
                "complete": result.complete,
                "missing": result.missing,
                "routes": [
                    {
                        "route": route.route,
                        "present": route.present,
                        "snr_db": round(route.snr_db, 2),
                        "match_z": round(route.match_z, 2),
                        "peak_seconds": round(route.peak_seconds, 4),
                    }
                    for route in result.routes
                ],
            }
            for result in results
        ],
        "summary": build_summary(results),
    }


def parse_args(argv: Optional[Sequence[str]] = None) -> argparse.Namespace:
    parser = argparse.ArgumentParser(
        description=(
            "Detect five 40-12000 Hz, 5 s logarithmic sweeps spaced 6 s apart in HDMI "
            "5.0 WAV captures and report missing routes from sweep-band SNR."
        )
    )
    parser.add_argument("paths", nargs="*", help="WAV paths, directories, or glob patterns")
    parser.add_argument(
        "--latest", action="store_true",
        help="check only the newest WAV by modification time (default source on macOS: SoundMixer HDMI captures)",
    )
    parser.add_argument("--ffmpeg", help="ffmpeg executable path")
    parser.add_argument(
        "--snr-threshold-db",
        type=float,
        default=DEFAULT_SNR_THRESHOLD_DB,
        help=f"minimum sweep-band SNR for a present route (default: {DEFAULT_SNR_THRESHOLD_DB:.1f} dB)",
    )
    parser.add_argument("--json", action="store_true", help="emit JSON instead of text")
    parser.add_argument(
        "--keep-order",
        action="store_true",
        help="keep input order instead of sorting files by modification time",
    )
    parser.add_argument(
        "--fail-on-missing",
        action="store_true",
        help="exit with status 1 when any input has a missing route",
    )
    args = parser.parse_args(argv)
    if args.latest and args.keep_order:
        parser.error("--latest and --keep-order are mutually exclusive")
    if not args.paths:
        if not args.latest or sys.platform != "darwin":
            parser.error("provide WAV files or a directory, or use --latest on macOS")
        args.paths = [str(Path.home() / "Library/Application Support/com.tuningexpert.desktop/measurements/hdmi-50")]
    return args


def main(argv: Optional[Sequence[str]] = None) -> int:
    args = parse_args(argv)
    try:
        ffmpeg = find_ffmpeg(args.ffmpeg)
        paths = expand_inputs(args.paths, args.keep_order)
        if args.latest:
            paths = paths[-1:]
        reference = build_reference_sweep()
        results = [
            analyze_file(path, ffmpeg, reference, args.snr_threshold_db)
            for path in paths
        ]
    except ToolError as error:
        print(f"error: {error}", file=sys.stderr)
        return 2

    if args.json:
        print(json.dumps(build_json_report(results, ffmpeg, args.snr_threshold_db), indent=2))
    else:
        print_human_report(results, ffmpeg, args.snr_threshold_db)

    if args.fail_on_missing and any(not result.complete for result in results):
        return 1
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
