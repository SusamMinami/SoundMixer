"""Input-only spectral-edge detector candidates. Historical validation, no audio output."""
import argparse, collections, json, math
from pathlib import Path
import numpy as np
import scipy.signal as signal
import soundfile as sf
from compare_models import SR,N,HOP,frame_audio,sha

FREQ=np.fft.rfftfreq(N,1/SR)
EDGES=(8000,10000,12000,13000)
def features(x):
    # Sum independent channels to avoid phase cancellation; normalize all bands by bin count.
    e=(np.abs(np.fft.rfft(x,axis=-1))**2).mean(axis=0)
    def power(lo,hi):
        return float(e[(FREQ>=lo)&(FREQ<hi)].mean())
    mid=power(2000,8000)
    if mid<1e-9:return None
    floor=max(mid*1e-12,1e-12)
    def db(a,b):return 10*math.log10(max(a,floor)/max(b,floor))
    rows=[]
    for edge in EDGES:
        width=2000
        prev=power(edge-2*width,edge-width);pre=power(edge-width,edge)
        post=power(edge,edge+width);tail=power(edge+width,edge+2*width)
        rows.append((edge,db(pre,mid),db(pre,post),db(pre,post)-db(prev,pre),db(pre,tail)))
    return rows
def classify(f,drop,curve,tail,min_premid=-35):
    if f is None:return None
    return any(level>=min_premid and d>=drop and c>=curve and z>=tail for _,level,d,c,z in f)
def replay(values):
    active=False;ds=hs=0;output=[]
    for val in values:
        if val is True:ds+=1;hs=0
        else:hs+=1;ds=0
        if not active and ds>=2:active=True;ds=hs=0
        elif active and hs>=4:active=False;ds=hs=0
        output.append(active)
    return output

def evaluate(corpus,rows):
    results=collections.defaultdict(list)
    candidates={"loose":(6.,3.,12.),"balanced":(8.,5.,15.),"strict":(12.,6.,20.)}
    for row in rows:
        path=(corpus/row["file"]).resolve()
        if not path.is_relative_to(corpus) or sha(path)!=row["sha256"]:raise ValueError("Frozen file mismatch")
        with sf.SoundFile(path) as f:
            f.seek(max(0,(f.frames-2*SR)//2));ref=f.read(2*SR,dtype="float32",always_2d=True).T.copy()
        if ref.shape!=(2,2*SR) or np.sqrt(np.mean(ref**2))<1e-4:continue
        for name,fc in (("unmodified",None),("lowpass12k",12000),("lowpass16k",16000)):
            x=ref if fc is None else signal.sosfiltfilt(signal.butter(8,fc,fs=SR,output="sos"),ref,axis=-1).astype(np.float32)
            frames=frame_audio(x);selected=frames[np.arange(1,1+(len(x[0])-N)//HOP,round(.0625*SR/HOP))]
            f=[features(block) for block in selected]
            for label,params in candidates.items():
                states=replay([classify(v,*params) for v in f]);results[(name,label)].append((row["group"],any(states),float(np.mean(states))))
    summary={}
    for (name,label),v in results.items():
        groups=collections.defaultdict(list)
        for g,on,fraction in v:groups[g].append(fraction)
        summary.setdefault(name,{})[label]={"clips":len(v),"activated":sum(on for _,on,_ in v),"group_mean_active_fraction":float(np.mean([np.mean(x) for x in groups.values()]))}
    return summary

def main():
    p=argparse.ArgumentParser();p.add_argument("--training-root",type=Path,required=True);p.add_argument("--split",type=Path,required=True);p.add_argument("--output",type=Path,required=True)
    a=p.parse_args();corpus=(a.training_root/"external"/"cc_corpus").resolve();frozen=json.loads(a.split.read_text(encoding="utf-8"))
    if sha(corpus/"manifest.json")!=frozen["source_manifest_sha256"]:raise ValueError("Manifest changed")
    summary=evaluate(corpus,frozen["split"]["validation"])
    with a.output.open("x",encoding="utf-8") as f:json.dump({"scope":"Historical validation, no independent test claim","summary":summary},f,indent=2)
    print(json.dumps(summary,indent=2))
if __name__=="__main__":main()
