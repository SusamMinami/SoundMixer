//! Synthetic upmix quality comparison. No music/device or production changes.
use dsp_core::{upmix_stereo,UpmixConfig,UpmixMode};
use num_complex::Complex64;

fn tone(rate:u32,f:f64,amp:f64,n:usize)->f64{
    amp*(std::f64::consts::TAU*f*n as f64/rate as f64).sin()
}
fn amplitude(out:&[f32],ch:usize,channels:usize,rate:u32,f:f64,start:usize,len:usize)->f64{
    let(mut s,mut c)=(0.0,0.0);
    for i in start..start+len{
        let phase=std::f64::consts::TAU*f*i as f64/rate as f64;
        let x=out[i*channels+ch]as f64;
        s+=x*phase.sin(); c+=x*phase.cos();
    }
    2.0*(s*s+c*c).sqrt()/len as f64
}
fn db(x:f64)->f64{20.0*x.max(1e-12).log10()}

fn settings(rate:u32,fft:usize)->UpmixConfig{
    let mut cfg=UpmixConfig::preset(UpmixMode::Music,rate);
    cfg.fft_size=fft; cfg.output_gain_db=0.0; cfg.lfe_enabled=true;
    cfg.lfe_gain_db=-10.0;cfg.lfe_cutoff_hz=100.0;cfg
}

#[test]
fn synthetic_lfe_frequency_response_fft_256_512_1024_2048(){
    for rate in [44_100,48_000]{
        let n=rate as usize*2;
        let start=rate as usize/2;
        let len=rate as usize;
        for f in [30.0f64,60.0,80.0,100.0,120.0,160.0,200.0,300.0,500.0]{
            let input:Vec<f32>=(0..n).flat_map(|i|{let x=tone(rate,f,0.2,i)as f32;[x,x]}).collect();
            let expected=db(1.0/(1.0+(f/100.0).powi(8)));
            for fft in [256,512,1024,2048]{
                let out=upmix_stereo(&input,settings(rate,fft)).unwrap();
                assert!(out.iter().all(|x|x.is_finite()));
                let gain=amplitude(&out,3,6,rate,f,start,len)/(0.2*10f64.powf(-10.0/20.0));
                println!("UPMIX_LFE rate={rate} fft={fft} hz={f} wanted_db={expected:.2} measured_db={:.2} error_db={:.2}",db(gain),db(gain)-expected);
            }
        }
    }
}
#[test]
fn synthetic_multitone_channel_separation_downmix_si(){
    let a=0.07f64;
    for rate in [44_100,48_000]{
        let n=rate as usize*2;
        let start=rate as usize/2;
        let len=rate as usize;
        // Close low-frequency sources with different spatial intent and
        // distant higher-frequency controls. No recognizable music.
        let specs=[(60.0,1.0,1.0,"mono"),(130.0,1.0,-1.0,"anti"),(210.0,1.0,0.0,"left"),
                   (440.0,1.0,1.0,"mono"),(640.0,1.0,-1.0,"anti"),
                   (1020.0,1.0,0.0,"left"),(1600.0,1.0,1.0,"mono"),
                   (2300.0,1.0,-1.0,"anti")];
        let input:Vec<f32>=(0..n).flat_map(|i|{
            let mut x=[0.0f64;2];
            for &(f,l,r,_) in &specs{
                let w=tone(rate,f,a,i);x[0]+=l*w;x[1]+=r*w;
            }
            [x[0]as f32,x[1]as f32]
        }).collect();
        for fft in [256,512,1024,2048]{
            let out=upmix_stereo(&input,settings(rate,fft)).unwrap();
            assert!(out.iter().all(|x|x.is_finite()));
            let mut err=0.0;let mut power=0.0;
            let mut dot=0.0;let mut out_power=0.0;
            for i in start..start+len{
                let f=&out[i*6..i*6+6];
                let reconstructed=[f[0]as f64+(f[2]+f[4])as f64*std::f64::consts::FRAC_1_SQRT_2,
                                   f[1]as f64+(f[2]+f[5])as f64*std::f64::consts::FRAC_1_SQRT_2];
                for ch in 0..2{
                    let expected=input[i*2+ch]as f64;let actual=reconstructed[ch];
                    err+=(actual-expected).powi(2);power+=expected*expected;
                    dot+=actual*expected;out_power+=actual*actual;
                }
            }
            let projected=dot*dot/power;
            let si=10.0*(projected/(out_power-projected).max(1e-16)).log10();
            let rel=(err/power).sqrt();
            assert!(rel<2e-4,"downmix changed at fft {fft}: {rel}");
            println!("UPMIX_SI rate={rate} fft={fft} downmix_relative_rms={rel:.8} si_sdr_db={si:.2}");
            for &(f,_,_,intent) in &specs{
                let ch:Vec<_>=(0..6).map(|k|amplitude(&out,k,6,rate,f,start,len)/a).collect();
                println!("UPMIX_ROUTE rate={rate} fft={fft} hz={f} intent={intent} fl={:.3} fr={:.3} c={:.3} lfe={:.3} sl={:.3} sr={:.3}",
                    ch[0],ch[1],ch[2],ch[3],ch[4],ch[5]);
            }
        }
    }
}

#[derive(Clone,Copy)]
struct Biquad{b0:f64,b1:f64,b2:f64,a1:f64,a2:f64,z1:f64,z2:f64}
impl Biquad{
    fn lowpass(rate:u32,fc:f64,q:f64)->Self{
        let w=std::f64::consts::TAU*fc/rate as f64;
        let alpha=w.sin()/(2.0*q);
        let den=1.0+alpha;let b0=(1.0-w.cos())/2.0/den;
        Self{b0,b1:2.0*b0,b2:b0,a1:-2.0*w.cos()/den,a2:(1.0-alpha)/den,z1:0.0,z2:0.0}
    }
    fn process(&mut self,x:f64)->f64{
        let y=self.b0*x+self.z1;
        self.z1=self.b1*x-self.a1*y+self.z2;
        self.z2=self.b2*x-self.a2*y;
        y
    }
    fn response(self,rate:u32,f:f64)->Complex64{
        let z=Complex64::from_polar(1.0,-std::f64::consts::TAU*f/rate as f64);
        (self.b0+self.b1*z+self.b2*z*z)/(1.0+self.a1*z+self.a2*z*z)
    }
}
#[test]
fn independent_causal_low_bass_iir_can_match_lfe_magnitude_but_has_group_delay(){
    for rate in [44_100,48_000]{
        // Cascade two fourth-order Butterworth networks. Each has amplitude
        // 1/sqrt(1+(f/fc)^8); cascade gives the existing spectral LFE weight.
        // This is a candidate side path, not production change.
        let mut sections=[Biquad::lowpass(rate,100.0,0.541196100146197),
                          Biquad::lowpass(rate,100.0,1.306562964876377),
                          Biquad::lowpass(rate,100.0,0.541196100146197),
                          Biquad::lowpass(rate,100.0,1.306562964876377)];
        let response=|f:f64|sections.iter().fold(Complex64::new(1.0,0.0),|a,s|a*s.response(rate,f));
        for f in [30.0f64,60.0,80.0,100.0,120.0,160.0,200.0,300.0,500.0]{
            let expected=db(1.0/(1.0+(f/100.0).powi(8)));
            let gain=db(response(f).norm());
            let group_delay_ms=-(response(f+0.01)*response(f-0.01).conj()).arg()/(std::f64::consts::TAU*0.02)*1e3;
            assert!((gain-expected).abs()<0.04);
            println!("UPMIX_IIR rate={rate} hz={f} gain_db={gain:.2} wanted_db={expected:.2} group_delay_ms={group_delay_ms:.3}");
        }
        let mut impulse=Vec::new();
        for i in 0..rate as usize/4{
            let mut x=if i==0{1.0}else{0.0};
            for section in &mut sections{x=section.process(x);}
            impulse.push(x);
        }
        let peak=impulse.iter().enumerate().max_by(|(_,a),(_,b)|a.abs().total_cmp(&b.abs())).unwrap().0;
        println!("UPMIX_IIR rate={rate} impulse_peak_ms={:.3}",peak as f64/rate as f64*1e3);
    }
}

#[derive(Default,Debug)]
struct QualityGate{
    lfe_pass_delta_db:f64,
    lfe_stop_excess_db:f64,
    routing_delta:f64,
    unintended_increase:f64,
    transient_nrmse:f64,
    transient_peak_delta:f64,
    transient_peak_shift:usize,
    pre_echo_excess_db:f64,
    downmix_relative_rms:f64,
    downmix_si_sdr:f64,
}
impl QualityGate{
    fn failures(&self)->Vec<&'static str>{
        // Conservative engineering screen relative to the shipping FFT2048
        // (not a universal listening/JND standard). Passing would authorize
        // further listening and device acceptance, not automatic release.
        let mut fail=vec![];
        if self.lfe_pass_delta_db>1.0{fail.push("LFE_pass");}
        if self.lfe_stop_excess_db>3.0{fail.push("LFE_stop");}
        if self.routing_delta>0.035{fail.push("routing");}
        if self.unintended_increase>0.020{fail.push("crosstalk");}
        if self.transient_nrmse>0.08{fail.push("transient_wave");}
        if self.transient_peak_delta>0.035{fail.push("transient_peak");}
        if self.transient_peak_shift>2{fail.push("transient_peak_time");}
        if self.pre_echo_excess_db>3.0{fail.push("pre_echo");}
        if self.downmix_relative_rms>2e-4{fail.push("downmix");}
        fail
    }
}

fn matrix_config(rate:u32,mode:UpmixMode,fft:usize,lfe:bool)->UpmixConfig{
    let mut cfg=UpmixConfig::preset(mode,rate);
    cfg.output_gain_db=0.0; // matches current VST configuration
    cfg.fft_size=fft;cfg.lfe_enabled=lfe;cfg
}
fn downmix_error(out:&[f32],input:&[f32],start:usize,end:usize)->(f64,f64){
    let mut dot=0.0;let mut out_power=0.0;let mut ref_power=0.0;let mut err=0.0;
    for n in start..end{
        let f=&out[n*6..n*6+6];
        let actual=[f[0]as f64+(f[2]+f[4])as f64*std::f64::consts::FRAC_1_SQRT_2,
                    f[1]as f64+(f[2]+f[5])as f64*std::f64::consts::FRAC_1_SQRT_2];
        for ch in 0..2{
            let reference=input[n*2+ch]as f64;
            dot+=actual[ch]*reference;out_power+=actual[ch]*actual[ch];ref_power+=reference*reference;
            err+=(actual[ch]-reference).powi(2);
        }
    }
    let projection=dot*dot/ref_power.max(1e-18);
    ((err/ref_power.max(1e-18)).sqrt(),10.0*(projection/(out_power-projection).max(1e-18)).log10())
}
fn compare_wave(out:&[f32],base:&[f32],start:usize,end:usize)->f64{
    let(a,b)=(&out[start*6..end*6],&base[start*6..end*6]);
    let power=b.iter().map(|&x|(x as f64).powi(2)).sum::<f64>();
    let err=a.iter().zip(b).map(|(&x,&y)|(x as f64-y as f64).powi(2)).sum::<f64>();
    (err/power.max(1e-18)).sqrt()
}
fn window_peak(out:&[f32],ch:usize,start:usize,end:usize)->(usize,f64){
    let (i,frame)=out.chunks_exact(6).enumerate().skip(start).take(end-start)
        .max_by(|(_,a),(_,b)|a[ch].abs().total_cmp(&b[ch].abs())).unwrap();
    (i,frame[ch].abs()as f64)
}

// Explicit quality fixture with closely spaced low-frequency sources and
// a second fixture for transients/rapid changes of spatial intent.
const MATRIX_TONES:[(f64,f64,f64,&str);12]=[
    (35.0,1.0,1.0,"mono"),(60.0,1.0,1.0,"mono"),(90.0,1.0,-1.0,"anti"),
    (130.0,1.0,-1.0,"anti"),(180.0,0.0,1.0,"right"),(210.0,1.0,0.0,"left"),
    (330.0,1.0,1.0,"mono"),(440.0,1.0,1.0,"mono"),(620.0,1.0,-1.0,"anti"),
    (1020.0,1.0,0.0,"left"),(1600.0,1.0,1.0,"mono"),(2300.0,1.0,-1.0,"anti"),
];
fn spatial_fixture(rate:u32)->Vec<f32>{
    let a=0.045;
    (0..rate as usize*2).flat_map(|i|{
        let mut x=[0.0;2];
        for &(f,l,r,_) in &MATRIX_TONES{let v=tone(rate,f,a,i);x[0]+=l*v;x[1]+=r*v;}
        [x[0]as f32,x[1]as f32]
    }).collect()
}
fn transient_fixture(rate:u32)->(Vec<f32>,[usize;3]){
    let n=rate as usize*2;
    let mut input=vec![0.0;n*2];
    let at=[(rate as f64*0.35)as usize,(rate as f64*0.65)as usize,(rate as f64*0.95)as usize];
    input[at[0]*2]=0.6;input[at[0]*2+1]=0.6;
    input[at[1]*2]=0.6;input[at[1]*2+1]=-0.6;
    input[at[2]*2]=0.6;
    // 20ms low-frequency/higher-frequency burst, then rapidly switching
    // localization. Hard edges stress transient steering and ringing.
    let begin=(rate as f64*1.3)as usize;
    let len=(rate as f64*0.2)as usize;
    for j in 0..len{
        let t=j as f64/rate as f64;
        let x=0.18*(std::f64::consts::TAU*90.0*t).sin()
             +0.12*(std::f64::consts::TAU*900.0*t).sin();
        let y=0.15*(std::f64::consts::TAU*170.0*t).sin();
        let intent=(j/((rate as usize)/50))%3;
        let(l,r)=match intent{0=>(x+y,x-y),1=>(x+y,-x+y),_=>(x+y,0.0)};
        input[(begin+j)*2]=l as f32;input[(begin+j)*2+1]=r as f32;
    }
    (input,at)
}

#[test]
fn quality_nonregression_matrix_256_512_1024_2048_all_modes_and_rates(){
    let freqs=[30.0,60.0,80.0,100.0,120.0,160.0,200.0,300.0,500.0];
    let a=0.045;
    let mut wins=std::collections::BTreeMap::<usize,usize>::new();
    let mut total=0usize;
    for rate in [44_100u32,48_000]{
        let start=rate as usize/2;
        let len=rate as usize;
        let spatial=spatial_fixture(rate);
        let(transients,impulses)=transient_fixture(rate);
        let tone_inputs:Vec<Vec<f32>>=freqs.iter().map(|&f|{
            (0..rate as usize*2).flat_map(|i|{let x=tone(rate,f,0.2,i)as f32;[x,x]}).collect()
        }).collect();
        for mode in [UpmixMode::Music,UpmixMode::Cinema,UpmixMode::Ambient]{
            total+=1;
            let cfg_base=matrix_config(rate,mode,2048,true);
            let base_spatial=upmix_stereo(&spatial,cfg_base).unwrap();
            let base_transient=upmix_stereo(&transients,cfg_base).unwrap();
            let base_lfe:Vec<f64>=tone_inputs.iter().zip(freqs).map(|(input,f)|{
                let out=upmix_stereo(input,cfg_base).unwrap();
                db(amplitude(&out,3,6,rate,f,start,len)/(0.2*10f64.powf(-10.0/20.0)))
            }).collect();
            for fft in [256,512,1024,2048]{
                let cfg=matrix_config(rate,mode,fft,true);
                let out=upmix_stereo(&spatial,cfg).unwrap();
                let transient=upmix_stereo(&transients,cfg).unwrap();
                let mut gate=QualityGate::default();
                assert!(out.iter().chain(&transient).all(|x|x.is_finite()));
                // LFE may not be removed to make the quality gate pass.
                // With LFE off, only that channel should change.
                let off=upmix_stereo(&spatial,matrix_config(rate,mode,fft,false)).unwrap();
                assert!(off.iter().zip(&out).enumerate().all(|(i,(&x,&y))|if i%6==3{x==0.0}else{x==y}));
                for ((input,&f),&reference) in tone_inputs.iter().zip(&freqs).zip(&base_lfe){
                    let lfe=upmix_stereo(input,cfg).unwrap();
                    let v=db(amplitude(&lfe,3,6,rate,f,start,len)/(0.2*10f64.powf(-10.0/20.0)));
                    if f<=120.0{gate.lfe_pass_delta_db=gate.lfe_pass_delta_db.max((v-reference).abs());}
                    else{gate.lfe_stop_excess_db=gate.lfe_stop_excess_db.max((v.max(-80.0)-reference.max(-80.0)).max(0.0));}
                    if (rate==48_000&&mode==UpmixMode::Music)||(fft==1024&&[60.0,160.0,200.0].contains(&f)){
                        println!("QUALITY_LFE rate={rate} mode={mode:?} fft={fft} hz={f} gain_db={v:.2} baseline_db={reference:.2}");
                    }
                }
                for &(f,_,_,intent) in &MATRIX_TONES{
                    let actual:Vec<_>=(0..6).map(|ch|amplitude(&out,ch,6,rate,f,start,len)/a).collect();
                    let reference:Vec<_>=(0..6).map(|ch|amplitude(&base_spatial,ch,6,rate,f,start,len)/a).collect();
                    for ch in [0,1,2,4,5]{
                        gate.routing_delta=gate.routing_delta.max((actual[ch]-reference[ch]).abs());
                    }
                    let unintended: &[usize]=match intent{"mono"=>&[4,5],"anti"=>&[2],"left"=>&[1,2,5],_=>&[0,2,4]};
                    for &ch in unintended{
                        gate.unintended_increase=gate.unintended_increase.max((actual[ch]-reference[ch]).max(0.0));
                    }
                    if rate==48_000&&mode==UpmixMode::Music&&[60.0,90.0,130.0,210.0,440.0].contains(&f){
                        println!("QUALITY_ROUTE rate={rate} mode={mode:?} fft={fft} hz={f} intent={intent} actual={actual:?} baseline={reference:?}");
                    }
                }
                let(start_trans,end_trans)=(rate as usize/4,rate as usize*7/4);
                gate.transient_nrmse=compare_wave(&transient,&base_transient,start_trans,end_trans);
                let radius=rate as usize/20;
                for &at in &impulses{
                    for ch in [0,1,2,4,5]{
                        let (i,peak)=window_peak(&transient,ch,at-radius,at+radius);
                        let (j,reference)=window_peak(&base_transient,ch,at-radius,at+radius);
                        gate.transient_peak_delta=gate.transient_peak_delta.max((peak-reference).abs()/0.6);
                        // Ignore time of channels not meaningfully excited.
                        if reference>0.03{gate.transient_peak_shift=gate.transient_peak_shift.max(i.abs_diff(j));}
                    }
                    let energy=|signal:&[f32]|{
                        signal[(at-radius)*6..at*6].iter().map(|&v|(v as f64).powi(2)).sum::<f64>()
                    };
                    let current=energy(&transient);
                    let reference=energy(&base_transient);
                    gate.pre_echo_excess_db=gate.pre_echo_excess_db.max(
                        (10.0*(current.max(1e-9)/reference.max(1e-9)).log10()).max(0.0)
                    );
                }
                let (sr,si)=downmix_error(&out,&spatial,start,start+len);
                let (tr,ti)=downmix_error(&transient,&transients,start_trans,end_trans);
                gate.downmix_relative_rms=sr.max(tr);
                gate.downmix_si_sdr=si.min(ti);
                let failures=gate.failures();
                if failures.is_empty(){*wins.entry(fft).or_insert(0)+=1;}
                if fft==2048{assert!(failures.is_empty(),"baseline itself failed: {gate:?}");}
                assert!(gate.downmix_relative_rms<2e-4);
                println!("QUALITY_GATE rate={rate} mode={mode:?} fft={fft} pass={} failures={} lfe_pass_db={:.3} lfe_stop_extra_db={:.3} route_delta={:.3} unintended_increase={:.3} transient_nrmse={:.3} transient_peak_delta={:.3} transient_peak_shift_samples={} pre_echo_extra_db={:.3} downmix_rel={:.8} si_sdr_db={:.2}",
                    failures.is_empty(),failures.join(","),gate.lfe_pass_delta_db,gate.lfe_stop_excess_db,
                    gate.routing_delta,gate.unintended_increase,gate.transient_nrmse,gate.transient_peak_delta,
                    gate.transient_peak_shift,gate.pre_echo_excess_db,gate.downmix_relative_rms,gate.downmix_si_sdr);
            }
        }
    }
    for fft in [256,512,1024,2048]{
        println!("QUALITY_SUMMARY fft={fft} passed={}/{}",wins.get(&fft).copied().unwrap_or(0),total);
    }
    assert_eq!(wins.get(&2048),Some(&total));
}

// Causal long-history steering proof of concept: the existing 2048-point
// analysis only consumes history at or before the short synthesis window's
// end. Map its steering decisions to short bins, preserving all six
// channels/LFE and the original algebraic downmix. This is intentionally the
// simplest candidate; if it fails, do not replace the full-quality path.
fn long_history_steering(input:&[f32],cfg:UpmixConfig,short_n:usize)->Vec<f32>{
    use rustfft::FftPlanner;
    let long_n=2048;
    let hop=short_n/2;
    let n=input.len()/2;
    let make_win=|len:usize|->Vec<f64>{
        (0..len).map(|i|(0.5-0.5*(std::f64::consts::TAU*i as f64/len as f64).cos()).sqrt()).collect()
    };
    let short_win=make_win(short_n);let long_win=make_win(long_n);
    let mut planner=FftPlanner::<f64>::new();
    let short_fft=planner.plan_fft_forward(short_n);
    let short_ifft=planner.plan_fft_inverse(short_n);
    let long_fft=planner.plan_fft_forward(long_n);
    let mut ll=vec![Complex64::default();long_n];let mut lr=ll.clone();
    let mut sl=vec![Complex64::default();short_n];let mut sr=sl.clone();
    let mut c_weights=vec![0.0;long_n/2+1];
    let mut a_weights=vec![0.0;long_n/2+1];
    let mut balance=vec![0.0;long_n/2+1];
    let mut specs:[Vec<Complex64>;6]=std::array::from_fn(|_|vec![Complex64::default();short_n]);
    let mut out=vec![0.0f32;n*6];
    let center_gain=10.0_f64.powf(cfg.center_gain_db as f64/20.0);
    let surround_gain=10.0_f64.powf(cfg.surround_gain_db as f64/20.0);
    let lfe_gain=if cfg.lfe_enabled{10.0_f64.powf(cfg.lfe_gain_db as f64/20.0)}else{0.0};
    let output_gain=10.0_f64.powf(cfg.output_gain_db as f64/20.0);
    let center_focus=cfg.center_focus.clamp(0.0,1.0) as f64;
    let ambience=cfg.ambience.clamp(0.0,1.0) as f64;
    let d=std::f64::consts::FRAC_1_SQRT_2;
    // Same attack/release time constants as production 2048-hop timeline.
    let attack=1.0-(1.0_f64-0.32).powf(hop as f64/(long_n/2)as f64);
    let release=1.0-(1.0_f64-0.10).powf(hop as f64/(long_n/2)as f64);
    let smooth=|state:&mut f64,target:f64|{
        *state+=(target-*state)*if target>*state{attack}else{release};
    };
    let sample=|i:i64,ch:usize,available:i64|{
        assert!(i<available,"long analysis read ahead of short window");
        if i>=0&&(i as usize)<n{input[i as usize*2+ch]as f64}else{0.0}
    };
    for start in (0..n).step_by(hop){
        let available=(start+short_n)as i64;
        let long_start=available-long_n as i64;
        for j in 0..long_n{
            let i=long_start+j as i64;
            ll[j]=Complex64::new(sample(i,0,available)*long_win[j],0.0);
            lr[j]=Complex64::new(sample(i,1,available)*long_win[j],0.0);
        }
        long_fft.process(&mut ll);long_fft.process(&mut lr);
        for k in 0..=long_n/2{
            let(l,r)=(ll[k],lr[k]);let le=l.norm_sqr();let re=r.norm_sqr();let total=le+re+1e-18;
            let coherence=(2.0*(l*r.conj()).re/total).clamp(-1.0,1.0);
            let b=((re-le)/total).clamp(-1.0,1.0);balance[k]=b;
            let centered=coherence.max(0.0)*(1.0-b.abs()).sqrt()*center_focus;
            let diffuse=((1.0-coherence.max(0.0))*ambience).sqrt();
            smooth(&mut c_weights[k],centered);smooth(&mut a_weights[k],diffuse);
        }
        for j in 0..short_n{
            let i=(start+j)as i64;
            sl[j]=Complex64::new(sample(i,0,available)*short_win[j],0.0);
            sr[j]=Complex64::new(sample(i,1,available)*short_win[j],0.0);
        }
        short_fft.process(&mut sl);short_fft.process(&mut sr);
        for k in 0..=short_n/2{
            // Integer bin-center mapping (all tested sizes are powers of 2).
            // This cannot distinguish two sources within one synthesis bin.
            let lk=k*long_n/short_n;
            let(l,r)=(sl[k],sr[k]);let mid=(l+r)*0.5;let side=(l-r)*0.5;
            let center=mid*c_weights[lk]*center_gain;
            let left_pan=((1.0-balance[lk])*0.5).sqrt();
            let right_pan=((1.0+balance[lk])*0.5).sqrt();
            let surround_l=side*a_weights[lk]*surround_gain*left_pan;
            let surround_r=-side*a_weights[lk]*surround_gain*right_pan;
            let f=k as f64*cfg.sample_rate as f64/short_n as f64;
            let lfe_weight=1.0/(1.0+(f/cfg.lfe_cutoff_hz.max(20.0)as f64).powi(8));
            let values=[(l-center*d-surround_l*d)*output_gain,(r-center*d-surround_r*d)*output_gain,
                center*output_gain,mid*lfe_gain*lfe_weight*output_gain,surround_l*output_gain,surround_r*output_gain];
            for(ch,value)in values.into_iter().enumerate(){
                specs[ch][k]=value;
                if k>0&&k<short_n/2{specs[ch][short_n-k]=value.conj();}
            }
        }
        for(ch,spectrum)in specs.iter_mut().enumerate(){
            short_ifft.process(spectrum);
            for j in 0..short_n{
                if start+j<n{out[(start+j)*6+ch]+=(spectrum[j].re/short_n as f64*short_win[j])as f32;}
            }
        }
    }
    out
}

#[test]
fn causal_2048_history_short_synthesis_steering_comparison(){
    // LFE remains the existing mathematical weight on the synthesis bins;
    // no disabling or moving the cutoff to hide the known quality problem.
    // Demonstrate whether long-history steering alone is sufficient.
    for rate in [44_100,48_000]{
        let spatial=spatial_fixture(rate);
        let (transients,_)=transient_fixture(rate);
        let start=rate as usize/2;let len=rate as usize;
        for mode in [UpmixMode::Music,UpmixMode::Cinema,UpmixMode::Ambient]{
            let cfg=matrix_config(rate,mode,2048,true);
            let base=upmix_stereo(&spatial,cfg).unwrap();
            let base_tr=upmix_stereo(&transients,cfg).unwrap();
            let check=long_history_steering(&spatial,cfg,2048);
            // Prove the independent reference math reproduces production
            // for the original window when no multiresolution is used.
            let parity=compare_wave(&check,&base,start,start+len);
            assert!(parity<1e-6,"2048 reference mismatch {parity}");
            for fft in [256,512,1024]{
                let direct=upmix_stereo(&spatial,matrix_config(rate,mode,fft,true)).unwrap();
                let candidate=long_history_steering(&spatial,cfg,fft);
                let cand_tr=long_history_steering(&transients,cfg,fft);
                let a=0.045;
                let(mut short_error,mut long_error,mut leakage)=(0.0f64,0.0f64,0.0f64);
                for &(f,_,_,intent) in &MATRIX_TONES{
                    let orig:Vec<_>=(0..6).map(|ch|amplitude(&base,ch,6,rate,f,start,len)/a).collect();
                    let plain:Vec<_>=(0..6).map(|ch|amplitude(&direct,ch,6,rate,f,start,len)/a).collect();
                    let dual:Vec<_>=(0..6).map(|ch|amplitude(&candidate,ch,6,rate,f,start,len)/a).collect();
                    for ch in [0,1,2,4,5]{
                        short_error=short_error.max((plain[ch]-orig[ch]).abs());
                        long_error=long_error.max((dual[ch]-orig[ch]).abs());
                    }
                    let unintended:&[usize]=match intent{"mono"=>&[4,5],"anti"=>&[2],"left"=>&[1,2,5],_=>&[0,2,4]};
                    for &ch in unintended {leakage=leakage.max((dual[ch]-orig[ch]).max(0.0));}
                }
                let tr=compare_wave(&cand_tr,&base_tr,rate as usize/4,rate as usize*7/4);
                let (rel,si)=downmix_error(&candidate,&spatial,start,start+len);
                assert!(candidate.iter().all(|x|x.is_finite())&&rel<2e-4);
                println!("QUALITY_MULTISCALE rate={rate} mode={mode:?} FFT={fft} long_history=2048 reference_parity={parity:.8} short_route_delta={short_error:.3} long_history_route_delta={long_error:.3} long_unintended_increase={leakage:.3} transient_nrmse={tr:.3} downmix_rel={rel:.8} si={si:.2} steering_gate_pass={}",
                    long_error<=0.035&&leakage<=0.020&&tr<=0.08);
            }
        }
    }
}


#[test]
fn vst_queue_first_available_and_combined_latency_all_fft(){
    use dsp_core::StereoUpmixer;
    use std::collections::VecDeque;
    for rate in [44_100u32,48_000]{
        let hf12=(rate as f64*0.012).ceil()as usize;
        let hf29=(rate as f64*0.029).ceil()as usize;
        for fft in [256,512,1024,2048]{
            for block in [64usize,128,256,511,1024]{
                let mut up=StereoUpmixer::new(matrix_config(rate,UpmixMode::Music,fft,true)).unwrap();
                assert_eq!(up.latency_samples(),fft/2);
                let mut queue=VecDeque::from(vec![0.0f32;fft*6]);
                let n=rate as usize/3;let original_impulse=rate as usize/12;
                let mut input=vec![0.0f32;n*2];
                let delayed=original_impulse+hf12;
                input[2*delayed]=0.5;input[2*delayed+1]=0.5;
                let mut output=Vec::new();
                let(mut received,mut first,mut underrun)=(0usize,None,0usize);
                for chunk in input.chunks(block*2){
                    received+=chunk.len()/2;
                    let rendered=up.process_interleaved(chunk).unwrap();
                    if !rendered.is_empty(){first.get_or_insert(received);}
                    queue.extend(rendered);
                    for _ in 0..chunk.len()/2*6{
                        if let Some(x)=queue.pop_front(){output.push(x);}
                        else{underrun+=1;output.push(0.0);}
                    }
                }
                let peak=output.chunks_exact(6).enumerate()
                    .max_by(|(_,a),(_,b)|a[2].abs().total_cmp(&b[2].abs())).unwrap().0;
                assert_eq!(underrun,0);
                assert_eq!(first,Some(fft.div_ceil(block)*block));
                assert!(peak.abs_diff(original_impulse+hf12+fft)<=2);
                println!("QUALITY_QUEUE rate={rate} fft={fft} callback_frames={block} core_latency_samples={} first_available_frames={} queue_samples={} queue_ms={:.3} combined_HF12_ms={:.3} combined_HF29_ms={:.3} impulse_error={} underrun_samples={underrun}",
                    up.latency_samples(),first.unwrap(),fft,fft as f64/rate as f64*1e3,
                    (fft+hf12)as f64/rate as f64*1e3,(fft+hf29)as f64/rate as f64*1e3,
                    peak as i64-(original_impulse+hf12+fft)as i64);
            }
        }
    }
}
