import sys,json,re,numpy as np
D=sys.argv[1]
def read(p):
    o={}
    for l in open(p,encoding="utf-8"):
        q=l.rstrip("\n").split("|");o[q[0]]=(int(q[1]),float(q[2]),[(w.split(":")[0],[(a,float(b),float(c)) for a,b,c in (x.split(",") for x in w.split(":")[1].split(";"))]) for w in q[3:]])
    return o
rows=[l.rstrip("\n").split("|") for l in open(D+"/libri_b.txt")];meta={r[0]:m for r,m in zip(rows,json.load(open(D+"/libri_meta.json")))}
def grid(ph,n):
    g=np.array(["sil"]*n,dtype="<U4")
    for p,a,b in ph:g[round(a*100):round(b*100)]=p
    return g
V={"p":"m","b":"m","m":"m","f":"f","v":"f","w":"w","uw":"w","ow":"w","uh":"w","ao":"w","oy":"w","sh":"S","ch":"S","jh":"S","zh":"S"}
r=read(D+"/t_libri.out");W=[];ok=n=0;good=0
for f,(by,fit,ws) in r.items():
    m=meta[f];ref=[w for w in m["words"] if w[2] and w[2]!="<unk>"];good+=by;hy=[w for w in ws if w[0]]
    if len(hy)==len(ref):
        for (t,s),(a,b,w) in zip(hy,ref):W+=[s[0][1]-a,s[-1][2]-b]
    g=grid([("sil" if p in("sil","sp","","spn") else p,a,b) for a,b,p in m["phones"]],m["n"]);h=grid([x for w in ws for x in w[1]],m["n"]);ok+=(g==h).sum();n+=m["n"]
W=np.abs(W);print("LIBRI by text %d/%d; word edges: middle %.0f ms, mean %.0f, within 50 ms %.1f%%, 100 ms %.1f%%; looks right %.3f"%(good,len(r),np.median(W)*1000,W.mean()*1000,(W<=.0501).mean()*100,(W<=.1001).mean()*100,ok/n))
r=read(D+"/t_free.out");ok=n=vo=0
for f,(by,fit,ws) in r.items():
    m=meta[f];g=grid([("sil" if p in("sil","sp","","spn") else p,a,b) for a,b,p in m["phones"]],m["n"]);h=grid([x for w in ws for x in w[1]],m["n"]);ok+=(g==h).sum();n+=m["n"]
    v=lambda x:np.array([V.get(q,"sil" if q=="sil" else "o") for q in x]);vo+=(v(g)==v(h)).sum()
print("without text: looks right %.3f, mouth class right %.3f"%(ok/n,vo/n))
r=read(D+"/t_game.out");q=read(D+"/t_wrong.out");pairs=json.load(open(D+"/t_game.json"))
F=np.array([v[1] for v in r.values()]);Q=np.array([v[1] for v in q.values()])
print("GAME fit right text: 1%% %.2f 5%% %.2f middle %.2f | wrong text: middle %.2f 95%% %.2f 99%% %.2f; by text %d/%d, wrong taken %d/%d"%(*np.percentile(F,[1,5,50]),*np.percentile(Q,[50,95,99]),sum(v[0] for v in r.values()),len(r),sum(v[0] for v in q.values()),len(q)))
W=[];same=0
for f,(by,fit,ws) in r.items():
    t=open(pairs[f],"rb").read().decode("latin-1");ref=[(w,float(a),float(b)) for w,a,b in re.findall(r"^WORD (\S+) ([\d.]+) ([\d.]+)",t,re.M)];hy=[w for w in ws if w[0]]
    n=lambda s:re.sub(r"[^a-z]","",s.lower())
    if [n(w[0]) for w in hy]==[n(w[0]) for w in ref]:
        same+=1
        for (x,s),(w,a,b) in zip(hy,ref):W+=[s[0][1]-a]
W=np.array(W);A=np.abs(W);print("against the game's own files (%d lines, same words): begin of words: middle %.0f ms apart, bias %.0f ms, within 100 ms %.1f%%, over 300 ms %.1f%%"%(same,np.median(A)*1000,np.median(W)*1000,(A<=.1).mean()*100,(A>.3).mean()*100))
