import sys,json,re,random
D=sys.argv[1];rows=[l.rstrip("\n").split("|") for l in open(D+"/libri_b.txt")];meta=json.load(open(D+"/libri_meta.json"))
spk=sorted({m["spk"] for m in meta});test=set(spk[::10]);f=open(D+"/t_libri.list","w");g=open(D+"/t_free.list","w");k=0
for r,m in zip(rows,meta):
    if m["spk"] in test:
        k+=1
        f.write(r[0]+"|"+" ".join(w for a,b,w in m["words"] if w and w!="<unk>")+"\n")
        if k%3==0:g.write(r[0]+"|\n")
# the game's: text as written, and for some the text of another line
random.seed(3);P=[l.rstrip("\n").split("|") for l in open(D+"/game.pairs")]
def text(p):
    t=open(p,"rb").read().decode("latin-1");m=re.search(r"PLAINTEXT\s*\{(.*?)\n\}",t,re.S);return re.sub(r"\s+"," ",m[1].replace("|"," ")).strip().strip('"') if m else ""
P=[p for p in P if "/dlg/" in p[0]];random.shuffle(P);T=[(a,b,text(b)) for a,b in P]
open(D+"/t_game.list","w",encoding="utf-8").write("".join(f"{a}|{t}\n" for a,b,t in T if t))
W=T[:400];open(D+"/t_wrong.list","w",encoding="utf-8").write("".join(f"{W[i][0]}|{W[i-1][2]}\n" for i in range(400) if W[i-1][2]))
json.dump({a:b for a,b,t in T},open(D+"/t_game.json","w"))
