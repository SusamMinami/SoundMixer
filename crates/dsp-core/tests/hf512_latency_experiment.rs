//! Independent latency experiment only. No published model or production
//! stream is replaced. Identity inference is deliberately not HF repair.
//! Run: cargo test --offline --release --manifest-path crates/dsp-core/Cargo.toml
//!      --test hf512_latency_experiment -- --nocapture --test-threads=1

use dsp_core::{StereoUpmixer, UpmixConfig, UpmixMode};
use num_complex::Complex32;
use rustfft::{Fft, FftPlanner};
use std::{collections::VecDeque, sync::Arc, time::Instant};

const MODEL_RATE: u32 = 44_100;
const SHORT_FRAMES: usize = 512;
const DETECTOR_FRAMES: usize = 1024;
const KERNEL_HALF_WIDTH: f64 = 12.0;
const PROBE_EDGE_HZ: [f64; 4] = [8_000.0, 10_000.0, 12_000.0, 13_000.0];
const PROBE_BAND_HZ: f64 = 2_000.0;
const PROBE_MIN_PRE_MID_DB: f64 = -35.0;
const PROBE_MIN_EDGE_DROP_DB: f64 = 12.0;
const PROBE_MIN_CURVATURE_DB: f64 = 6.0;
const PROBE_MIN_TAIL_DROP_DB: f64 = 20.0;
const PROBE_INTERVAL_SECONDS: f64 = 0.0625;

fn window_len(frames: usize, rate: u32) -> usize {
    let n = ((frames as f64 * rate as f64 / MODEL_RATE as f64).round()) as usize;
    if n % 2 == 1 { n + 1 } else { n }
}

fn hann_sqrt(n: usize) -> Vec<f32> {
    (0..n).map(|i| (0.5 - 0.5 * (std::f64::consts::TAU * i as f64/n as f64).cos()).sqrt() as f32).collect()
}

#[derive(Clone, Copy)]
struct Geometry512 {
    rate: u32,
    window: usize,
    hop: usize,
    halo: usize,
    delay: usize,
}

impl Geometry512 {
    fn new(rate: u32, target_ms: f64) -> Self {
        let window=window_len(SHORT_FRAMES,rate);
        let ratio=MODEL_RATE as f64/rate as f64;
        let halo=if ratio>=1.0 { 2 } else { (KERNEL_HALF_WIDTH/ratio).ceil() as usize+2 };
        let delay=(target_ms/1000.0*rate as f64).ceil() as usize;
        assert!(delay>window+halo && delay as f64/(rate as f64)<0.020);
        Self { rate, window, hop:window/2, halo, delay }
    }
    fn ms(self, frames: usize) -> f64 {frames as f64/self.rate as f64*1000.0}
    fn budget(self) -> usize { self.delay-self.window-self.halo }
    // Sustained throughput and first-sample deadline both matter. Reserve
    // two ms of hop for scheduling, and one ms of deadline slack.
    fn provider_p99_target_ms(self) -> f64 {
        (self.ms(self.hop)-2.0).min(self.ms(self.budget())-1.0)
    }
    fn g_start(self, start:i64) -> i64{
        (start as f64 * MODEL_RATE as f64 / self.rate as f64).round() as i64
    }
}

// The windowed-sinc kernel is periodic at a rational sample-rate ratio.
// Compute each phase once for ordinary audio rates; exotic rates use bounded
// stack scratch rather than an unbounded table. Positions are integer/rational,
// not absolute f32 sample indices (which lose fractional phase over time).
const MAX_CACHED_PHASES: i64 = 1024; // includes the 640 phases at 192 kHz
const MAX_KERNEL_RADIUS: usize = 53; // ceil(12 * 192000 / 44100)
const MAX_KERNEL_TAPS: usize = 2 * MAX_KERNEL_RADIUS + 1;

struct StereoResampler {
    source_step: i64,
    phase_count: i64,
    cutoff: f32,
    radius: i64,
    table: Vec<f32>, // each row: taps in original order, then normalization
}

impl StereoResampler {
    fn new(source_rate: u32, destination_rate: u32, cutoff: f32) -> Self {
        let (mut a, mut b) = (source_rate as i64, destination_rate as i64);
        while b != 0 {
            (a, b) = (b, a % b);
        }
        let source_step = source_rate as i64 / a;
        let phase_count = destination_rate as i64 / a;
        let radius = (KERNEL_HALF_WIDTH / cutoff as f64).ceil() as i64;
        debug_assert!(radius as usize <= MAX_KERNEL_RADIUS);
        let mut this = Self { source_step, phase_count, cutoff, radius, table: Vec::new() };
        if phase_count <= MAX_CACHED_PHASES && source_step != phase_count {
            let stride = this.stride();
            this.table.reserve_exact(phase_count as usize * stride);
            let mut row = [0.0f32; MAX_KERNEL_TAPS + 1];
            for phase in 0..phase_count {
                this.build_row(phase, &mut row[..stride]);
                this.table.extend_from_slice(&row[..stride]);
            }
        }
        this
    }

    fn stride(&self) -> usize {
        (2 * self.radius + 2) as usize
    }

    fn build_row(&self, phase: i64, row: &mut [f32]) {
        let frac = phase as f64 / self.phase_count as f64;
        let centered = if phase * 2 >= self.phase_count { frac - 1.0 } else { frac };
        let mut norm = 0.0f32;
        for n in -self.radius..=self.radius {
            let distance = (n as f64 - centered) as f32;
            let normalized = distance * self.cutoff;
            let w = if normalized.abs() > KERNEL_HALF_WIDTH as f32 {
                0.0
            } else {
                let x = std::f64::consts::PI * normalized as f64;
                let sinc = if normalized.abs() < 1e-6 { 1.0 } else { x.sin() / x };
                let hann = 0.5 + 0.5 * (x / KERNEL_HALF_WIDTH).cos();
                (sinc * hann * self.cutoff as f64) as f32
            };
            row[(n + self.radius) as usize] = w;
            norm += w;
        }
        row[row.len() - 1] = norm;
    }

    fn sample(&self, index: i64, get: &impl Fn(i64) -> (f32, f32)) -> (f32, f32) {
        if self.source_step == self.phase_count {
            return get(index);
        }
        let product = index * self.source_step;
        let phase = product.rem_euclid(self.phase_count);
        let center = product.div_euclid(self.phase_count)
            + i64::from(phase * 2 >= self.phase_count);
        let stride = self.stride();
        let mut scratch = [0.0f32; MAX_KERNEL_TAPS + 1];
        let row = if self.table.is_empty() {
            self.build_row(phase, &mut scratch[..stride]);
            &scratch[..stride]
        } else {
            let start = phase as usize * stride;
            &self.table[start..start + stride]
        };
        let mut l = 0.0f32;
        let mut r = 0.0f32;
        let first = center - self.radius;
        for (offset, &weight) in row[..stride - 1].iter().enumerate() {
            if weight == 0.0 {
                continue;
            }
            let (sl, sr) = get(first + offset as i64);
            l += sl * weight;
            r += sr * weight;
        }
        let norm = row[stride - 1];
        if norm.abs() > 1e-9 { (l / norm, r / norm) } else { (0.0, 0.0) }
    }

    fn process(
        &self,
        start: i64,
        get: impl Fn(i64) -> (f32, f32),
        left: &mut [f32],
        right: &mut [f32],
    ) {
        debug_assert_eq!(left.len(), right.len());
        for (j, (l, r)) in left.iter_mut().zip(right).enumerate() {
            (*l, *r) = self.sample(start + j as i64, &get);
        }
    }
}

fn spectral_cutoff_deficit(power: &[f64]) -> Option<bool> {
    if power.len() != DETECTOR_FRAMES / 2 + 1
        || power.iter().any(|v| !v.is_finite() || *v < 0.0)
    {
        return None;
    }
    let bin_hz = MODEL_RATE as f64 / DETECTOR_FRAMES as f64;
    let mean = |lo: f64, hi: f64| {
        let mut sum = 0.0;
        let mut count = 0;
        for (i, &value) in power.iter().enumerate() {
            let hz = i as f64 * bin_hz;
            if hz >= lo && hz < hi {
                sum += value;
                count += 1;
            }
        }
        sum / (count.max(1) as f64)
    };
    let mid = mean(2_000.0, 8_000.0);
    if mid < 1e-9 {
        return None;
    }
    let floor = (mid * 1e-12).max(1e-12);
    let db = |x: f64, y: f64| 10.0 * (x.max(floor) / y.max(floor)).log10();
    for edge in PROBE_EDGE_HZ {
        let prev = mean(edge - 2.0 * PROBE_BAND_HZ, edge - PROBE_BAND_HZ);
        let pre = mean(edge - PROBE_BAND_HZ, edge);
        let post = mean(edge, edge + PROBE_BAND_HZ);
        let tail = mean(edge + PROBE_BAND_HZ, edge + 2.0 * PROBE_BAND_HZ);
        let drop = db(pre, post);
        if db(pre, mid) >= PROBE_MIN_PRE_MID_DB
            && drop >= PROBE_MIN_EDGE_DROP_DB
            && drop - db(prev, pre) >= PROBE_MIN_CURVATURE_DB
            && db(pre, tail) >= PROBE_MIN_TAIL_DROP_DB
        {
            return Some(true);
        }
    }
    Some(false)
}



/// 1024-point detector is a separate causal history, not a 1024-point
/// inference window. It never asks for samples at or beyond history_end.
/// Production parity of the detector is NOT established: this experiment
/// applies sqrt-Hann in the detector/model-rate domain after resampling.
struct HistoryDetector {
    fft: Arc<dyn Fft<f32>>,
    win: Vec<f32>,
    left: Vec<f32>,
    right: Vec<f32>,
    buf: Vec<Complex32>,
    scratch: Vec<Complex32>,
    power: Vec<f64>,
    next_probe: i64,
    attempts: usize,
    deficit_streak: usize,
    healthy_streak: usize,
    wants_wet: bool,
    first_enable_at: Option<usize>,
}
impl HistoryDetector {
    fn new(geo:Geometry512)->Self {
        let mut plan=FftPlanner::<f32>::new();
        let fft=plan.plan_fft_forward(DETECTOR_FRAMES);
        Self {
            win:hann_sqrt(DETECTOR_FRAMES), left:vec![0.0;DETECTOR_FRAMES],
            right:vec![0.0;DETECTOR_FRAMES], buf:vec![Complex32::default();DETECTOR_FRAMES],
            scratch:vec![Complex32::default();fft.get_inplace_scratch_len()],
            power:vec![0.0;DETECTOR_FRAMES/2+1], fft,
            next_probe:(window_len(DETECTOR_FRAMES,geo.rate)+2*geo.halo) as i64,
            attempts:0, deficit_streak:0, healthy_streak:0, wants_wet:false, first_enable_at:None,
        }
    }
    fn probe(&mut self,geo:Geometry512,history_end:i64,input:&[[f32;2]],resampler:&StereoResampler){
        if history_end<self.next_probe { return }
        self.next_probe=history_end+(PROBE_INTERVAL_SECONDS*geo.rate as f64).round() as i64;
        let g_end=((history_end-geo.halo as i64) as f64*MODEL_RATE as f64/geo.rate as f64).floor() as i64;
        let g_start=g_end-DETECTOR_FRAMES as i64;
        resampler.process(g_start, |i| {
            // Causality assertion: even if the callback supplied a larger
            // block than this detector's clock, no future samples are read.
            assert!(i<history_end);
            if i>=0 { let x=input[i as usize]; (x[0],x[1]) } else {(0.0,0.0)}
        },&mut self.left,&mut self.right);
        self.power.fill(0.0);
        for samples in [&self.left,&self.right] {
            for ((z,&x),&w) in self.buf.iter_mut().zip(samples.iter()).zip(&self.win) {
                *z=Complex32::new(x*w,0.0);
            }
            self.fft.process_with_scratch(&mut self.buf,&mut self.scratch);
            for (sum,z) in self.power.iter_mut().zip(&self.buf) {*sum+=0.5*z.norm_sqr() as f64;}
        }
        self.attempts+=1;
        if spectral_cutoff_deficit(&self.power)==Some(true) {
            self.deficit_streak=(self.deficit_streak+1).min(2);
            self.healthy_streak=0;
            if self.deficit_streak>=2 {
                self.wants_wet=true;
                self.first_enable_at.get_or_insert(history_end as usize);
            }
        } else {
            self.deficit_streak=0;
            self.healthy_streak=(self.healthy_streak+1).min(4);
            if self.healthy_streak>=4 {self.wants_wet=false;}
        }
    }
}

trait Model512Backend {
    fn infer(&mut self, input:&[f32;SHORT_FRAMES*2], output:&mut [f32;SHORT_FRAMES*2]);
}
struct IdentityBackend;
impl Model512Backend for IdentityBackend {
    fn infer(&mut self,input:&[f32;SHORT_FRAMES*2],output:&mut [f32;SHORT_FRAMES*2]){
        output.copy_from_slice(input);
    }
}
// No provider is instantiated in this experiment. A future CPU or DirectML
// backend must implement the exact same [2,512] fixed shape and satisfy both
// the hop deadline and the measured end-to-end budget; there is no provider-
// specific change in delay.

/// Finite, callback-clock streaming simulation. Input/output vectors are
/// retained for test inspection (NOT suitable as a production ring buffer).
/// push is simulated on the callback clock, run_available on worker clock,
/// pull uses precisely the fixed delayed index or the matching dry frame.
struct IdentityStream<B> {
    geo:Geometry512,
    backend:B,
    to_model:StereoResampler,
    to_host:StereoResampler,
    detector:HistoryDetector,
    analysis:Vec<f32>,
    model_in:[f32;SHORT_FRAMES*2],
    model_out:[f32;SHORT_FRAMES*2],
    host_l:Vec<f32>,
    host_r:Vec<f32>,
    input:Vec<[f32;2]>,
    ola:Vec<[f32;2]>,
    weights:Vec<f32>,
    s:i64,
    produced:usize,
    emitted:usize,
    force_wet:bool,
    fallback_frames:usize,
    wet_frames:usize,
    timings:Vec<f64>,
}
impl<B:Model512Backend> IdentityStream<B>{
    fn new(rate:u32,target_ms:f64,backend:B,force_wet:bool)->Self{
        let geo=Geometry512::new(rate,target_ms);
        let cutoff=(MODEL_RATE as f32/rate as f32).min(1.0);
        Self{
            geo,backend,to_model:StereoResampler::new(rate,MODEL_RATE,cutoff),
            to_host:StereoResampler::new(MODEL_RATE,rate,cutoff),
            detector:HistoryDetector::new(geo),analysis:hann_sqrt(geo.window),
            model_in:[0.0;SHORT_FRAMES*2],model_out:[0.0;SHORT_FRAMES*2],
            host_l:vec![0.0;geo.window],host_r:vec![0.0;geo.window],
            input:Vec::new(),ola:Vec::new(),weights:Vec::new(),s:0,produced:0,emitted:0,
            force_wet,fallback_frames:0,wet_frames:0,timings:Vec::new(),
        }
    }
    fn push(&mut self,input:&[[f32;2]]) {
        self.input.extend_from_slice(input);
        self.ola.resize(self.input.len(),[0.0;2]);
        self.weights.resize(self.input.len(),0.0);
    }
    fn run_available(&mut self) {
        loop {
            let start=(self.s-1)*self.geo.hop as i64;
            let target=self.s*self.geo.hop as i64;
            let need_end=start+self.geo.window as i64+self.geo.halo as i64;
            if self.input.len() < need_end as usize {break}
            let begin=Instant::now();
            self.detector.probe(self.geo,target,&self.input,&self.to_model);
            // Exercise the same analysis/resample/model/output/OLA path even
            // during dry periods to get an upper-bound no-weight workload.
            let g_start=self.geo.g_start(start);
            let (left,right)=self.model_in.split_at_mut(SHORT_FRAMES);
            let analysis=&self.analysis;
            let window=self.geo.window as i64;
            self.to_model.process(g_start,|i|{
                assert!(i<need_end);
                let j=i-start;
                if j<0||j>=window||i<0 {return(0.0,0.0)}
                let a=analysis[j as usize];
                let x=self.input[i as usize];
                (x[0]*a,x[1]*a)
            },left,right);
            self.backend.infer(&self.model_in,&mut self.model_out);
            let model_out=&self.model_out;
            self.to_host.process(start,|g|{
                let j=(g-g_start).clamp(0,(SHORT_FRAMES-1) as i64) as usize;
                (model_out[j],model_out[SHORT_FRAMES+j])
            },&mut self.host_l,&mut self.host_r);
            for j in 0..self.geo.window {
                let i=start+j as i64;
                if i>=0 {
                    let i=i as usize;
                    let a=self.analysis[j];
                    self.ola[i][0]+=self.host_l[j]*a;
                    self.ola[i][1]+=self.host_r[j]*a;
                    self.weights[i]+=a*a;
                }
            }
            if target>0 {
                let first=target as usize-self.geo.hop;
                // Earliest output index of this hop is still in the future
                // under the fixed-delay policy, before CPU/GPU compute time.
                assert_eq!(first+self.geo.delay - need_end as usize,self.geo.budget());
            }
            self.produced=target as usize;
            self.s+=1;
            self.timings.push(begin.elapsed().as_secs_f64()*1e3);
        }
    }
    fn pull(&mut self,n:usize)->Vec<[f32;2]> {
        let mut out=Vec::with_capacity(n);
        for k in self.emitted..self.emitted+n {
            if k<self.geo.delay {
                out.push([0.0;2]); continue;
            }
            let i=k-self.geo.delay;
            let dry=self.input.get(i).copied().unwrap_or([0.0;2]);
            if (self.force_wet||self.detector.wants_wet)&&i<self.produced&&self.weights[i]>1e-6 {
                self.wet_frames+=1;
                out.push([self.ola[i][0]/self.weights[i],self.ola[i][1]/self.weights[i]]);
            } else {
                if self.force_wet && i>=self.produced {self.fallback_frames+=1;}
                out.push(dry);
            }
        }
        self.emitted+=n;
        out
    }
    fn process(&mut self,input:&[[f32;2]],chunk:usize)->Vec<[f32;2]> {
        let mut output=Vec::with_capacity(input.len());
        for block in input.chunks(chunk) {
            self.push(block);
            self.run_available();
            output.extend(self.pull(block.len()));
        }
        output
    }
}

fn peak(signal:&[[f32;2]],ch:usize)->usize {
    signal.iter().enumerate().max_by(|(_,a),(_,b)|a[ch].abs().total_cmp(&b[ch].abs())).unwrap().0
}

fn noise(frames:usize,mut seed:u32)->Vec<[f32;2]> {
    fn next(seed:&mut u32)->f32 {
        *seed^=*seed<<13; *seed^=*seed>>17; *seed^=*seed<<5;
        (*seed as f32/u32::MAX as f32)*2.0-1.0
    }
    (0..frames).map(|_|[next(&mut seed),next(&mut seed)]).collect()
}

fn bandlimited_noise(frames:usize,rate:u32)->Vec<[f32;2]> {
    let raw=noise(frames,0x4fcab753);
    let half=(48.0*rate as f64/48_000.0).ceil() as i64;
    let cutoff=10_000.0/rate as f64;
    let taps:Vec<f32>=(-half..=half).map(|k|{
        let d=k as f64;
        let x=2.0*std::f64::consts::PI*cutoff*d;
        let sinc=if k==0{1.0}else{x.sin()/x};
        (2.0*cutoff*sinc*(0.5+0.5*(std::f64::consts::PI*d/half as f64).cos()))as f32
    }).collect();
    let mut out=vec![[0.0;2];frames];
    for n in 0..frames {
        for (j,&w) in taps.iter().enumerate() {
            let i=(n as i64+j as i64-half).rem_euclid(frames as i64) as usize;
            out[n][0]+=raw[i][0]*w; out[n][1]+=raw[i][1]*w;
        }
    }
    out
}

fn p99_ms(values:&mut [f64])->f64 {
    values.sort_by(|a,b|a.total_cmp(b));
    values[(values.len()-1)*99/100]
}

#[test]
fn hf512_identity_delay_and_impulse_alignment_all_standard_rates() {
    for target_ms in [18.0,14.0] {
        for rate in [44_100,48_000,96_000,192_000] {
            let mut stream=IdentityStream::new(rate,target_ms,IdentityBackend,true);
            let geo=stream.geo;
            let mut input=vec![[0.0;2];rate as usize/4];
            let a=rate as usize/24;
            let b=rate as usize/12+7;
            input[a][0]=1.0; input[b][1]=-0.8;
            let output=stream.process(&input,128);
            assert!(output[..geo.delay].iter().all(|x|*x==[0.0;2]));
            assert!(stream.wet_frames>1000);
            assert_eq!(stream.fallback_frames,0);
            assert!(peak(&output,0).abs_diff(a+geo.delay)<=1,"left peak rate={rate}");
            assert!(peak(&output,1).abs_diff(b+geo.delay)<=1,"right peak rate={rate}");
            if rate==MODEL_RATE {
                assert!((output[a+geo.delay][0]-1.0).abs()<1e-5);
                assert!((output[b+geo.delay][1]+0.8).abs()<1e-5);
            }
            let cpu_p99=p99_ms(&mut stream.timings);
            println!("HF512 rate={rate} target_ms={target_ms} window={} hop={} halo={} delay={} window_ms={:.3} hop_ms={:.3} halo_ms={:.3} budget_ms={:.3} delay_ms={:.3} backend_p99_target_ms={:.3} no_weight_p99_ms={:.3} wet_frames={} fallback_frames={} peak_error_l={} peak_error_r={}",
                geo.window,geo.hop,geo.halo,geo.delay,geo.ms(geo.window),geo.ms(geo.hop),
                geo.ms(geo.halo),geo.ms(geo.budget()),geo.ms(geo.delay),geo.provider_p99_target_ms(),
                cpu_p99,stream.wet_frames,stream.fallback_frames,
                peak(&output,0) as i64-(a+geo.delay)as i64,peak(&output,1)as i64-(b+geo.delay)as i64);
        }
    }
}

#[test]
fn independent_causal_detector_does_not_expand_delay_and_missed_work_is_aligned_dry() {
    for rate in [44_100,48_000,96_000,192_000] {
        let mut stream=IdentityStream::new(rate,18.0,IdentityBackend,false);
        let geo=stream.geo;
        let healthy=noise(rate as usize/2,0x12345);
        stream.process(&healthy,128);
        assert!(stream.detector.attempts>2 && !stream.detector.wants_wet);
        assert_eq!(stream.wet_frames,0);
        let limited=bandlimited_noise(rate as usize/2,rate);
        stream.process(&limited,128);
        assert!(stream.detector.wants_wet,"detector didn't trigger at {rate}");
        let activation=geo.ms(stream.detector.first_enable_at.unwrap()-healthy.len());
        let wet=stream.wet_frames;
        stream.process(&vec![[0.0;2];rate as usize/2],128);
        assert!(!stream.detector.wants_wet && stream.wet_frames>=wet);
        assert_eq!(stream.geo.delay,geo.delay);
        println!("HF512 detector rate={rate} frames={} first_activation_after_source_change_ms={activation:.3} delay_ms={:.3}",DETECTOR_FRAMES,geo.ms(geo.delay));

        let mut stalled=IdentityStream::new(rate,18.0,IdentityBackend,true);
        let input=noise(rate as usize/5,0x99);
        let mut output=Vec::new();
        // Don't run the DSP worker at all. The delayed dry fallback is exact,
        // not silence or the undelayed callback input.
        for block in input.chunks(128) {
            stalled.push(block);
            output.extend(stalled.pull(block.len()));
        }
        assert_eq!(&output[geo.delay..],&input[..input.len()-geo.delay]);
        assert_eq!(stalled.wet_frames,0);
        assert_eq!(stalled.fallback_frames,input.len()-geo.delay);
        // Resume worker and retain the exact same output timeline at 44.1k.
        let extra=noise(rate as usize/20,0x11);
        stalled.push(&extra);
        stalled.run_available();
        assert_eq!(stalled.pull(extra.len()).len(),extra.len());
        assert_eq!(stalled.geo.delay,geo.delay);
    }
}

#[test]
fn combined_hf512_and_existing_stereo_upmixer_queue_latency() {
    for rate in [44_100,48_000] {
        for fft in [256,512,2048] {
            for hf_ms in [14.0,18.0] {
                let mut stream=IdentityStream::new(rate,hf_ms,IdentityBackend,true);
                let geo=stream.geo;
                let mut config=UpmixConfig::preset(UpmixMode::Music,rate);
                config.fft_size=fft;
                config.hf_restore_enabled=false;
                let mut up=StereoUpmixer::new(config).unwrap();
                let mut queue=VecDeque::from(vec![0.0f32;fft*6]);
                let mut input=vec![[0.0;2];rate as usize/4];
                let impulse=rate as usize/20;
                input[impulse]=[0.5,0.5];
                let hf=stream.process(&input,128);
                let mut rendered=Vec::new();
                let mut scratch=Vec::new();
                let mut times=Vec::new();
                for block in hf.chunks(128) {
                    scratch.clear();
                    for x in block {scratch.extend_from_slice(x);}
                    let begin=Instant::now();
                    let result=up.process_interleaved(&scratch).unwrap();
                    times.push(begin.elapsed().as_secs_f64()*1000.0);
                    queue.extend(result);
                    for _ in 0..block.len()*6 {rendered.push(queue.pop_front().unwrap_or(0.0));}
                }
                let peak=rendered.chunks_exact(6).enumerate()
                    .max_by(|(_,a),(_,b)|a[2].abs().total_cmp(&b[2].abs())).unwrap().0;
                let expected=impulse+geo.delay+fft;
                assert!(peak.abs_diff(expected)<=2,"combined rate={rate}, fft={fft}, peak={peak}, expected={expected}");
                let delay=geo.ms(geo.delay+fft);
                assert_eq!(delay<20.0,fft==256&&hf_ms==14.0);
                println!("HF512 combined rate={rate} hf_delay_ms={:.3} upmix_fft={fft} upmixer_reported_latency_samples={} vst_queue_samples={fft} total_ms={delay:.3} center_peak_error={} upmix_no_device_p99_ms={:.3} fft_bin_hz={:.2}",
                   geo.ms(geo.delay),up.latency_samples(),peak as i64-expected as i64,p99_ms(&mut times),rate as f64/fft as f64);
            }
        }
    }
}
