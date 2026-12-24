# The word list and the rules for other words, from the CMU dictionary.
import re,sys,collections,gzip,math,random
D,OUT=sys.argv[1],sys.argv[2]
P="sil aa ae ah ao aw ay b ch d dh eh er ey f g hh ih iy jh k l m n ng ow oy p r s sh t th uh uw v w y z zh ax".split()
ix={p:i for i,p in enumerate(P)}
code=lambda ph:"".join(chr(64+ix["ax" if p=="AH0" else re.sub(r"\d","",p).lower()]) for p in ph)   # one sign per sound: '@' + number
words=collections.OrderedDict()
for l in open(D+"/dict/cmudict.dict",encoding="utf-8"):
    l=l.split("#")[0].split()
    if not l:continue
    w=re.sub(r"\(\d+\)$","",l[0])
    if not re.fullmatch(r"[a-z']+",w):continue
    c=code(l[1:]);v=words.setdefault(w,[])
    if c not in v:v.append(c)
print(len(words),"words")
# ---- letters to sounds: align with EM, each letter 0..2 sounds
random.seed(1)
ent=[(w,v[0]) for w,v in words.items() if "'" not in w and len(w)>1 and len(v[0])<=2*len(w)]
cnt=collections.Counter()
for w,p in ent:
    for i,a in enumerate(w):
        j=int(i*len(p)/len(w))
        for k in (0,1,2):
            for q in range(max(0,j-1),min(len(p),j+2)):cnt[a,p[q:q+k]]+=1
def viterbi(w,p,sc):
    n,m=len(w),len(p);best=[[-1e9]*(m+1) for _ in range(n+1)];bk=[[0]*(m+1) for _ in range(n+1)];best[0][0]=0
    for i in range(n):
        for j in range(m+1):
            b=best[i][j]
            if b<-1e8:continue
            for k in (0,1,2):
                if j+k>m:break
                s=b+sc.get((w[i],p[j:j+k]),-14)
                if s>best[i+1][j+k]:best[i+1][j+k]=s;bk[i+1][j+k]=k
    if best[n][m]<-1e8:return None
    r=[];j=m
    for i in range(n,0,-1):k=bk[i][j];r.append(p[j-k:j]);j-=k
    return r[::-1]
for it in range(5):
    tot=collections.Counter()
    for (a,_),c in cnt.items():tot[a]+=c
    sc={k:math.log(c/tot[k[0]])-(1.5 if len(k[1])==2 else 0) for k,c in cnt.items()};cnt=collections.Counter();s=0
    for w,p in ent:
        r=viterbi(w,p,sc)
        if r:
            for a,b in zip(w,r):cnt[a,b]+=1
ali=[(w,viterbi(w,p,sc)) for w,p in ent];ali=[a for a in ali if a[1]]
random.shuffle(ali);test,train=ali[:4000],ali[4000:]
# contexts from narrow to wide: letters left and right
LAD=[(0,0),(0,1),(1,1),(1,2),(2,2),(2,3),(3,3),(3,4)]
def key(w,i,l,r):
    s="_"*4+w+"_"*5;i+=4;return s[i-l:i]+"|"+s[i:i+1+r]
def learn(data,least):
    tab=[collections.defaultdict(collections.Counter) for _ in LAD]
    for w,r in data:
        for i,p in enumerate(r):
            for t,(a,b) in zip(tab,LAD):t[key(w,i,a,b)][p]+=1
    rules={}
    def look(w_key_ctx):pass
    for n,t in enumerate(tab):
        a,b=LAD[n]
        for k,c in t.items():
            p,m=c.most_common(1)[0];s=sum(c.values())
            if n and (s<least or m/s<.5):continue
            # what a narrower rule says already is left out
            l,r=k.split("|");prev=None
            for q in range(n-1,-1,-1):
                x,y=LAD[q];kk=l[len(l)-x:]+"|"+r[:1+y]
                if kk in rules:prev=rules[kk];break
            if prev!=p:rules[k]=p
    return rules
def say(rules,w):
    o=""
    for i in range(len(w)):
        for a,b in reversed(LAD):
            k=key(w,i,a,b)
            if k in rules:o+=rules[k];break
    return o
def lev(a,b):
    d=list(range(len(b)+1))
    for i,x in enumerate(a,1):
        e=[i]
        for j,y in enumerate(b,1):e.append(min(d[j]+1,e[-1]+1,d[j-1]+(x!=y)))
        d=e
    return d[-1]
for least in (3,5,8):
    R=learn(train,least);e=n=g=0
    for w,r in test:
        p="".join(r);o=say(R,w);e+=lev(o,p);n+=len(p);g+=o==p
    print(least,len(R),"rules; words right %.3f, sounds wrong %.3f"%(g/len(test),e/n))
R=learn(ali,5)
w="".join(f"{k} {' '.join(v)}\n" for k,v in sorted(words.items()))
r="".join(f"{k} {v}\n" for k,v in sorted(R.items()))
for name,t in (("words",w),("rules",r)):
    b=gzip.compress(t.encode(),9,mtime=0);open(f"{OUT}/{name}.gz","wb").write(b);print(name,len(t),len(b))
for x in ("tzimisce","lacroix","camarilla","gimble","hengeyokai","primogen"):print(x,[P[ord(c)-64] for c in say(R,x)])
