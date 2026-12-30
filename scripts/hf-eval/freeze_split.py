"""Freeze a source-disjoint local retraining split; does not fetch, play or export audio."""
from pathlib import Path
import argparse, collections, hashlib, json, random
import soundfile as sf

def digest(path):
    h=hashlib.sha256()
    with path.open("rb") as f:
        for block in iter(lambda:f.read(2**20),b""):
            h.update(block)
    return h.hexdigest()

def partition(rows, seed=1337):
    parent={r["source"]:r["source"] for r in rows}
    def get(k):
        while parent[k]!=k:
            parent[k]=parent[parent[k]]
            k=parent[k]
        return k
    owners={}
    for r in rows:
        key=r["sha256"]
        if key in owners: parent[get(r["source"])]=get(owners[key])
        else: owners[key]=r["source"]
    groups=collections.defaultdict(list)
    seen=set()
    for r in rows:
        if r["sha256"] not in seen:
            groups[get(r["source"])].append(r)
            seen.add(r["sha256"])
    entities=list(sorted(groups))
    random.Random(seed).shuffle(entities)
    entities.sort(key=lambda k:sum(r["frames"] for r in groups[k]),reverse=True)
    total=sum(r["frames"] for v in groups.values() for r in v)
    proportions={"train":.8,"validation":.1,"test":.1}
    result={k:[] for k in proportions}; duration={k:0 for k in proportions}
    for group in entities:
        # Assign largest groups to the partition with greatest relative deficit.
        target=max(proportions,key=lambda k:(total*proportions[k]-duration[k])/(total*proportions[k]))
        for r in groups[group]:
            result[target].append(dict(r,group=group))
            duration[target]+=r["frames"]
    assert all(result.values()),"Not enough groups for a three-way split"
    for a in result:
        for b in result:
            if a==b:continue
            for field in ("group","source","sha256"):
                assert not ({r[field] for r in result[a]} & {r[field] for r in result[b]})
    return result

def main():
    p=argparse.ArgumentParser();p.add_argument("--corpus",type=Path,required=True);p.add_argument("--output",type=Path,required=True);p.add_argument("--seed",type=int,default=1337)
    args=p.parse_args(); corpus=args.corpus.resolve()
    manifest=corpus/"manifest.json"
    rows=json.loads(manifest.read_text(encoding="utf-8-sig"))
    mapping={}
    for row in rows:
        key=Path(row["file"]).stem
        if key in mapping:raise ValueError("Duplicate manifest stem: "+key)
        mapping[key]=row
    included=[];excluded=[]
    for path in sorted((corpus/"44k").glob("*.flac")):
        if not path.resolve().is_relative_to(corpus):raise ValueError("Outside corpus")
        row=mapping.get(path.stem)
        if not row or row.get("license")!="https://creativecommons.org/licenses/by/4.0/":
            excluded.append({"file":path.name,"reason":"missing or unsupported manifest license"});continue
        if not row.get("item"):raise ValueError("Missing source group")
        info=sf.info(path)
        if info.samplerate!=44100 or info.frames<8*44100 or info.channels!=2:
            excluded.append({"file":path.name,"reason":"unsupported audio format/length"});continue
        included.append({"file":str(path.relative_to(corpus)).replace("\\","/"),"source":row["item"],"license":row["license"],"frames":info.frames,"sha256":digest(path)})
    split=partition(included,args.seed)
    summary={k:{"files":len(v),"groups":len({r["group"] for r in v}),"hours":round(sum(r["frames"] for r in v)/44100/3600,4)} for k,v in split.items()}
    output={"schema":1,"seed":args.seed,"source_manifest_sha256":digest(manifest),"scope":"future retraining only; existing checkpoints may have seen held-out sources; archive item grouping, artist metadata unavailable","split":split,"summary":summary,"excluded":excluded,"exact_byte_duplicates":len(included)-sum(len(v) for v in split.values())}
    args.output.parent.mkdir(parents=True,exist_ok=True)
    with args.output.open("x",encoding="utf-8") as f:json.dump(output,f,indent=2,ensure_ascii=False)
    print(json.dumps({"summary":summary,"excluded":len(excluded),"exact_byte_duplicates":output["exact_byte_duplicates"]},indent=2))
if __name__=="__main__":main()
