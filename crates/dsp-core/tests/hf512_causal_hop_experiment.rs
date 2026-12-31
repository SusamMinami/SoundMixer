//! Causal [1,2,512] -> [1,2,256] residual-processing feasibility experiment.
//! No trained weights or provider; stand-in residual is only a diagnostic
//! impulse path. Production source and published model remain unchanged.
//! cargo test --offline --release --manifest-path crates/dsp-core/Cargo.toml
//!     --test hf512_causal_hop_experiment -- --nocapture --test-threads=1

use dsp_core::{StereoUpmixer, UpmixConfig, UpmixMode};
use std::{collections::VecDeque,time::Instant};
const MODEL_RATE:u32=44_100;
const HOP:usize=256;
const CONTEXT:usize=512;
const GUARD_TAPS:usize=63;
const GUARD_DELAY:i64=31;
const KERNEL_HALF_WIDTH:f64=12.0;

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



#[derive(Clone,Copy)]
struct CausalGeometry{
    rate:u32,
    delay:usize,
    input_halo:usize,
    output_radius:usize,
}
impl CausalGeometry{
    fn new(rate:u32,target_ms:f64)->Self{
        let ratio=MODEL_RATE as f64/rate as f64;
        let input_halo=if ratio>=1.0{2}else{(KERNEL_HALF_WIDTH/ratio).ceil() as usize+2};
        // The reconstruction kernel radius is 12 model samples when
        // upsampling. Exactly equal rates bypass it.
        let output_radius=if rate==MODEL_RATE{0}else{12};
        let delay=(target_ms*rate as f64/1000.0).ceil() as usize;
        Self{rate,delay,input_halo,output_radius}
    }
    fn ms(self,n:usize)->f64{n as f64/self.rate as f64*1000.0}
    fn host_ratio(self)->f64{self.rate as f64/MODEL_RATE as f64}
    fn hop_max(self)->usize{(HOP as f64*self.host_ratio()).ceil() as usize}
    fn future_model(self)->usize{GUARD_DELAY as usize+self.output_radius+2}
    fn future_host(self)->usize{(self.future_model() as f64*self.host_ratio()).ceil() as usize+2}
    fn conservative_geometry(self)->usize{self.hop_max()+self.input_halo+self.future_host()}
    fn budget(self)->usize{self.delay-self.conservative_geometry()}
    fn p99_target_ms(self)->f64{(self.ms(self.hop_max())-2.0).min(self.ms(self.budget())-1.0)}
    fn need_end(self,model_end:i64)->usize{
        (model_end as f64*self.host_ratio()).ceil() as usize+self.input_halo
    }
    fn publish_to(self,model_end:i64)->usize{
        (((model_end-self.future_model() as i64).max(0)) as f64*self.host_ratio()).floor() as usize
    }
}

fn highpass_taps()->[f32;GUARD_TAPS] {
    // Symmetric 63-tap FIR guard, implemented causally. Align its 31-sample
    // group delay before adding the residual to the unchanged dry path.
    let fc=10_000.0/MODEL_RATE as f64;
    let mut low=[0.0f64;GUARD_TAPS];
    for (j,w) in low.iter_mut().enumerate(){
        let n=j as f64-GUARD_DELAY as f64;
        let x=2.0*std::f64::consts::PI*fc*n;
        let sinc=if n==0.0{1.0}else{x.sin()/x};
        let hann=0.5+0.5*(std::f64::consts::PI*n/GUARD_DELAY as f64).cos();
        *w=2.0*fc*sinc*hann;
    }
    let sum=low.iter().sum::<f64>();
    std::array::from_fn(|j|(if j==GUARD_DELAY as usize{1.0}else{0.0}-low[j]/sum)as f32)
}

trait CausalResidualBackend{
    fn residual(&mut self,input:&[f32;CONTEXT*2],out:&mut [[f32;2];HOP]);
    /// The actual experimental ONNX contains the guard; our stand-in does
    /// not. Never run the same FIR twice.
    fn output_already_guarded(&self)->bool{false}
}
struct ProbeResidual;
impl CausalResidualBackend for ProbeResidual{
    fn residual(&mut self,input:&[f32;CONTEXT*2],out:&mut [[f32;2];HOP]){
        for j in 0..HOP{
            // The newest 256 samples only. This is NOT a repair network,
            // and it has no learnable or audible-quality claim.
            out[j]=[0.25*input[HOP+j],0.25*input[CONTEXT+HOP+j]];
        }
    }
}
struct ZeroResidual;
impl CausalResidualBackend for ZeroResidual{
    fn residual(&mut self,_:&[f32;CONTEXT*2],out:&mut [[f32;2];HOP]){out.fill([0.0;2]);}
}

/// Finite synthetic stream with explicit absolute model sample clock.
/// At a noninteger rate ratio the host hop alternates in size; there is
/// no accumulated drift from rounding every hop independently.
struct CausalStream<B>{
    geo:CausalGeometry,
    backend:B,
    down:StereoResampler,up:StereoResampler,
    taps:[f32;GUARD_TAPS],
    input:Vec<[f32;2]>,
    raw:Vec<[f32;2]>,
    guarded:Vec<[f32;2]>,
    host_residual:Vec<[f32;2]>,
    model_in:[f32;2*CONTEXT],
    output_hop:[[f32;2];HOP],
    emitted:usize,
    model_end:i64,
    produced:usize,
    fallback:usize,
    min_slack:usize,
    timings:Vec<f64>,
}
impl<B:CausalResidualBackend>CausalStream<B>{
    fn new(rate:u32,target_ms:f64,backend:B)->Self{
        let geo=CausalGeometry::new(rate,target_ms);
        assert!(geo.delay>geo.conservative_geometry());
        let fc=(MODEL_RATE as f32/rate as f32).min(1.0);
        Self{geo,backend,down:StereoResampler::new(rate,MODEL_RATE,fc),
            up:StereoResampler::new(MODEL_RATE,rate,(rate as f32/MODEL_RATE as f32).min(1.0)),taps:highpass_taps(),
            input:Vec::new(),raw:Vec::new(),guarded:Vec::new(),host_residual:Vec::new(),
            model_in:[0.0;2*CONTEXT],output_hop:[[0.0;2];HOP],
            emitted:0,model_end:HOP as i64,produced:0,fallback:0,min_slack:usize::MAX,timings:Vec::new()}
    }
    fn push(&mut self,input:&[[f32;2]]){self.input.extend_from_slice(input);}
    fn run_available(&mut self){
        loop{
            let need=self.geo.need_end(self.model_end);
            if self.input.len()<need{break;}
            let start=Instant::now();
            let g_start=self.model_end-CONTEXT as i64;
            let (l,r)=self.model_in.split_at_mut(CONTEXT);
            self.down.process(g_start,|i|{
                assert!(i<need as i64);
                if i>=0{let x=self.input[i as usize];(x[0],x[1])}else{(0.0,0.0)}
            },l,r);
            self.backend.residual(&self.model_in,&mut self.output_hop);
            // Causal FIR has only present/past raw residual samples. Keep its
            // history across hop boundaries to avoid seams.
            for &x in &self.output_hop{
                let g=self.raw.len();
                self.raw.push(x);
                let mut y=[0.0;2];
                if self.backend.output_already_guarded() {y=x;}
                else{
                    for (j,&w) in self.taps.iter().enumerate(){
                        if g>=j{let s=self.raw[g-j];y[0]+=s[0]*w;y[1]+=s[1]*w;}
                    }
                }
                self.guarded.push(y);
            }
            assert_eq!(self.guarded.len(),self.model_end as usize);
            let publish=self.geo.publish_to(self.model_end);
            self.min_slack=self.min_slack.min((self.produced+self.geo.delay).checked_sub(need).unwrap());
            for h in self.produced..publish{
                let y=self.up.sample(h as i64,&|g|{
                    // Remove the linear-phase guard's delay from the
                    // residual timeline before adding delayed dry audio.
                    let i=g+GUARD_DELAY;
                    assert!(i<self.guarded.len() as i64);
                    if i>=0{let x=self.guarded[i as usize];(x[0],x[1])}else{(0.0,0.0)}
                });
                self.host_residual.push([y.0,y.1]);
            }
            self.produced=publish;
            self.model_end+=HOP as i64;
            self.timings.push(start.elapsed().as_secs_f64()*1000.0);
        }
    }
    fn pull(&mut self,n:usize)->Vec<[f32;2]>{
        let mut out=Vec::with_capacity(n);
        for i in self.emitted..self.emitted+n{
            if i<self.geo.delay{out.push([0.0;2]);continue;}
            let j=i-self.geo.delay;
            let dry=self.input.get(j).copied().unwrap_or([0.0;2]);
            if let Some(y)=self.host_residual.get(j){out.push([dry[0]+y[0],dry[1]+y[1]]);}
            else{self.fallback+=1;out.push(dry);}
        }
        self.emitted+=n;
        out
    }
    fn process(&mut self,input:&[[f32;2]],chunk:usize)->Vec<[f32;2]>{
        let mut output=Vec::new();
        for block in input.chunks(chunk){
            self.push(block);self.run_available();output.extend(self.pull(block.len()));
        }
        output
    }
}
fn p99(values:&mut[f64])->f64{
    values.sort_by(|a,b|a.total_cmp(b));
    values[(values.len()-1)*99/100]
}
fn max_peak(signal:&[[f32;2]],ch:usize)->usize{
    signal.iter().enumerate().max_by(|(_,a),(_,b)|a[ch].abs().total_cmp(&b[ch].abs())).unwrap().0
}

#[test]
fn causal_hop_residual_guard_alignment_all_rates_and_fixed_dry() {
    for rate in [44_100,48_000,96_000,192_000]{
        for target in [12.0,8.3]{
            let mut stream=CausalStream::new(rate,target,ProbeResidual);
            let geo=stream.geo;
            let mut input=vec![[0.0;2];rate as usize/3];
            let left=rate as usize/30+3;
            let right=rate as usize/12+11;
            input[left][0]=1.0;input[right][1]=-0.8;
            let out=stream.process(&input,128);
            let mut isolated=out.clone();
            for i in geo.delay..isolated.len(){
                isolated[i][0]-=input[i-geo.delay][0];
                isolated[i][1]-=input[i-geo.delay][1];
            }
            assert_eq!(stream.fallback,0);
            assert!(out[..geo.delay].iter().all(|x|*x==[0.0;2]));
            assert!(max_peak(&isolated,0).abs_diff(left+geo.delay)<=1);
            assert!(max_peak(&isolated,1).abs_diff(right+geo.delay)<=1);
            assert_eq!(max_peak(&out,0),left+geo.delay);
            assert_eq!(max_peak(&out,1),right+geo.delay);
            let mut dry=CausalStream::new(rate,target,ZeroResidual);
            let dry_out=dry.process(&input,128);
            assert_eq!(&dry_out[geo.delay..],&input[..input.len()-geo.delay]);
            assert_eq!(dry.fallback,0);
            println!("HF_CAUSAL rate={rate} delay_ms={:.3} hop_max_ms={:.3} input_halo_ms={:.3} guard_plus_output_halo_ms={:.3} conservative_budget_ms={:.3} min_simulated_slack_ms={:.3} p99_full_path_target_ms={:.3} no_weights_p99_ms={:.3} residual_peak_error_l={} residual_peak_error_r={} fallback_frames={}",
                geo.ms(geo.delay),geo.ms(geo.hop_max()),geo.ms(geo.input_halo),geo.ms(geo.future_host()),
                geo.ms(geo.budget()),geo.ms(stream.min_slack),geo.p99_target_ms(),p99(&mut stream.timings),
                max_peak(&isolated,0)as i64-(left+geo.delay)as i64,max_peak(&isolated,1)as i64-(right+geo.delay)as i64,stream.fallback);
        }
    }
}
#[test]
fn causal_combined_upmix_queue_256_or_512() {
    for rate in [44_100,48_000]{
        for (target,fft) in [(12.0,256),(12.0,512),(8.3,512),(12.0,2048)]{
            let mut stream=CausalStream::new(rate,target,ZeroResidual);
            let geo=stream.geo;
            let mut inp=vec![[0.0;2];rate as usize/4];
            let impulse=rate as usize/20;
            inp[impulse]=[0.5,0.5];
            let hf=stream.process(&inp,128);
            let mut cfg=UpmixConfig::preset(UpmixMode::Music,rate);
            cfg.fft_size=fft;
            let mut up=StereoUpmixer::new(cfg).unwrap();
            let mut queue=VecDeque::from(vec![0.0;fft*6]);
            let mut out=Vec::new();
            for block in hf.chunks(128){
                let interleaved:Vec<f32>=block.iter().flatten().copied().collect();
                queue.extend(up.process_interleaved(&interleaved).unwrap());
                for _ in 0..block.len()*6{out.push(queue.pop_front().unwrap_or(0.0));}
            }
            let peak=out.chunks_exact(6).enumerate().max_by(|(_,a),(_,b)|a[2].abs().total_cmp(&b[2].abs())).unwrap().0;
            assert!(peak.abs_diff(impulse+geo.delay+fft)<=2);
            let combined=geo.ms(geo.delay+fft);
            assert_eq!(combined<20.0,fft==256||target==8.3);
            println!("HF_CAUSAL_COMBINED rate={rate} hf_delay_ms={:.3} fft={fft} total_ms={combined:.3} impulse_error={} full_path_p99_target_ms={:.3}",
                geo.ms(geo.delay),peak as i64-(impulse+geo.delay+fft)as i64,geo.p99_target_ms());
        }
    }
}

#[cfg(feature="neural-hf")]
struct CpuOnnxResidual{
    session:ort::session::Session,
}
#[cfg(feature="neural-hf")]
impl CpuOnnxResidual{
    fn new(path:&std::path::Path)->Self{
        // Test-only environment: no production model path, no DML provider.
        let env=ort::init().with_name("causal-hf512-synthetic-smoke-cpu").build().unwrap();
        let session=ort::session::Session::builder(&env).unwrap()
            .with_intra_threads(1).unwrap()
            .with_intra_op_spinning(false).unwrap()
            .with_inter_op_spinning(false).unwrap()
            .commit_from_file(path).unwrap();
        Self{session}
    }
}
#[cfg(feature="neural-hf")]
impl CausalResidualBackend for CpuOnnxResidual{
    fn residual(&mut self,input:&[f32;CONTEXT*2],out:&mut [[f32;2];HOP]){
        use ort::value::TensorRef;
        let tensor=TensorRef::from_array_view(([1usize,2,CONTEXT],input.as_slice())).unwrap();
        let result=self.session.run(ort::inputs!["wave"=>tensor]).unwrap();
        let(shape,data)=result.get("high_residual").unwrap().try_extract_tensor::<f32>().unwrap();
        assert_eq!(shape.as_ref(), &[1i64,2,HOP as i64]);
        assert_eq!(data.len(),2*HOP);
        assert!(data.iter().all(|x|x.is_finite()));
        for j in 0..HOP{out[j]=[data[j],data[HOP+j]];}
    }
    fn output_already_guarded(&self)->bool{true}
}

#[cfg(feature="neural-hf")]
#[test]
#[ignore="requires explicitly built synthetic-only ONNX checkpoint; never a production test"]
fn actual_synthetic_onnx_cpu_paced_causal_hop_integration(){
    use std::time::Duration;
    let path=std::path::PathBuf::from(std::env::var_os("HF512_SYNTHETIC_ONNX")
        .expect("set HF512_SYNTHETIC_ONNX to the standalone synthetic smoke checkpoint"));
    assert!(path.is_file());
    let rate=48_000u32;
    let mut stream=CausalStream::new(rate,12.0,CpuOnnxResidual::new(&path));
    let geo=stream.geo;
    let frames=rate as usize*7;
    // Deliberately synthetic stationary full-context input. This only
    // exercises shape, timing, finite residuals, and output timeline.
    let input:Vec<[f32;2]>=(0..frames).map(|i|{
        let t=i as f64/rate as f64;
        let x=0.1*(std::f64::consts::TAU*7800.0*t).sin();
        let y=0.1*(std::f64::consts::TAU*5100.0*t).cos();
        [x as f32,y as f32]
    }).collect();
    // Warm up first short run to avoid charging session load/graph warmup to
    // every inference window. Production will calibrate off callback.
    let mut output=Vec::new();
    let start=Instant::now();
    let mut callbacks=0usize;
    let mut late_callbacks=0usize;
    let mut scheduler_lateness=Vec::new();
    let mut deadline=Instant::now();
    for block in input.chunks(256){
        if let Some(wait)=deadline.checked_duration_since(Instant::now()){
            std::thread::sleep(wait);
        }
        let woke=Instant::now();
        scheduler_lateness.push(woke.saturating_duration_since(deadline).as_secs_f64()*1000.0);
        stream.push(block);
        stream.run_available();
        output.extend(stream.pull(block.len()));
        callbacks+=1;
        deadline=start+Duration::from_secs_f64((callbacks*256)as f64/rate as f64);
        if Instant::now()>deadline{late_callbacks+=1;}
    }
    assert_eq!(output.len(),input.len());
    assert!(output.iter().flatten().all(|x|x.is_finite()));
    assert!(output[..geo.delay].iter().all(|x|*x==[0.0;2]));
    assert_eq!(stream.fallback,0); // deterministic sample-clock simulation
    let mut dry=CausalStream::new(rate,12.0,ZeroResidual);
    let dry_out=dry.process(&input,256);
    assert_eq!(&dry_out[geo.delay..],&input[..input.len()-geo.delay]);
    let rms=(output[geo.delay..].iter().zip(&dry_out[geo.delay..]).map(|(a,b)|{
       (a[0]-b[0])as f64*(a[0]-b[0])as f64 +(a[1]-b[1])as f64*(a[1]-b[1])as f64
    }).sum::<f64>()/((output.len()-geo.delay)*2)as f64).sqrt();
    assert!(rms.is_finite());
    let timed=&mut stream.timings[24..];
    let computed=timed.len();
    let over_hop=timed.iter().filter(|&&ms|ms>geo.ms(geo.hop_max())).count();
    let over_budget=timed.iter().filter(|&&ms|ms>geo.ms(geo.budget())).count();
    let over_safety=timed.iter().filter(|&&ms|ms>geo.p99_target_ms()).count();
    let p99_ms=p99(timed);
    let max_ms=*timed.last().unwrap();
    let wake_p99=p99(&mut scheduler_lateness);
    println!("HF_CAUSAL_ONNX_CPU rate={rate} delay_ms={:.3} hops={computed} full_path_p99_ms={p99_ms:.3} max_ms={max_ms:.3} over_hop={over_hop} over_budget={over_budget} over_safety={over_safety} p99_target_ms={:.3} callbacks={callbacks} late_callbacks={late_callbacks} scheduler_wake_p99_ms={wake_p99:.3} sample_clock_dry_fallback_frames={} residual_rms={rms:.6}",
       geo.ms(geo.delay),geo.p99_target_ms(),stream.fallback);
}
