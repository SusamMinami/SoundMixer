mod distance;
mod fir;
mod measurement;
mod peq;
mod hf_restore;
#[cfg(feature = "neural-hf")]
mod hf_neural;
mod target;
mod upmix;

pub use distance::{
    analyze_distance_recording, render_distance_test, DistanceAnalysis, DistanceChannelAnalysis,
    DistanceError, DistanceProbeEvent, DistanceTestPlan,
};
pub use fir::{
    design_mixed_phase_fir, fir_magnitude_response_db, fir_peak_gain_db, FirConfig, MixedPhaseFir,
};
pub use measurement::{
    analyze_moving_microphone, analyze_moving_microphone_with_noise, analyze_recording,
    analyze_recording_with_noise, generate_log_sweep, generate_pink_noise, MeasurementResult,
    SweepConfig, SAFE_MEASUREMENT_PEAK,
};
pub use peq::{
    calculate_preamp, design_parametric_eq, design_parametric_eq_in_band,
    peq_magnitude_response_db, BiquadFilter, FilterType,
};
pub use hf_restore::{HfRestoreConfig, HfRestoreDsp, HfRestoreStrength};
#[cfg(feature = "neural-hf")]
pub use hf_neural::{
    default_model_path, set_default_model_path, NeuralHfError, NeuralHfRestore, NeuralHfStream,
};
pub use target::{target_curve, TargetCurve};
pub use upmix::{upmix_stereo, StereoUpmixer, UpmixConfig, UpmixError, UpmixMode};
