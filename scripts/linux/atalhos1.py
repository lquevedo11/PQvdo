# nomes em minusculas (o Linux diferencia maiusculas): um atalho por biblioteca e por cabecalho
import os,re,sys
R=os.environ["MSVC"]
libs=[R+"/vc/lib/native/lib/x64",R+"/sdkx64/c/um/x64",R+"/sdkx64/c/ucrt/x64"]
n=0
for d in libs:
    for f in os.listdir(d):
        if not f.lower().endswith((".lib",".obj")): continue
        for nm in {f.lower(), f.lower().replace(".lib",".Lib"), f}:
            t=R+"/lc/lib/"+nm
            if not os.path.lexists(t): os.symlink(d+"/"+f,t); n+=1
base=R+"/sdk/c/Include/10.0.28000.0"
# cabecalhos: cada include escrito com outra caixa vira atalho na mesma pasta
for sub in ("shared","um","ucrt","winrt"):
    root=base+"/"+sub
    for dp,dn,fn in os.walk(root):
        have=set(fn)
        for f in fn:
            l=f.lower()
            if l not in have and not os.path.lexists(dp+"/"+l): os.symlink(f,dp+"/"+l); n+=1
print("atalhos",n)
