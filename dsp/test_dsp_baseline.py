import numpy as np
from scipy import signal

from dsp.fir_mixed_phase import MixedPhaseCorrector
from dsp.measurement import MeasurementEngine


def _short_measurement_engine() -> MeasurementEngine:
    engine = MeasurementEngine(sample_rate=8000)
    engine.sweep_duration = 0.5
    engine.f0 = 30.0
    engine.f1 = 3000.0
    engine._generate_sweep()
    return engine


def test_analyze_recording_identity_path_is_flat():
    engine = _short_measurement_engine()
    silence = np.zeros(int(engine.sample_rate * 0.1))
    recorded = np.concatenate([silence, engine.get_sweep_signal(), silence])

    impulse_response, (freqs, magnitude_db) = engine.analyze_recording(recorded)

    passband = (freqs >= 60) & (freqs <= 2500)
    relative_db = magnitude_db[passband] - np.median(magnitude_db[passband])
    assert np.percentile(np.abs(relative_db), 95) < 1.5
    assert np.argmax(np.abs(impulse_response)) < int(0.02 * engine.sample_rate)


def test_design_correction_filter_supports_default_flat_target():
    sample_rate = 8000
    corrector = MixedPhaseCorrector(sample_rate)
    impulse_response = np.zeros(1024)
    impulse_response[0] = 1.0

    correction = corrector.design_correction_filter(
        impulse_response,
        filter_length_ms=64.0,
        pre_delay_ms=8.0,
    )

    assert len(correction.taps) == int(sample_rate * 0.064)
    assert np.all(np.isfinite(correction.taps))
    assert np.max(np.abs(correction.taps)) > 0.0


def test_design_allpass_zero_delay_preserves_unity_magnitude():
    sample_rate = 8000
    corrector = MixedPhaseCorrector(sample_rate)
    freqs = np.fft.rfftfreq(8192, 1 / sample_rate)
    group_delay_ms = np.zeros_like(freqs)

    taps = corrector._design_allpass_for_groupdelay(
        freqs,
        group_delay_ms,
        filter_length_ms=64.0,
        fs=sample_rate,
    )

    _, response = signal.freqz(taps, worN=4096, fs=sample_rate)
    passband = (_ >= 30) & (_ <= 3000)
    assert np.max(np.abs(20 * np.log10(np.abs(response[passband]) + 1e-12))) < 0.1


def test_group_delay_correction_uses_milliseconds_not_samples():
    sample_rate = 8000
    corrector = MixedPhaseCorrector(sample_rate)
    impulse_response = np.zeros(1024)
    impulse_response[0] = 0.7
    impulse_response[1] = 1.0 - 0.7**2
    for index in range(2, len(impulse_response)):
        impulse_response[index] = -0.7 * impulse_response[index - 1]

    target_freqs = np.array([0.0, sample_rate / 2])
    target_db = np.zeros_like(target_freqs)
    correction = corrector.design_correction_filter(
        impulse_response,
        target_magnitude_db=target_db,
        target_freqs=target_freqs,
        filter_length_ms=64.0,
        pre_delay_ms=8.0,
    )

    audible = np.fft.rfftfreq(8192, 1 / sample_rate) <= 3000
    assert np.max(np.abs(correction.group_delay_correction_ms[audible])) < 2.0


def test_mixed_phase_filter_reduces_magnitude_and_group_delay_error():
    sample_rate = 8000
    corrector = MixedPhaseCorrector(sample_rate)
    allpass_section = np.zeros(1024)
    coefficient = 0.82
    allpass_section[0] = coefficient
    allpass_section[1:] = (1 - coefficient**2) * (
        (-coefficient) ** np.arange(0, len(allpass_section) - 1)
    )
    allpass = np.array([1.0])
    for _ in range(8):
        allpass = signal.fftconvolve(allpass, allpass_section)[:4096]
    room_ir = signal.fftconvolve(np.array([1.0, -0.55]), allpass)[:4096]
    correction = corrector.design_correction_filter(
        room_ir,
        target_magnitude_db=np.array([0.0, 0.0]),
        target_freqs=np.array([0.0, sample_rate / 2]),
        filter_length_ms=150.0,
        pre_delay_ms=20.0,
    )
    corrected_ir = signal.fftconvolve(room_ir, correction.taps)

    frequency = np.fft.rfftfreq(16384, 1 / sample_rate)
    audible = (frequency >= 80) & (frequency <= 3000)
    original_response = np.fft.rfft(room_ir, 16384)
    corrected_response = np.fft.rfft(corrected_ir, 16384)

    original_magnitude_error = np.std(
        20 * np.log10(np.abs(original_response[audible]) + 1e-10)
    )
    corrected_magnitude_error = np.std(
        20 * np.log10(np.abs(corrected_response[audible]) + 1e-10)
    )
    original_group_delay = -np.gradient(
        np.unwrap(np.angle(original_response[audible])),
        2 * np.pi * frequency[audible],
    )
    corrected_group_delay = -np.gradient(
        np.unwrap(np.angle(corrected_response[audible])),
        2 * np.pi * frequency[audible],
    )

    assert corrected_magnitude_error < original_magnitude_error * 0.8
    assert np.std(corrected_group_delay) < np.std(original_group_delay) * 0.9
