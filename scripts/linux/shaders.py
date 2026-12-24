# compila shaders/replace com o dxc que DXC aponta, com as opções de apps/larp/build.rs
import os,re,subprocess,sys,shutil
from concurrent.futures import ThreadPoolExecutor
src,out=sys.argv[1:3]; os.makedirs(out,exist_ok=True)
P={'compute':'cs_6_6','pixel':'ps_6_6','vertex':'vs_6_6','mesh':'ms_6_6'}
B=os.environ['DXC']
def c(f):
    m=re.fullmatch(r'([0-9a-f]{16})\.(\w+)\.hlsl',f)
    if not m or m[2] not in P: return f'nome: {f}'
    o=os.path.join(out,f[:-5]+'.dxil')
    r=subprocess.run([B,'-nologo','-T',P[m[2]],'-E','main','-HV','2021','-O3','-Qstrip_reflect',os.path.join(src,f),'-Fo',o],capture_output=True,text=True)
    return None if r.returncode==0 and os.path.exists(o) else f'{f}: {r.stderr[-400:]}'
fs=sorted(os.listdir(src))
with ThreadPoolExecutor(3) as t: e=[x for x in t.map(c,[f for f in fs if f.endswith('.hlsl')]) if x]
for f in fs:
    if f.rsplit('.',1)[1] in('views','interface','cbvs','srvs','tsrvs','tuavs'): shutil.copy2(os.path.join(src,f),out)
print(len(os.listdir(out)), 'arquivos em', out)
if e: sys.exit('\n'.join(e))
