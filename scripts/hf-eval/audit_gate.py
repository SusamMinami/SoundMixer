"""Measure existing Rust gate on controlled local validation, aggregate only."""
import argparse, collections, json, re
from pathlib import Path
import numpy as np
import scipy.signal as signal
import soundfile as sf
from compare_models import SR,N,HOP,frame_audio,make_ort,sha

def replay(gains, deficit=3., healthy=1., on=2, off=4):
    active=False;ds=hs=0;states=[]
    for value in gains:
        if value is not None and value>=deficit:ds+=1;hs=0
        elif value is not None and value<=healthy:hs+=1;ds=0
        if not active and ds>=on:active=True;ds=hs=0
        elif active and hs>=off:active=False;ds=hs=0
        states.append(active)
    return states

def probe_gain(x,y):
    freq=np.fft.rfftfreq(N,1/SR)
    def energies(s):
        e=np.abs(np.fft.rfft(s.mean(axis=0)))**2
        return float(e[(freq>=2000)&(freq<=8000)].sum()),float(e[(freq>=11000)&(freq<=20000)].sum())
    mid,hi=energies(x);_,ho=energies(y)
    if mid<1e-9:return None
    return 10*np.log10((ho+mid*1e-12)/(hi+mid*1e-12))

def main():
    p=argparse.ArgumentParser()
    p.add_argument("--training-root",type=Path,required=True);p.add_argument("--repo",type=Path,required=True)
    p.add_argument("--split",type=Path,required=True);p.add_argument("--output",type=Path,required=True);p.add_argument("--legacy-source",type=Path)
    a=p.parse_args();root=a.training_root.resolve();corpus=(root/"external"/"cc_corpus").resolve()
    if a.output.exists():raise FileExistsError(a.output)
    code=(a.legacy_source or a.repo/"crates"/"dsp-core"/"src"/"hf_neural.rs").read_text(encoding="utf-8-sig")
    expect={"PROBE_INTERVAL_SECONDS":.0625,"PROBE_DEFICIT_STREAK":2,"PROBE_HEALTHY_STREAK":4,"PROBE_DEFICIT_DB":3.,"PROBE_HEALTHY_DB":1.,"PROBE_MID_LOW_HZ":2000.,"PROBE_MID_HIGH_HZ":8000.,"PROBE_HF_LOW_HZ":11000.,"PROBE_HF_HIGH_HZ":20000.}
    for key,v in expect.items():
        m=re.search(r"const "+key+r"\s*:\s*\w+\s*=\s*([\d_.]+);",code)
        if m is None or float(m.group(1).replace("_",""))!=v:raise ValueError("Rust gate changed: "+key)
    interval=round(.0625*SR/HOP)
    frozen=json.loads(a.split.read_text(encoding="utf-8"))
    if sha(corpus/"manifest.json")!=frozen["source_manifest_sha256"]:raise ValueError("Manifest changed")
    model=a.repo/"models"/"north-star-hf-44k.onnx"
    infer,providers=make_ort(model)
    rows=collections.defaultdict(list)
    for row in frozen["split"]["validation"]:
        path=(corpus/row["file"]).resolve()
        if not path.is_relative_to(corpus) or sha(path)!=row["sha256"]:raise ValueError("Frozen file mismatch")
        with sf.SoundFile(path) as f:
            f.seek(max(0,(f.frames-2*SR)//2));ref=f.read(2*SR,dtype="float32",always_2d=True).T.copy()
        if ref.shape!=(2,2*SR) or np.sqrt(np.mean(ref**2))<1e-4:continue
        for name,fc in (("unmodified",None),("lowpass12k",12000),("lowpass16k",16000)):
            x=ref if fc is None else signal.sosfiltfilt(signal.butter(8,fc,fs=SR,output="sos"),ref,axis=-1).astype(np.float32)
            frames=frame_audio(x)
            selected=frames[np.arange(1,1+(len(x[0])-N)//HOP,interval)]
            outputs=infer(selected)
            gains=[probe_gain(i,o) for i,o in zip(selected,outputs)]
            for threshold in (3.,6.,9.,12.):
                states=replay(gains,threshold)
                rows[(name,threshold)].append((row["group"],any(states),float(np.mean(states)),next((i*.0625 for i,t in enumerate(states) if t),None)))
    summary={}
    for (c,t),v in rows.items():
        groups=collections.defaultdict(list)
        for g,activated,fraction,delay in v:groups[g].append((activated,fraction,delay))
        summary.setdefault(c,{})[str(t)]={"clips":len(v),"groups":len(groups),"activated_clips":sum(a for _,a,_,_ in v),"group_mean_active_fraction":float(np.mean([np.mean([x[1] for x in y]) for y in groups.values()]))}
    result={"scope":"Historical validation, same model, cold-start approximate probe only; not listening or Rust scheduling test; unmodified files may already be bandwidth-limited","model_sha256":sha(model),"rust_gate":expect,"providers":providers,"summary":summary}
    with a.output.open("x",encoding="utf-8") as f:json.dump(result,f,indent=2)
    print(json.dumps(summary,indent=2))
if __name__=="__main__":main()
