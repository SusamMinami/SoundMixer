#!/usr/bin/env bash
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "${SCRIPT_DIR}/.." && pwd)"
HELPER_RS="${SCRIPT_DIR}/test-macos-upmix-offline.rs"

find_tool() {
  local override="$1"
  local name="$2"
  shift 2
  if [[ -n "${override}" ]]; then
    printf '%s\n' "${override}"
    return 0
  fi
  if command -v "${name}" >/dev/null 2>&1; then
    command -v "${name}"
    return 0
  fi
  local candidate
  for candidate in "$@"; do
    if [[ -x "${candidate}" ]]; then
      printf '%s\n' "${candidate}"
      return 0
    fi
  done
  return 1
}

RUSTC="$(find_tool "${RUSTC:-}" rustc "${HOME}/.cargo/bin/rustc")" || {
  echo "error: rustc not found (set RUSTC or install Rust)" >&2
  exit 1
}
FFMPEG="$(find_tool "${FFMPEG:-}" ffmpeg /opt/homebrew/bin/ffmpeg /usr/local/bin/ffmpeg)" || {
  echo "error: ffmpeg not found (set FFMPEG)" >&2
  exit 1
}
PYTHON="$(find_tool "${PYTHON:-}" python3 /opt/homebrew/bin/python3 /usr/local/bin/python3)" || {
  echo "error: python3 not found (set PYTHON)" >&2
  exit 1
}

"${PYTHON}" -c 'import numpy' >/dev/null 2>&1 || {
  echo "error: ${PYTHON} does not have numpy installed" >&2
  exit 1
}

DEPS_DIR=""
DSP_RLIB=""
for candidate_dir in \
  "${REPO_ROOT}/src-tauri/target/debug/deps" \
  "${REPO_ROOT}/crates/dsp-core/target/debug/deps"; do
  if [[ -d "${candidate_dir}" ]]; then
    shopt -s nullglob
    rlibs=("${candidate_dir}"/libdsp_core-*.rlib)
    shopt -u nullglob
    if (( ${#rlibs[@]} > 0 )); then
      DEPS_DIR="${candidate_dir}"
      DSP_RLIB="$(ls -t "${rlibs[@]}" | head -n 1)"
      break
    fi
  fi
done

if [[ -z "${DSP_RLIB}" ]]; then
  echo "error: no prebuilt libdsp_core-*.rlib under src-tauri/target/debug/deps" >&2
  exit 1
fi

TMP_DIR="$(mktemp -d "${TMPDIR:-/tmp}/soundmixer-upmix-offline.XXXXXX")"
cleanup() {
  rm -rf "${TMP_DIR}"
}
trap cleanup EXIT

echo "rustc:  ${RUSTC}"
echo "dsp:    ${DSP_RLIB}"
echo "ffmpeg: ${FFMPEG}"
echo "python: ${PYTHON}"

"${RUSTC}" --edition=2021 -O "${HELPER_RS}" \
  -L "dependency=${DEPS_DIR}" \
  --extern "dsp_core=${DSP_RLIB}" \
  -o "${TMP_DIR}/upmix_offline_render"

echo "--- native StereoUpmixer (before AC-3) ---"
"${TMP_DIR}/upmix_offline_render" "${TMP_DIR}/native_5ch.f32"

echo "--- AC-3 encode/decode (5.0(side), 448 kbps) ---"
"${FFMPEG}" -hide_banner -loglevel error -y \
  -f f32le -ar 48000 -ac 5 -channel_layout '5.0(side)' \
  -i "${TMP_DIR}/native_5ch.f32" \
  -c:a ac3 -b:a 448k -ar 48000 -ac 5 -channel_layout '5.0(side)' \
  -map_metadata -1 -f ac3 "${TMP_DIR}/upmix.ac3"

"${FFMPEG}" -hide_banner -loglevel error -y \
  -i "${TMP_DIR}/upmix.ac3" -map 0:a:0 \
  -acodec pcm_f32le -ar 48000 -ac 5 -channel_layout '5.0(side)' \
  -f f32le "${TMP_DIR}/decoded_5ch.f32"

"${PYTHON}" - "${TMP_DIR}/native_5ch.f32" "${TMP_DIR}/decoded_5ch.f32" <<'PY'
import math
import sys

import numpy as np

SAMPLE_RATE = 48_000
SEGMENT_FRAMES = 48_000
SEGMENT_COUNT = 3
CHANNELS = ("FL", "FR", "FC", "SL", "SR")
SKIP_HEAD = 16_800  # 0.35 s: allow STFT steering to settle
SKIP_TAIL = 7_200   # 0.15 s: avoid segment boundary transients

native_raw = np.fromfile(sys.argv[1], dtype="<f4")
decoded_raw = np.fromfile(sys.argv[2], dtype="<f4")

if native_raw.size % 5 != 0:
    raise SystemExit(f"native PCM sample count {native_raw.size} is not divisible by 5")
if decoded_raw.size % 5 != 0:
    raise SystemExit(f"decoded PCM sample count {decoded_raw.size} is not divisible by 5")

native = native_raw.reshape(-1, 5).astype(np.float64)
decoded_all = decoded_raw.reshape(-1, 5).astype(np.float64)
expected_frames = SEGMENT_FRAMES * SEGMENT_COUNT

if native.shape[0] != expected_frames:
    raise SystemExit(f"native frame count {native.shape[0]} != {expected_frames}")
if decoded_all.shape[0] < expected_frames:
    raise SystemExit(
        f"decoded frame count {decoded_all.shape[0]} < expected {expected_frames}"
    )
if not np.isfinite(decoded_all).all():
    raise SystemExit("decoded PCM contains non-finite samples")
if np.max(np.abs(native)) > 1.0 or np.max(np.abs(decoded_all)) > 1.0:
    raise SystemExit("PCM peak exceeds full scale")

decoded = decoded_all[:expected_frames]

segments = (
    ("in-phase", "L=R 440 Hz", 440.0, 1_000.0),
    ("anti-phase", "L=440 Hz, R=-440 Hz", 440.0, 1_000.0),
    ("different", "L=440 Hz, R=1000 Hz", 440.0, 1_000.0),
)

window_size = SEGMENT_FRAMES - SKIP_HEAD - SKIP_TAIL
t = np.arange(window_size, dtype=np.float64) / SAMPLE_RATE
window = np.hanning(window_size)
window_norm = np.sum(window)


def dbfs(value):
    return 20.0 * math.log10(max(value, 1e-12))


def tone_amplitude(signal, frequency):
    analytic = np.exp(-2j * np.pi * frequency * t)
    return float(2.0 * abs(np.sum(signal * window * analytic)) / window_norm)


results = []
for segment_index, (key, label, left_freq, right_freq) in enumerate(segments):
    start = segment_index * SEGMENT_FRAMES + SKIP_HEAD
    stop = (segment_index + 1) * SEGMENT_FRAMES - SKIP_TAIL
    block = decoded[start:stop]
    native_block = native[start:stop]
    rms = np.sqrt(np.mean(block * block, axis=0))
    native_rms = np.sqrt(np.mean(native_block * native_block, axis=0))
    tones_left = [tone_amplitude(block[:, ch], left_freq) for ch in range(5)]
    tones_right = [tone_amplitude(block[:, ch], right_freq) for ch in range(5)]
    results.append(
        {
            "key": key,
            "label": label,
            "rms": rms,
            "native_rms": native_rms,
            "left_tone": tones_left,
            "right_tone": tones_right,
        }
    )
    print(f"\n[{segment_index + 1}/{SEGMENT_COUNT}] {key}: {label}")
    print("  native RMS dBFS : " + "  ".join(
        f"{name}={dbfs(native_rms[ch]):7.2f}" for ch, name in enumerate(CHANNELS)
    ))
    print("  decoded RMS dBFS: " + "  ".join(
        f"{name}={dbfs(rms[ch]):7.2f}" for ch, name in enumerate(CHANNELS)
    ))
    print(f"  decoded {left_freq:.0f}Hz tone: " + "  ".join(
        f"{name}={tones_left[ch]:.4f}" for ch, name in enumerate(CHANNELS)
    ))
    print(f"  decoded {right_freq:.0f}Hz tone: " + "  ".join(
        f"{name}={tones_right[ch]:.4f}" for ch, name in enumerate(CHANNELS)
    ))

checks = []


def check(name, condition, detail):
    checks.append((name, bool(condition), detail))


inphase, antiphase, different = results

# Segment 1: in-phase stereo should produce strong center and near-silent surrounds.
check(
    "in-phase FL/FR active and balanced",
    inphase["rms"][0] > 0.045
    and inphase["rms"][1] > 0.045
    and abs(dbfs(inphase["rms"][0]) - dbfs(inphase["rms"][1])) < 1.5,
    f"FL={dbfs(inphase['rms'][0]):.2f} dBFS, FR={dbfs(inphase['rms'][1]):.2f} dBFS",
)
check(
    "in-phase center extraction dominates",
    inphase["rms"][2] > 0.035
    and inphase["rms"][2] > 0.5 * max(inphase["rms"][0], inphase["rms"][1]),
    f"FC={inphase['rms'][2]:.4f} RMS ({dbfs(inphase['rms'][2]):.2f} dBFS)",
)
check(
    "in-phase surrounds stay quiet",
    inphase["rms"][3] < 0.004 and inphase["rms"][4] < 0.004,
    f"SL={dbfs(inphase['rms'][3]):.2f} dBFS, SR={dbfs(inphase['rms'][4]):.2f} dBFS",
)

# Segment 2: anti-phase stereo should produce strong surrounds and silent center.
check(
    "anti-phase FL/FR active and balanced",
    antiphase["rms"][0] > 0.05
    and antiphase["rms"][1] > 0.05
    and abs(dbfs(antiphase["rms"][0]) - dbfs(antiphase["rms"][1])) < 1.5,
    f"FL={dbfs(antiphase['rms'][0]):.2f} dBFS, FR={dbfs(antiphase['rms'][1]):.2f} dBFS",
)
check(
    "anti-phase center stays quiet",
    antiphase["rms"][2] < 0.003
    and antiphase["rms"][2] < 0.15 * min(antiphase["rms"][3], antiphase["rms"][4]),
    f"FC={dbfs(antiphase['rms'][2]):.2f} dBFS",
)
check(
    "anti-phase surrounds active and balanced",
    antiphase["rms"][3] > 0.015
    and antiphase["rms"][4] > 0.015
    and abs(dbfs(antiphase["rms"][3]) - dbfs(antiphase["rms"][4])) < 1.5,
    f"SL={dbfs(antiphase['rms'][3]):.2f} dBFS, SR={dbfs(antiphase['rms'][4]):.2f} dBFS",
)

# Segment 3: independent L/R tones should route separately to left/right paths.
check(
    "different FL/FR active",
    different["rms"][0] > 0.05 and different["rms"][1] > 0.05,
    f"FL={dbfs(different['rms'][0]):.2f} dBFS, FR={dbfs(different['rms'][1]):.2f} dBFS",
)
check(
    "different center stays quiet",
    different["rms"][2] < 0.003,
    f"FC={dbfs(different['rms'][2]):.2f} dBFS",
)
check(
    "different surrounds carry separated channels",
    different["left_tone"][3] > 0.015
    and different["right_tone"][4] > 0.015
    and different["left_tone"][4] < 0.006
    and different["right_tone"][3] < 0.006,
    (
        f"SL@440={different['left_tone'][3]:.4f}, SL@1000={different['right_tone'][3]:.4f}; "
        f"SR@1000={different['right_tone'][4]:.4f}, SR@440={different['left_tone'][4]:.4f}"
    ),
)
check(
    "different front channels keep left/right content",
    different["left_tone"][0] > 0.05
    and different["right_tone"][1] > 0.05
    and different["left_tone"][1] < 0.012
    and different["right_tone"][0] < 0.012,
    (
        f"FL@440={different['left_tone'][0]:.4f}, FL@1000={different['right_tone'][0]:.4f}; "
        f"FR@1000={different['right_tone'][1]:.4f}, FR@440={different['left_tone'][1]:.4f}"
    ),
)
check(
    "different center has no tone energy",
    different["left_tone"][2] < 0.004 and different["right_tone"][2] < 0.004,
    f"FC@440={different['left_tone'][2]:.4f}, FC@1000={different['right_tone'][2]:.4f}",
)

failed = [item for item in checks if not item[1]]
print("\n--- checks ---")
for name, ok, detail in checks:
    status = "PASS" if ok else "FAIL"
    print(f"[{status}] {name}: {detail}")

if failed:
    print(f"\nRESULT: FAILED ({len(failed)}/{len(checks)} checks failed)")
    raise SystemExit(1)
print(f"\nRESULT: PASS ({len(checks)}/{len(checks)} checks passed)")
PY
