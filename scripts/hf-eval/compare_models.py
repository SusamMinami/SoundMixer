"""Aggregate quality comparison on authorized local corpus. No audio export or network."""
from __future__ import annotations
import argparse, collections, hashlib, importlib.util, json, math, time
from pathlib import Path
import numpy as np
import onnxruntime as ort
import scipy.signal as signal
import soundfile as sf
import torch

SR=44100
N=1024
HOP=512
WIN=np.sqrt(0.5-0.5*np.cos(2*np.pi*np.arange(N)/N)).astype(np.float32)

def sha(path):
    h=hashlib.sha256()
    with path.open("rb") as f:
        for b in iter(lambda:f.read(2**20), b""):h.update(b)
    return h.hexdigest()

def frame_audio(x):
    # 44.1k only: sinc at integer offsets is identity, rounded to float precision.
    count=(x.shape[1]+HOP-1)//HOP+1
    padded=np.pad(x,((0,0),(HOP,N+HOP)))
    return np.stack([padded[:,i*HOP:i*HOP+N]*WIN for i in range(count)])

def ola(y, length):
    acc=np.zeros((2,length+2*N),np.float64); w=np.zeros(length+2*N,np.float64)
    for i,block in enumerate(y):
        start=i*HOP
        acc[:,start:start+N]+=block*WIN
        w[start:start+N]+=WIN**2
    return (acc[:,HOP:HOP+length]/np.maximum(w[HOP:HOP+length],1e-8)).astype(np.float32)

def finite(x):
    if not np.isfinite(x).all():raise RuntimeError("Nonfinite audio or metric")
    return x

def metric(ref, out):
    # Standard RMS log-spectral distance in dB over selected STFT bins.
    # Floor at -90dB relative to maximum reference spectrum, identical for both.
    def mag(x):
        blocks=np.lib.stride_tricks.sliding_window_view(x,N,axis=1)[:,::HOP]
        return np.abs(np.fft.rfft(blocks*np.hanning(N),axis=-1))
    refm=mag(ref);outm=mag(out)
    floor=max(float(refm.max())*10**(-90/20),1e-9)
    delta=20*np.log10(np.maximum(outm,floor)/np.maximum(refm,floor))
    freqs=np.fft.rfftfreq(N,1/SR)
    def lsd(lo,hi):
        selected=(freqs>=lo)&(freqs<hi)
        return float(np.sqrt(np.mean(delta[...,selected]**2)))
    def si_sdr(y,x):
        y=y-y.mean(axis=1,keepdims=True);x=x-x.mean(axis=1,keepdims=True)
        target=(np.sum(y*x,axis=1,keepdims=True)/np.maximum(np.sum(x*x,axis=1,keepdims=True),1e-12))*x
        ratio=np.sum(target**2,axis=1)/np.maximum(np.sum((y-target)**2,axis=1),1e-12)
        return float(np.mean(10*np.log10(np.maximum(ratio,1e-12))))
    return {"hf_lsd_db":lsd(12000,20000),"low_lsd_db":lsd(100,10500),"si_sdr_db":si_sdr(out.astype(np.float64),ref.astype(np.float64))}

def make_torch(root, ckpt, device):
    spec=importlib.util.spec_from_file_location("north_star_static_export",root/"export_wave_onnx_static.py")
    mod=importlib.util.module_from_spec(spec);spec.loader.exec_module(mod)
    c=torch.load(ckpt,map_location="cpu",weights_only=True)
    hp=c.get("hyperparams",{})
    m=mod.UNet(base=hp.get("base_channels",16),depth=hp.get("depth",4),attn=bool(hp.get("attn",False)))
    m.load_state_dict(c["model"],strict=True)
    wave=mod.Wave(m.eval()).eval().to(device)
    def run(frames):
        chunks=[]
        with torch.inference_mode():
            for i in range(0,len(frames),8):
                b=frames[i:i+8]
                y=wave(torch.from_numpy(b.reshape(-1,N)).to(device)).cpu().numpy()
                chunks.append(y.reshape(-1,2,N))
        return finite(np.concatenate(chunks))
    return run

def make_ort(path):
    providers=ort.get_available_providers()
    provider="DmlExecutionProvider" if "DmlExecutionProvider" in providers else "CPUExecutionProvider"
    options=ort.SessionOptions()
    options.enable_mem_pattern=False
    options.execution_mode=ort.ExecutionMode.ORT_SEQUENTIAL
    options.intra_op_num_threads=2
    sess=ort.InferenceSession(str(path),sess_options=options,providers=[provider,"CPUExecutionProvider"] if provider!="CPUExecutionProvider" else [provider])
    def run(frames):
        return finite(np.stack([sess.run(None,{"wave":block})[0] for block in frames]))
    return run,sess.get_providers()

def main():
    p=argparse.ArgumentParser()
    p.add_argument("--training-root",type=Path,required=True);p.add_argument("--repo",type=Path,required=True)
    p.add_argument("--split",type=Path,required=True);p.add_argument("--output",type=Path,required=True)
    p.add_argument("--clips",type=int,default=2);p.add_argument("--frames",type=int,default=12288)
    args=p.parse_args(); root=args.training_root.resolve();corpus=(root/"external"/"cc_corpus").resolve()
    if not 4096<=args.frames<=44100 or not 1<=args.clips<=4:raise ValueError("Bounded comparison only")
    if args.output.exists():raise FileExistsError(args.output)
    frozen=json.loads(args.split.read_text(encoding="utf-8"))
    if sha(corpus/"manifest.json")!=frozen["source_manifest_sha256"]:raise ValueError("Manifest changed")
    rows=frozen["split"]["validation"]
    device="cuda" if torch.cuda.is_available() else "cpu"
    torch.set_num_threads(2)
    run=root/"runs"/"public-v1"
    models={"release":args.repo/"models"/"north-star-hf-44k.onnx","recon":run/"recon_best.pt","adv":run/"adv_best.pt"}
    inference={}
    for name in ("recon","adv"):
        inference[name]=make_torch(root,models[name],device)
    inference["release"],providers=make_ort(models["release"])
    aggregates=collections.defaultdict(list); per_group=collections.defaultdict(list); processed=0; skipped=0
    started=time.perf_counter()
    for track in rows:
        path=(corpus/track["file"]).resolve()
        if not path.is_relative_to(corpus) or sha(path)!=track["sha256"]:raise ValueError("Frozen file mismatch")
        info=sf.info(path)
        offsets=np.linspace(info.frames*.20,info.frames*.80-args.frames,args.clips).astype(int)
        for off in offsets:
            with sf.SoundFile(path) as fh:
                fh.seek(int(off));ref=fh.read(args.frames,dtype="float32",always_2d=True).T.copy()
            if ref.shape!=(2,args.frames) or np.sqrt(np.mean(ref**2))<1e-4:
                skipped+=1;continue
            for tag,cutoff in (("clean",None),("lowpass12k",12000),("lowpass16k",16000)):
                inp=ref.copy() if cutoff is None else signal.sosfiltfilt(signal.butter(8,cutoff,fs=SR,output="sos"),ref,axis=-1).astype(np.float32)
                frames=frame_audio(inp)
                results={"dry":metric(ref,inp)}
                for name,fn in inference.items():
                    out=ola(fn(frames),len(inp[0]))
                    results[name]=metric(ref,finite(out))
                for name,v in results.items():
                    aggregates[(tag,name)].append(v)
                    per_group[(tag,name,track["group"])].append(v)
            processed+=1
        print(f"Processed clips {processed}; skipped {skipped}",flush=True)
    if not processed:raise RuntimeError("No eligible clips")
    # Give each source group equal weight, regardless of number of files.
    summary={}
    for tag,name in aggregates:
        group_rows=[v for (t,n,g),v in per_group.items() if t==tag and n==name]
        metrics={}
        for key in group_rows[0][0]:
            group_means=np.array([np.mean([r[key] for r in v]) for v in group_rows])
            metrics[key]={"mean":float(group_means.mean()),"median":float(np.median(group_means)),"p90":float(np.quantile(group_means,.9))}
        summary.setdefault(tag,{})[name]={"clips":len(aggregates[tag,name]),"source_groups":len(group_rows),"metrics":metrics}
    report={"schema":1,"scope":"Historical local validation only; may have been seen during old training; no independent listening or test-set claim; offline 44.1k approximate outer OLA, no realtime auto-bypass","split_sha256":sha(args.split),"model_sha256":{k:sha(v) for k,v in models.items()},"release_weights_sha256":sha(models["release"].with_suffix(".onnx.data")),"torch_device":device,"ort_providers":providers,"clips_processed":processed,"clips_skipped":skipped,"seconds":time.perf_counter()-started,"conditions":["clean","8th-order zero-phase lowpass 12 kHz","8th-order zero-phase lowpass 16 kHz"],"summary":summary}
    args.output.parent.mkdir(parents=True,exist_ok=True)
    with args.output.open("x",encoding="utf-8") as f:json.dump(report,f,indent=2,ensure_ascii=False)
    print(json.dumps(summary,indent=2))
if __name__=="__main__":main()
