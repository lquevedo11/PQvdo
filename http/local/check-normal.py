# Textual removal of only exact FRUKI_LOOPBACK_ONLY branches; other
# directives preserved. Not a compiler, but verifies no unguarded drift.
import re
from pathlib import Path
def omit(s):
    out=[]; stack=[]
    for line in s.splitlines(True):
        m=re.match(r'^\s*#\s*(if|ifdef|ifndef|else|elif|endif)\b(.*)',line)
        if m:
            op,arg=m.groups()
            if op in ('if','ifdef','ifndef'):
                exact=op=='if' and arg.strip()=='defined(FRUKI_LOOPBACK_ONLY)'
                stack.append([exact,False])
                if exact: continue
            elif op=='else':
                if stack[-1][0]: stack[-1][1]=True; continue
            elif op=='endif':
                if stack.pop()[0]: continue
        if any(x[0] and not x[1] for x in stack): continue
        out.append(line)
    return ''.join(out)
for f in ['Source/HTTP/WinHttp/winhttp_connection.cpp','Source/HTTP/WinHttp/winhttp_connection.h']:
    assert omit((Path('before')/f).read_text())==omit((Path('after')/f).read_text()), f
    print('PASS exact source without FRUKI_LOOPBACK_ONLY:', f)
