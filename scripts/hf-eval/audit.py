"""Local HF restoration audit. No network access, no waveform exports, no model updates."""
from __future__ import annotations
import argparse, collections, hashlib, json, random, time
from pathlib import Path

import numpy as np
import onnx
import onnxruntime as ort
import soundfile as sf
import torch
from onnx import numpy_helper

SR = 44100

def sha(path: Path) -> str:
    h = hashlib.sha256()
    with path.open("rb") as f:
        for data in iter(lambda: f.read(1 << 20), b""):
            h.update(data)
    return h.hexdigest()

def tensor_key(a):
    a = np.ascontiguousarray(a)
    return (str(a.dtype), tuple(a.shape), hashlib.sha256(a.tobytes()).hexdigest())

def inventory(corpus: Path, ood: Path):
    manifest = json.loads((corpus / "manifest.json").read_text(encoding="utf-8-sig"))
    records = {Path(row["file"]).stem: row for row in manifest}
    rows = []
    for path in sorted((corpus / "44k").glob("*.flac")):
        info = sf.info(path)
        row = records.get(path.stem)
        rows.append((path, info, row))
    eligible = [str(p) for p, i, r in rows if i.samplerate == SR and i.frames >= 8*SR]
    shuffled = list(eligible)
    random.Random(1337).shuffle(shuffled)
    nval = max(1, round(len(shuffled)*0.1))
    val, train = shuffled[:nval], shuffled[nval:]
    def sources(paths):
        return {records[Path(p).stem]["item"] for p in paths if Path(p).stem in records}
    train_groups, val_groups = sources(train), sources(val)
    ood_manifest = json.loads((ood / "manifest.json").read_text(encoding="utf-8-sig")) if (ood / "manifest.json").exists() else []
    ood_groups = {r["item"] for r in ood_manifest}
    actual_ood = [p for p in ood.rglob("*") if p.is_file() and p.suffix.lower() in {".flac",".wav",".mp3",".ogg",".m4a",".opus"}]
    return {
        "flac_count":len(rows), "hours":round(sum(i.duration for p,i,r in rows)/3600,4),
        "eligible":len(eligible), "manifest_records":len(manifest), "unmapped_flac":sum(r is None for p,i,r in rows),
        "licenses":dict(collections.Counter(r["license"] for r in manifest)),
        "source_groups":len({r["item"] for r in manifest}),
        "reconstructed_split_not_proven_historical":{"seed":1337,"train":len(train),"val":len(val),
            "actual_previous_validation_segments":8,"train_groups":len(train_groups),"val_groups":len(val_groups),
            "shared_groups":len(train_groups & val_groups),"exclusive_val_groups":len(val_groups-train_groups)},
        "ood_manifest_records":len(ood_manifest),"ood_source_groups":len(ood_groups),
        "ood_groups_overlapping_training_sources":len(ood_groups & train_groups), "ood_media_present":len(actual_ood),
        "independent_blind_set_ready":False,
    }

def model_info(path: Path):
    meta = onnx.load_model(path, load_external_data=False)
    ext = {e.value for t in meta.graph.initializer for e in t.external_data if e.key=="location"}
    external = []
    for loc in sorted(ext):
        p = (path.parent / loc).resolve()
        if not p.is_relative_to(path.parent.resolve()) or not p.is_file():
            raise ValueError("unsafe or missing ONNX external weight")
        external.append({"name":loc,"bytes":p.stat().st_size,"sha256":sha(p)})
    m = onnx.load_model(path, load_external_data=True)
    keys = collections.Counter(tensor_key(numpy_helper.to_array(t)) for t in m.graph.initializer
                               if t.data_type == onnx.TensorProto.FLOAT and np.prod(t.dims)>256)
    shapes = lambda values: [{"name":v.name,"shape":[d.dim_value or d.dim_param for d in v.type.tensor_type.shape.dim]} for v in values]
    result = {"file":path.name,"bytes":path.stat().st_size,"sha256":sha(path),"external":external,
              "input":shapes(m.graph.input),"output":shapes(m.graph.output),"float_initializers_gt256":sum(keys.values())}
    return result, keys

def checkpoint_keys(path):
    # Only local, user-owned checkpoints; weights_only prevents arbitrary pickle globals.
    checkpoint = torch.load(path,map_location="cpu",weights_only=True)
    weights = checkpoint.get("model",{})
    return collections.Counter(tensor_key(v.detach().cpu().numpy()) for v in weights.values()
                               if torch.is_tensor(v) and v.dtype==torch.float32 and v.numel()>256)

def match(a, b):
    return sum((a&b).values())

def fixtures(n=1024):
    t=np.arange(n,dtype=np.float64)/SR
    rng=np.random.default_rng(812)
    # Measurement signals, never played or saved as audio.
    low=np.stack([.1*np.sin(2*np.pi*1000*t),.1*np.sin(2*np.pi*1700*t)])
    hi=np.stack([.04*np.sin(2*np.pi*15000*t),.04*np.sin(2*np.pi*18000*t)])
    impulse=np.zeros((2,n));impulse[:,n//2]=.1
    return {k:np.asarray(v,dtype=np.float32) for k,v in {
        "silence":np.zeros((2,n)), "two_low_tones":low, "full_band_tones":low+hi,
        "impulse":impulse,"independent_noise":.02*rng.normal(size=(2,n)),
    }.items()}

def band_rms(x, lo, hi):
    f=np.fft.rfftfreq(x.shape[-1],1/SR)
    a=np.fft.rfft(x*np.hanning(x.shape[-1]),axis=-1)
    bins=(f>=lo)&(f<hi)
    return float(np.sqrt(np.mean(np.abs(a[...,bins])**2)))

def probe(path, provider, iters):
    options=ort.SessionOptions()
    options.execution_mode=ort.ExecutionMode.ORT_SEQUENTIAL
    options.enable_mem_pattern=False
    options.intra_op_num_threads=2
    options.inter_op_num_threads=1
    session=ort.InferenceSession(str(path),sess_options=options,
          providers=[provider,"CPUExecutionProvider"] if provider!="CPUExecutionProvider" else [provider])
    shape=session.get_inputs()[0].shape
    if shape!=[2,1024]:
        return {"status":"NOT_COMPARABLE_FIXED_STEREO_1024","input_shape":shape}
    def run(x): return session.run(None,{"wave":x})[0]
    results={}
    for label,x in fixtures().items():
        y=run(x)
        if y.shape!=x.shape or not np.isfinite(y).all():
            raise ValueError(f"invalid output on {label}")
        results[label]={"max_abs_output":float(np.max(np.abs(y))),"rms_error":float(np.sqrt(np.mean((y-x)**2))),
            "input_low_rms":band_rms(x,100,11000),"output_low_rms":band_rms(y,100,11000),
            "input_high_rms":band_rms(x,12000,20000),"output_high_rms":band_rms(y,12000,20000)}
    sample=fixtures()["full_band_tones"]
    for _ in range(5): run(sample)
    durations=[]
    for _ in range(iters):
        t=time.perf_counter();run(sample);durations.append((time.perf_counter()-t)*1000)
    q=lambda p:float(np.percentile(durations,p))
    hop_ms=512/SR*1000
    return {"status":"PASS_FINITE_SHAPE_ONLY","providers":session.get_providers(),"hop_ms":hop_ms,
            "p50_ms":q(50),"p95_ms":q(95),"max_ms":max(durations),"p95_below_hop":q(95)<hop_ms,
            "fixture_metrics":results,"scope":"Direct ONNX call only; not an end-to-end DSP or audio listening test"}

def main():
    p=argparse.ArgumentParser()
    p.add_argument("--training-root",type=Path,required=True)
    p.add_argument("--repo",type=Path,required=True)
    p.add_argument("--output",type=Path,required=True)
    p.add_argument("--iters",type=int,default=20)
    args=p.parse_args()
    if args.output.exists(): raise FileExistsError("choose a new report path")
    root=args.training_root.resolve()
    run=root/"runs"/"public-v1"
    release=args.repo.resolve()/"models"/"north-star-hf-44k.onnx"
    candidates={"release":release,"static":run/"north-star-hf-static.onnx",
                "fixed_dynamic":run/"north-star-hf-44k-fixed.onnx","original_dynamic":run/"north-star-hf-44k.onnx"}
    ckpts={n:run/(n+".pt") for n in ("north-star-public","adv_best","recon_best")}
    checkpoints={}
    for n,path in ckpts.items():
        keys=checkpoint_keys(path)
        checkpoints[n]=(keys,{"sha256":sha(path),"float_weights_gt256":sum(keys.values())})
    report={"dataset":inventory(root/"external"/"cc_corpus",root/"external"/"cc_ood"),
            "checkpoints":{n:v[1] for n,v in checkpoints.items()},"models":{}, "probe":{},
            "runtime":{"ort":ort.__version__,"providers":ort.get_available_providers()},
            "limitations":["Source group is archive-item identity, not proven artist identity.",
                           "Historical split reconstructed from present files, not original recorded list.",
                           "No blind-set media present means no independent listening-quality result.",
                           "Matching initializer content is evidence, not proof of complete export lineage."]}
    infos={}
    for n,path in candidates.items():
        info,keys=model_info(path);infos[n]=keys
        info["checkpoint_exact_tensor_matches"]={k:match(keys,v[0]) for k,v in checkpoints.items()}
        report["models"][n]=info
    report["release_static_exact_tensor_matches"]=match(infos["release"],infos["static"])
    for name in ("release","static"):
        report["probe"][name]={}
        for provider in ("CPUExecutionProvider","DmlExecutionProvider"):
            if provider not in ort.get_available_providers(): continue
            try: report["probe"][name][provider]=probe(candidates[name],provider,args.iters)
            except Exception as exc: report["probe"][name][provider]={"status":"FAILED","error":str(exc)[:300]}
    args.output.parent.mkdir(parents=True,exist_ok=True)
    args.output.write_text(json.dumps(report,indent=2,ensure_ascii=False),encoding="utf-8")
    print(json.dumps({"dataset":report["dataset"],"release_static_matches":report["release_static_exact_tensor_matches"],
                      "model_match":{n:i["checkpoint_exact_tensor_matches"] for n,i in report["models"].items()},
                      "probe":{n:{k:{x:y for x,y in v.items() if x!="fixture_metrics"} for k,v in d.items()} for n,d in report["probe"].items()}},indent=2))
if __name__=="__main__":
    main()
