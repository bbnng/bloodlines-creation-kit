import sys,time,json,numpy as np,torch,torch.nn.functional as F
sys.path.insert(0,sys.argv[1]);from net import *
D=sys.argv[1]+"/data";out=sys.argv[2];steps=int(sys.argv[3]);C=int(sys.argv[4])
torch.manual_seed(1);torch.backends.cudnn.benchmark=True
def load(b,l):
    x=torch.from_numpy(np.fromfile(D+"/"+b,np.int16).reshape(-1,40)).cuda();return x,torch.from_numpy(np.fromfile(D+"/"+l,np.uint8)).cuda()
X,Y=load("libri_b.bin","libri_lab.bin");meta=json.load(open(D+"/libri_meta.json"))
spk=sorted({m["spk"] for m in meta});test=set(spk[::10]);print("held back",test)
sets=[(X,Y,[m for m in meta if m["spk"] not in test])]
if len(sys.argv)>5: # the game's voices, labelled by an earlier net
    gx,gy=load("game.bin",sys.argv[5]);gm=json.load(open(D+"/game_meta.json"));sets.append((gx,gy,[m for m in gm if not m["test"]]))
hold=[m for m in meta if m["spk"] in test]
L=400;net=Net(C).cuda();print(sum(p.numel() for p in net.parameters()),"numbers")
opt=torch.optim.AdamW(net.parameters(),3e-3,weight_decay=.02);sch=torch.optim.lr_scheduler.OneCycleLR(opt,3e-3,steps,pct_start=.15);sc=torch.amp.GradScaler()
def pick(s,B):
    X,Y,M=s;w=s_w[id(M)];i=torch.multinomial(w,B,True).cpu().numpy();at=np.array([M[k]["at"]+(np.random.randint(0,M[k]["n"]-L) if M[k]["n"]>L else 0) for k in i]);n=np.array([min(M[k]["n"],L) for k in i])
    ix=torch.arange(L).cuda()[None]+torch.from_numpy(at).cuda()[:,None];ok=torch.arange(L).cuda()[None]<torch.from_numpy(n).cuda()[:,None];ix=ix.clamp(max=len(X)-1)
    return torch.where(ok[...,None],X[ix].float()/8000,torch.tensor(-3.).cuda()).transpose(1,2),torch.where(ok,Y[ix],torch.tensor(255,dtype=torch.uint8).cuda()).long()
s_w={id(s[2]):torch.tensor([float(m["n"]) for m in s[2]]) for s in sets}
def check():
    net.eval();a=b=0;per=torch.zeros(41,2)
    with torch.no_grad():
        for m in hold:
            x=X[m["at"]:m["at"]+m["n"]].float().T[None]/8000;y=Y[m["at"]:m["at"]+m["n"]].long();p=net(x)[0].argmax(0);k=y<255;a+=(p[k]==y[k]).sum().item();b+=k.sum().item()
    net.train();return a/b
t0=time.time();net.train();run=0
for s in range(steps):
    B=64;parts=[pick(z,B//len(sets)) for z in sets];x=torch.cat([p[0] for p in parts]);y=torch.cat([p[1] for p in parts])
    x,y=augment(x,y)
    with torch.autocast("cuda",torch.float16):
        o=net(x,.1);l=F.cross_entropy(o.float(),y,ignore_index=255,label_smoothing=.05)
    opt.zero_grad(set_to_none=True);sc.scale(l).backward();sc.unscale_(opt);torch.nn.utils.clip_grad_norm_(net.parameters(),2.);sc.step(opt);sc.update();sch.step();run+=l.item() if s%50==49 else 0
    if s%1000==999 or s==steps-1:print(s+1,"loss %.3f"%l.item(),"right on new people %.4f"%check(),"%.0f s"%(time.time()-t0),flush=True);torch.save(net.state_dict(),out)
