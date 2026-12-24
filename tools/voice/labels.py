# Labels for every look: phone index per 10 ms. Also the words, for alignment tests.
import re,sys,json,numpy as np,os
D=sys.argv[1]
P="sil aa ae ah ao aw ay b ch d dh eh er ey f g hh ih iy jh k l m n ng ow oy p r s sh t th uh uw v w y z zh ax".split()
ix={p:i for i,p in enumerate(P)}
def tg(path):
    t=open(path,encoding="utf-8").read();tiers=t.split("item [")[2:]
    return [[(float(a),float(b),c) for a,b,c in re.findall(r'xmin = ([\d.]+)\s*xmax = ([\d.]+)\s*text = "(.*?)"',x[x.index("intervals:"):])] for x in tiers]
rows=[l.rstrip("\n").split("|") for l in open(D+"/libri_b.txt")]
total=sum(int(r[2]) for r in rows);lab=np.full(total,255,np.uint8);miss=0;meta=[]
for f,at,n in rows:
    at,n=int(at),int(n);u=os.path.basename(f)[:-5];s=u.split("-")
    part="dev-clean" if "dev-clean" in f else "test-clean"
    g=f"{D}/align/{part}/{s[0]}/{s[1]}/{u}.TextGrid"
    if not os.path.exists(g): miss+=1;continue
    words,phones=tg(g)
    t=(np.arange(n)+0.5)/100
    for a,b,p in phones:
        q=re.sub(r"\d","",p.lower())
        k=255 if q=="spn" else 0 if q in("sil","sp","") else ix["ax"] if p=="AH0" else ix[q]
        lab[at:at+n][(t>=a)&(t<b)]=k
    meta.append(dict(at=at,n=n,spk=s[0],words=words,phones=[(a,b,re.sub(r"\d","",p.lower()) if p!="AH0" else "ax") for a,b,p in phones]))
lab.tofile(D+"/libri_lab.bin");json.dump(meta,open(D+"/libri_meta.json","w"))
print(total/360000,"h",miss,"missing",(lab==255).mean(),np.bincount(lab[lab<255],minlength=len(P)))
