// Ephemeral cuts for an uncorrected, six-channel HDMI upmix. No disk writes.
use crate::system_eq::EqProfile;
use serde::Deserialize;
use std::collections::BTreeMap;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Cut {
    #[serde(default)]
    trim_db: f32,
    #[serde(default)]
    peaks: Vec<Peak>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Peak {
    hz: f32,
    db: f32,
    q: f32,
}

pub(crate) type Cuts = BTreeMap<String, Cut>;

fn index(name: &str) -> Result<usize, String> {
    ["FL", "FR", "C", "LFE", "SL", "SR"]
        .iter()
        .position(|n| *n == name && name != "LFE")
        .ok_or_else(|| format!("未知或不支持的声道 {name}"))
}

pub(crate) fn validate(cuts: &Cuts) -> Result<(), String> {
    for (name, cut) in cuts {
        index(name)?;
        if !(-12.0..=0.0).contains(&cut.trim_db)
            || cut.peaks.len() > 4
            || cut.peaks.iter().any(|p| {
                !(-9.0..=0.0).contains(&p.db)
                    || !(30.0..=16000.0).contains(&p.hz)
                    || !(0.3..=10.0).contains(&p.q)
            })
        {
            return Err(format!("声道 {name} 的电平或滤波参数超出试听范围"));
        }
    }
    Ok(())
}

pub(crate) fn apply(profile: &mut EqProfile, cuts: &Cuts) -> Result<(), String> {
    validate(cuts)?;
    if profile.level_trim_channels_db.len() != 6 || profile.peq_channels.len() != 6 {
        return Err("试听需要六声道输出".into());
    }
    for (name, cut) in cuts {
        let i = index(name)?;
        profile.level_trim_channels_db[i] = cut.trim_db;
        profile.peq_channels[i] = cut
            .peaks
            .iter()
            .map(|p| dsp_core::BiquadFilter {
                filter_type: dsp_core::FilterType::Peak,
                frequency_hz: p.hz,
                gain_db: p.db,
                q: p.q,
            })
            .collect();
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn apply_current_audition_to_neutral_profile() {
        let mut profile = crate::neutral_upmix_profile(
            "test".into(),
            "test".into(),
            6,
            dsp_core::UpmixConfig::default(),
        );
        let cuts = serde_json::from_str(
            r#"{"C":{"trim_db":-3},"SR":{"peaks":[{"hz":135,"db":-3,"q":3}]}}"#,
        )
        .unwrap();
        apply(&mut profile, &cuts).unwrap();
        assert_eq!(profile.level_trim_channels_db, [0., 0., -3., 0., 0., 0.]);
        assert!(profile.peq_channels[..5].iter().all(Vec::is_empty));
        let peak = &profile.peq_channels[5][0];
        assert_eq!((peak.frequency_hz, peak.gain_db, peak.q), (135., -3., 3.));
    }
    #[test]
    fn safe_channels() {
        assert_eq!(index("C"), Ok(2));
        assert_eq!(index("SR"), Ok(5));
        for raw in [
            r#"{"C":{"trim_db":2}}"#,
            r#"{"LFE":{}}"#,
            r#"{"SR":{"peaks":[{"hz":135,"db":-3,"q":0}]}}"#,
        ] {
            assert!(validate(&serde_json::from_str(raw).unwrap()).is_err());
        }
    }
}
