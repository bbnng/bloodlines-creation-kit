import sys,json,numpy as np,torch
sys.path.insert(0,sys.argv[1]);from net import *
D=sys.argv[1]+"/data";sd=torch.load(sys.argv[2],map_location="cpu");C=sd["i.bias"].shape[0];net=Net(C);net.load_state_dict(sd);net.eval()
out=bytearray();num=lambda n:out.extend(int(n).to_bytes(4,"little"));fl=lambda a:out.extend(np.asarray(a,np.float32).tobytes())
def rows(w):
    w=w.detach().numpy().reshape(w.shape[0],-1);s=np.abs(w).max(1).clip(1e-9)/127;fl(s);q=np.round(w/s[:,None]).astype(np.int8);out.extend(q.tobytes());return torch.tensor(q*s[:,None],dtype=torch.float32)
def bn(m):  # y=(x-mean)/sqrt(var+eps)*g+b
    k=m.weight/torch.sqrt(m.running_var+m.eps);return k,m.bias-m.running_mean*k
with torch.no_grad():
    num(C);num(len(net.bl))
    net.i.weight.copy_(rows(net.i.weight).view_as(net.i.weight));fl(net.i.bias)
    for b in net.bl:
        k,o=bn(b.bn);w=b.dw.weight*k[:,None,None];bi=b.dw.bias*k+o
        num(b.dw.dilation[0]);num(9);rows(w);fl(bi)
        for m in (b.a,b.b):m.weight.copy_(rows(m.weight).view_as(m.weight));fl(m.bias)
    k,o=bn(net.n);w=net.o.weight[:,:,0]*k[None];bi=net.o.bias+net.o.weight[:,:,0]@o
    rows(w);fl(bi)
meta=json.load(open(D+"/libri_meta.json"));Y=np.fromfile(D+"/libri_lab.bin",np.uint8);c=np.bincount(Y[Y<41],minlength=41)+1;fl(np.log(c/c.sum()))
P="sil aa ae ah ao aw ay b ch d dh eh er ey f g hh ih iy jh k l m n ng ow oy p r s sh t th uh uw v w y z zh ax".split();ix={p:i for i,p in enumerate(P)}
B=np.ones((41,41))*.3
for m in meta:
    s=[0 if p in("sil","sp","") else ix[p] for a,b,p in m["phones"] if p!="spn"]
    for a,b in zip(s,s[1:]):B[a,b]+=1
fl(np.log(B/B.sum(1,keepdims=True)));open(sys.argv[3],"wb").write(out);print(len(out),"bytes")
# a sample to compare with
X=np.fromfile(D+"/libri_b.bin",np.int16,count=40*300).reshape(-1,40)
with torch.no_grad():p=F.log_softmax(net(torch.tensor(X.T[None]/8000,dtype=torch.float32))[0],0).T.numpy()
np.concatenate([X.astype(np.float32).ravel()/8000,p.ravel()]).astype(np.float32).tofile(sys.argv[3]+".check")
