# North-star HF baseline audit

Run on the Windows training machine from the SoundMixer repository:

    & D:\north-star-training\.venv\Scripts\python.exe scripts/hf-eval/audit.py --training-root D:\north-star-training --repo . --output D:\north-star-training\runs\audit-20261230\baseline-new.json --iters 20

Only reads local authorized training data metadata and checkpoints. The runtime checks are synthetic tones, impulse, silence and noise; no network or audio export. Use a new output path for each run.

## Baseline, 2026-12-30

- 118 FLAC files, 8.3426 hours, 117 manifest records under 65 source groups, one unmapped file. Reconstructed random split has shared sources in 11 of 12 validation groups; historical split not proven. OOD manifest contains 40 records but no local audio, 19 of 21 group IDs overlap training. No independent quality score is available.
- Release and static exports both use fixed stereo [2,1024] input/output; both match 27 large initializers against the public/adv_best checkpoints, zero against recon_best. Tensor matches do not prove complete export lineage.
- With 512-frame hop at 44.1 kHz, inference budget is 11.61 ms. Direct synthetic release ONNX p95: CPU 60.91 ms, DirectML session 1.93 ms. Static p95: CPU 56.97 ms, DirectML session 5.88 ms. This is not full DSP latency, no per-node provider proof, and 20 samples are not a long-duration stress test.
- Next gate: establish a legally usable independently sourced validation set, group by source/artist and deduplicate, freeze its manifest; evaluate release vs reconstruction vs adversarial candidates with real spectral metrics and blind listening where authorized, then benchmark the full Rust path under load. Do not overwrite production weights or train on the holdout.

## Source-disjoint split for future retraining

    & D:\north-star-training\.venv\Scripts\python.exe scripts/hf-eval/freeze_split.py --corpus D:\north-star-training\external\cc_corpus --output D:\north-star-training\runs\audit-20261230\source-split-new.json

Frozen result: 95 train / 11 validation / 11 test files, 53 / 6 / 6 source groups, 6.5118 / 0.8482 / 0.8159 hours; one unlicensed/unmapped-by-manifest file excluded. Exact file SHA de-dup and source-group isolation pass. Artist identity is unavailable and existing checkpoints may already have seen evaluation sources; this is a split for future retraining, NOT a genuinely independent blind set for the released model. No model weights changed.

## Historical validation comparison (2026-12-30)

    & D:\north-star-training\.venv\Scripts\python.exe scripts/hf-eval/compare_models.py --training-root D:\north-star-training --repo . --split D:\north-star-training\runs\audit-20261230\source-split-v1.json --output D:\north-star-training\runs\audit-20261230\compare-validation-new.json --clips 2 --frames 12288

22 excerpts from 11 validation files, 6 source groups equally weighted. Stereo 44.1 kHz approximate offline outer sqrt-Hann OLA; no real-time auto bypass, no audio output. Checkpoints loaded with weights_only; model weights and original data unchanged. This historical validation is not independent and the test partition remains untouched. DirectML for release, PyTorch CUDA for checkpoints.

Mean HF LSD (dB, smaller better):

| Input | dry | recon | adv | released |
| --- | ---: | ---: | ---: | ---: |
| Unmodified | 0.00 | 9.58 | 10.07 | 10.07 |
| Simulated 12 kHz lowpass | 17.40 | 15.79 | 14.83 | 14.83 |
| Simulated 16 kHz lowpass | 8.19 | 8.44 | 8.46 | 8.45 |

Adversarial training improves the severe 12 kHz degradation vs both dry and recon, but slight degradation/unaltered samples are not improved by forcing enhancement. Low-band error remains tiny. This is spectral error, not an audible preference score; unmodified local FLAC is not guaranteed pristine. Next: verify the Rust real-time source-quality gate and bypass against controlled conditions before changing architecture or retraining. Add truly independent authorized validation sources and compare codec degradation as well.

## Audio quality auto-bypass optimization

Old model-gain heuristic vs strict input-only cutoff candidate, 11 two-second validation excerpts (six groups). An activation is any observed active state, not necessarily audible improvement:

| Condition | legacy activated | strict candidate activated |
| --- | ---: | ---: |
| Unmodified | 5/11 | 1/11 |
| 12 kHz lowpass | 5/11 | 11/11 |
| 16 kHz lowpass | 2/11 | 1/11 |

The old gate depends on the model's predicted high-band gain; changing the old threshold alone does not improve discrimination. Input-only spectral edges at 8/10/12/13 kHz, drop >=12 dB, curvature >=6 dB, further-tail drop >=20 dB, pre-edge/mid >= -35 dB. Two consecutive deficit probes enable; four non-deficit/unknown probes bypass. Power combines separate stereo channels; no model call for dry-only probes. This is a conservative bandwidth-cutoff heuristic, not a universal lossless/lossy classifier. The validation data is historical, no independent test or listening claim.

Implemented in crates/dsp-core/src/hf_neural.rs; 32/32 native Rust library tests passed with neural-hf, including actual synthetic real-time activation/healthy bypass/latency and four new cutoff/anti-phase/unknown-state tests. No trained weights or release binaries replaced.

Reproduce historical baseline with:
    & D:\north-star-training\.venv\Scripts\python.exe scripts/hf-eval/audit_gate.py --training-root D:\north-star-training --repo . --split D:\north-star-training\runs\audit-20261230\source-split-v1.json --legacy-source D:\north-star-training\runs\audit-20261230\legacy-hf_neural.rs --output D:\north-star-training\runs\audit-20261230\gate-validation-new.json

Reproduce cutoff candidates with:
    & D:\north-star-training\.venv\Scripts\python.exe scripts/hf-eval/cutoff_probe.py --training-root D:\north-star-training --split D:\north-star-training\runs\audit-20261230\source-split-v1.json --output D:\north-star-training\runs\audit-20261230\cutoff-probe-new.json

## Realtime hot-path benchmark (Windows, 2026-12-30)

Run the ignored synthetic real-model test in the optimized profile:

    cargo test --offline --release --manifest-path crates/dsp-core/Cargo.toml --features neural-hf --lib benchmark_neural_window_hot_path -- --ignored --nocapture --test-threads=1

100 measured windows per rate after 12 warmups, one ORT intra-op thread, bundled
weights unchanged, deterministic synthetic stereo noise, no audio device, no
network or file output. Windows desktop had other workloads active. These are
observed wall-clock kernel timings, not measured CPU/GPU utilization or physical
output delay. Baseline measured the signal path at 35daee0 (same local benchmark);
optimized run additionally reports startup p90 including the periodic cutoff probe.

| Host rate | Before p50 (ms) | After p50 (ms) | Before p90 (ms) | After p90 (ms) | Calibrated fixed delay (ms) |
|---|---:|---:|---:|---:|---:|
| 44.1 kHz | 3.030 | 1.214 | 5.905 | 1.661 | 27.324 |
| 48 kHz | 3.243 | 1.305 | 3.706 | 1.883 | 28.312 |
| 96 kHz | 7.894 | 1.515 | 10.436 | 1.913 | 28.427 |
| 192 kHz | 19.623 | 2.721 | 23.713 | 6.679 | 29.005 |

Optimizations: bypass resampling at model rate; exact rational phase cache for
ordinary rates (bounded to 1024 phases; uncommon ratios use stack scratch);
evaluate stereo with shared coefficients; borrow the model input tensor instead
of cloning; reuse FFT and worker buffers; stop ONNX thread pool busy-spinning
between inference calls. Startup latency calibration now includes preparation,
inference, output resampling and periodic probe; unchanged model window and hop
preserve the timing/OLA contract. The 192 kHz upper-tail timing remains variable;
physical device and low-end hardware acceptance are still needed before a release.
The model session is still loaded at stream construction; this is not lazy GPU
allocation. Independent codec/audio validation remains a separate release gate.

Regression: 33 passed, no failures; manual benchmark intentionally ignored by the
ordinary suite and separately passed. Numerical comparison covers short-offset
direct sinc vs cached/uncached stereo at 32/44.1/48/88.2/96/192 kHz and 48,001 Hz,
including negative positions and phase invariance at a far-future frame offset.
The model's 1024-frame 44.1 kHz window accounts for about 23.2 ms; shortening it
would require separately validating a new model/overlap design, not just reducing
the scheduling budget.
