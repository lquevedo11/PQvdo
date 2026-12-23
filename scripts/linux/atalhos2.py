# todo #include escrito com outra caixa vira atalho para o arquivo real
import os,re,sys
R=os.environ["MSVC"]
base=R+"/sdk/c/Include/10.0.28000.0"
roots=[base+"/"+s for s in ("shared","um","ucrt","winrt")]
idx={}
for r in roots:
    for dp,dn,fn in os.walk(r):
        for f in fn: idx.setdefault(os.path.relpath(dp+"/"+f,r).replace("\\","/").lower(),(r,os.path.relpath(dp+"/"+f,r)))
want=set()
pat=re.compile(rb'^\s*#\s*include\s*[<"]([^>"]+)[>"]',re.M)
for r in roots+[R+"/vc/lib/native/include"]+sys.argv[1:]:
    for dp,dn,fn in os.walk(r):
        for f in fn:
            if f.lower().endswith((".h",".hpp",".idl",".c",".cpp",".inl","")):
                try: d=open(dp+"/"+f,"rb").read()
                except Exception: continue
                for m in pat.findall(d): want.add(m.decode("latin1").replace("\\","/"))
n=0
for w in want:
    k=w.lower()
    if k in idx:
        r,real=idx[k]
        if w!=real and not os.path.lexists(r+"/"+w):
            os.makedirs(os.path.dirname(r+"/"+w) or ".",exist_ok=True)
            os.symlink(os.path.relpath(r+"/"+real,os.path.dirname(r+"/"+w)),r+"/"+w); n+=1
print("mais atalhos",n)
