"""dupinの行(空白を詰めて40文字以上)と同じ行がHikidashiにあるかを探す. コメントも含める."""
import os, sys, re
from collections import defaultdict
EXT={'.rs','.ts','.js','.svelte','.css','.html','.py','.ps1','.sh','.cs','.toml','.md'}
SKIP={'node_modules','target','.git','dist','fixtures'}
def walk(r):
    for d,ds,fs in os.walk(r):
        ds[:]=[x for x in ds if x not in SKIP]
        for f in fs:
            if os.path.splitext(f)[1] in EXT: yield os.path.join(d,f)
def norm(l): return re.sub(r'\s+',' ',l.strip())
idx=defaultdict(set)
for p in walk(sys.argv[1]):
    for l in open(p,encoding='utf-8',errors='replace'):
        n=norm(l)
        if len(n)>=40: idx[n].add(os.path.relpath(p,sys.argv[1]))
hits=defaultdict(list)
for r in sys.argv[2:]:
    for p in walk(r):
        for i,l in enumerate(open(p,encoding='utf-8',errors='replace'),1):
            n=norm(l)
            if n in idx: hits[n].append(f'{os.path.relpath(p,r)}:{i}')
for n,locs in sorted(hits.items(), key=lambda x:-len(x[0])):
    print(len(n), repr(n[:160]), locs[:2], sorted(idx[n])[:1])
