import torch,torch.nn as nn,torch.nn.functional as F
DIL=[1,1,2,2,4,4,8,1]
class Block(nn.Module):
    def __init__(s,c,d):
        super().__init__();s.dw=nn.Conv1d(c,c,9,padding=4*d,dilation=d,groups=c);s.bn=nn.BatchNorm1d(c);s.a=nn.Conv1d(c,2*c,1);s.b=nn.Conv1d(2*c,c,1)
    def forward(s,x,drop=0.):
        return x+F.dropout(s.b(F.relu(s.a(s.bn(s.dw(x))))),drop,s.training)
class Net(nn.Module):
    def __init__(s,c=128,out=41):
        super().__init__();s.i=nn.Conv1d(40,c,5,padding=2);s.bl=nn.ModuleList(Block(c,d) for d in DIL);s.n=nn.BatchNorm1d(c);s.o=nn.Conv1d(c,out,1)
    def forward(s,x,drop=0.):
        x=F.relu(s.i(x))
        for b in s.bl:x=b(x,drop)
        return s.o(s.n(x))
def augment(x,y):
    # x: B,40,T ; y: B,T
    B,C,T=x.shape;dev=x.device;r=lambda a,b,*s:torch.rand(*(s or (B,)),device=dev)*(b-a)+a
    # faster, slower and other throats: both as one resampling
    st=r(.8,1.25);fw=r(.86,1.16);t=torch.linspace(-1,1,T,device=dev);c=torch.linspace(-1,1,C,device=dev)
    ct=(1-st.clamp(max=1))*r(-1,1)
    gx=(t[None]*st[:,None]).clamp(-1,1) if False else t[None]*st[:,None]+ct[:,None]
    gy=(c[None]+1)*fw[:,None]-1
    out=(gx<-1)|(gx>1)
    g=torch.stack([gx[:,None].expand(B,C,T),gy[:,:,None].expand(B,C,T)],-1)
    x=F.grid_sample(x[:,None],g,align_corners=True,padding_mode="border")[:,0]
    iy=((gx+1)/2*(T-1)).round().long().clamp(0,T-1);y=y.gather(1,iy).masked_fill(out,255)
    # another microphone
    k=torch.stack([torch.cos(c*3.14159*(i+1)/2+0) for i in range(4)]+[c],0)
    x=x+((torch.randn(B,5,device=dev)*.18)@k)[:,:,None]
    # cut off above, as on a telephone
    cut=torch.where(r(0,1)<.15,r(.55,.95),torch.full((B,),2.,device=dev))[:,None,None];x=torch.where((c[None,:,None]+1)/2>cut,x-1.5,x)
    # noise
    lv=torch.where(r(0,1)<.6,r(-2.2,-.45),torch.full((B,),-9.,device=dev))[:,None,None]
    nz=lv+((torch.randn(B,5,device=dev)*.15)@k)[:,:,None]+torch.randn_like(x)*.12
    x=torch.logaddexp(x*4,nz*4)/4
    # pauses made silent
    ga=torch.where(r(0,1)<.4,r(-2.2,-1.2),torch.full((B,),-9.,device=dev))[:,None,None]
    q=x.mean(1,keepdim=True)<ga;x=torch.where(q,x-1.5,x)
    # holes
    for _ in range(2):
        a=torch.randint(0,C,(B,),device=dev);w=torch.randint(0,7,(B,),device=dev);m=(torch.arange(C,device=dev)[None]>=a[:,None])&(torch.arange(C,device=dev)[None]<(a+w)[:,None]);x=x.masked_fill(m[:,:,None],-.7)
    x=x+r(-.12,.12)[:,None,None]
    return x.clamp(-3,1.5),y
