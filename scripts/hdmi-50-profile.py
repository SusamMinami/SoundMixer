"""Generate an inactive five-channel PEQ preset from one verified hdmi-levels report."""
import argparse
import cmath
import json
import math
from pathlib import Path
import time
import uuid

ROUTES = [('FL','front-left','左前置'), ('FR','front-right','右前置'),
          ('C','center','中置'), ('SL','surround-left','左环绕'), ('SR','surround-right','右环绕')]


def response(f, peq):
    w = 2 * math.pi * peq['frequency_hz'] / 48000
    a = 10 ** (peq['gain_db'] / 40)
    alpha = math.sin(w) / (2 * peq['q'])
    z = cmath.exp(-2j * math.pi * f / 48000)
    base = 1 - 2 * math.cos(w) * z + z*z
    delta = alpha * (1 - z*z)
    return 20 * math.log10(abs((base + delta*a) / (base + delta/a)))


def generate(data, name, device):
    keys = [r[0] for r in ROUTES]
    levels = data['levels_300_3000']
    if not data['complete'] or data['routes'] != keys or min(levels['confidence_db'].values()) < 10:
        raise ValueError('需要同一次录音中五路完整且可信的扫频')
    fr = data['frequency_response']
    usable = [i for i, f in enumerate(fr['frequencies_hz'])
              if 60 <= f <= 10000 and all(fr['confidence_db'][k][i] >= 6 and
                  math.isfinite(fr['relative_db'][k][i]) for k in keys)]
    if len(usable) < 20:
        raise ValueError('可靠频段不足')
    freqs = [fr['frequencies_hz'][i] for i in usable]
    rows, filters, trims = [], [], []
    for ch, (key, ident, label) in enumerate(ROUTES):
        level = levels['relative_to_front_db'][key]
        # Conservative single-position trim, never boost quiet channels.
        trim = -min(3, max(0, round(level) if level >= 1 else 0))
        trims.append(trim)
        measured = [fr['relative_db'][key][i] + level for i in usable]
        # Only attenuate broad, well-resolved bass peaks, never fill nulls.
        peaks = [i for i in range(1,len(freqs)-1) if 85 <= freqs[i] <= 260
                 and freqs[i+1]/freqs[i-1] < 1.3
                 and min(measured[i-1:i+2]) - level >= 3
                 and measured[i] - level >= 8]
        band = []
        if peaks:
            i = max(peaks, key=lambda n: measured[n])
            band.append(dict(filter_type='peak', frequency_hz=freqs[i], gain_db=-3., q=3.))
        filters.append(band)
        predicted = [round(db + trim + sum(response(f,p) for p in band), 3)
                     for f, db in zip(freqs, measured)]
        rows.append(dict(id=ident, label=label, output_channel=ch, is_lfe=False,
                         measured_magnitude_db=measured, target_magnitude_db=[0.]*len(freqs),
                         predicted_magnitude_db=predicted, residual_db=None))
    def mean(field):
        return [round(sum(values)/5, 3) for values in zip(*(r[field] for r in rows))]
    mode = 'fixed-position'
    corr = dict(session_id=Path(data['file']).stem, listening_mode=mode,
                frequencies_hz=freqs, channel_results=rows, peq_channels=filters,
                preamp_db=0., fir_channels=[], noise_profile=None,
                level_trim_channels_db=trims, delay_channels_ms=[0.]*5, distance_compensation=None)
    for field in ('measured_magnitude_db','target_magnitude_db','predicted_magnitude_db'):
        corr[field] = mean(field)
    now = int(time.time())
    return dict(schema_version=1, id=str(uuid.uuid4()), name=name, created_at=now, updated_at=now,
                output_device_id=device, output_device_name=device, device_type='5.0',
                listening_mode=mode, upmix_config=None, user_eq=[], channel_names=keys, correction=corr)


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('report', type=Path)
    parser.add_argument('--device', required=True)
    parser.add_argument('--name', required=True)
    parser.add_argument('--directory', required=True, type=Path)
    args = parser.parse_args()
    profile = generate(json.loads(args.report.read_text()), args.name, args.device)
    target = args.directory / (profile['id'] + '.json')
    payload = json.dumps(profile, ensure_ascii=False, indent=2, allow_nan=False)
    with target.open('x', encoding='utf-8') as file:
        file.write(payload)
    print(target)
