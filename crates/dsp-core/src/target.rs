use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TargetCurve {
    Harman,
    Bk,
    Flat,
}

pub fn target_curve(
    curve: TargetCurve,
    frequencies: &[f32],
    bass_adjust_db: f32,
    treble_adjust_db: f32,
) -> Vec<f32> {
    let (base_bass, base_treble) = match curve {
        TargetCurve::Harman => (3.0, -2.0),
        TargetCurve::Bk => (1.5, -4.0),
        TargetCurve::Flat => (0.0, 0.0),
    };

    frequencies
        .iter()
        .map(|frequency| {
            let mut gain = 0.0;
            if *frequency <= 200.0 {
                let t = ((frequency.max(20.0).log10() - 20.0_f32.log10())
                    / (200.0_f32.log10() - 20.0_f32.log10()))
                .clamp(0.0, 1.0);
                gain += (base_bass + bass_adjust_db) * (1.0 - t.powf(1.5));
            }
            if *frequency >= 2000.0 {
                let t = ((frequency.min(20_000.0).log10() - 2000.0_f32.log10())
                    / (20_000.0_f32.log10() - 2000.0_f32.log10()))
                .clamp(0.0, 1.0);
                gain += (base_treble + treble_adjust_db) * t;
            }
            gain
        })
        .collect()
}
