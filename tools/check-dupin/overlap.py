"""2つのソースの集まりで, 同じトークン列(k個連続)が出る箇所を探す.

usage: overlap.py <dupin_dir> <hk_dir>... --k 40 --mode exact|norm
exact: 識別子もそのまま. norm: 識別子->I, 数->N, 文字列->S(名前を変えた写しも拾う).
"""
import os, re, sys, argparse, hashlib
from collections import defaultdict

CODE_EXT = {'.rs', '.ts', '.js', '.mjs', '.svelte', '.css', '.html', '.py', '.ps1', '.sh', '.cs', '.nu', '.wgsl', '.toml', '.vue'}
SKIP_DIRS = {'node_modules', 'target', '.git', 'dist', '.codex-loop', 'worktrees', 'fixtures'}
KW = set('''fn let mut pub use mod struct enum impl trait for while loop if else match return self Self super crate
const static as in ref move where type async await dyn true false None Some Ok Err function var new this class
export import from default def None True False and or not lambda try except finally with yield break continue'''.split())

TOK = re.compile(r'"(?:\\.|[^"\\])*"|\'(?:\\.|[^\'\\]){0,200}\'|`(?:\\.|[^`\\])*`|[A-Za-z_][A-Za-z0-9_]*|\d[\d_.xa-fA-F]*|\S')

def strip_comments(text, ext):
    if ext in {'.py', '.sh', '.toml', '.nu', '.ps1'}:
        return re.sub(r'(?m)#.*$', '', text)
    text = re.sub(r'/\*.*?\*/', ' ', text, flags=re.S)
    text = re.sub(r'<!--.*?-->', ' ', text, flags=re.S)
    return re.sub(r'(?m)(^|[^:"\'])//.*$', r'\1', text)

def tokens(path, mode):
    ext = os.path.splitext(path)[1]
    try:
        text = open(path, encoding='utf-8', errors='replace').read()
    except OSError:
        return []
    if len(text) > 400_000:
        return []
    text = strip_comments(text, ext)
    out = []
    for m in TOK.finditer(text):
        t = m.group(0)
        line = text.count('\n', 0, m.start()) + 1 if False else 0
        if mode == 'norm':
            if t[0] in '"\'`':
                t = 'S'
            elif t[0].isdigit():
                t = 'N'
            elif (t[0].isalpha() or t[0] == '_') and t not in KW:
                t = 'I'
        out.append((t, m.start()))
    return out, text

def files(root):
    for d, ds, fs in os.walk(root):
        ds[:] = [x for x in ds if x not in SKIP_DIRS]
        for f in fs:
            if os.path.splitext(f)[1] in CODE_EXT:
                yield os.path.join(d, f)

def grams(toks, k):
    vals = [t for t, _ in toks]
    for i in range(len(vals) - k + 1):
        yield i, hashlib.blake2b('\x00'.join(vals[i:i + k]).encode(), digest_size=8).digest()

def main():
    ap = argparse.ArgumentParser()
    ap.add_argument('dupin')
    ap.add_argument('hk', nargs='+')
    ap.add_argument('--k', type=int, default=40)
    ap.add_argument('--mode', default='exact')
    ap.add_argument('--show', type=int, default=30)
    a = ap.parse_args()

    index = defaultdict(set)
    nd = 0
    for p in files(a.dupin):
        r = tokens(p, a.mode)
        if not r:
            continue
        nd += 1
        for i, h in grams(r[0], a.k):
            index[h].add(os.path.relpath(p, a.dupin))
    nh = 0
    spans = []
    for root in a.hk:
        for p in files(root):
            r = tokens(p, a.mode)
            if not r:
                continue
            nh += 1
            toks, text = r
            hit = [None] * len(toks)
            for i, h in grams(toks, a.k):
                if h in index:
                    for j in range(i, i + a.k):
                        hit[j] = index[h]
            i = 0
            while i < len(toks):
                if hit[i] is None:
                    i += 1
                    continue
                j = i
                srcs = set()
                while j < len(toks) and hit[j] is not None:
                    srcs |= hit[j]
                    j += 1
                s, e = toks[i][1], toks[j - 1][1]
                spans.append((j - i, os.path.relpath(p, root), text.count('\n', 0, s) + 1,
                              text.count('\n', 0, e) + 1, sorted(srcs)[:3], text[s:e + 1][:300]))
                i = j
    spans.sort(reverse=True)
    print(f'mode={a.mode} k={a.k} dupin_files={nd} hk_files={nh} spans={len(spans)}')
    for n, f, l1, l2, srcs, snip in spans[:a.show]:
        print(f'--- {n} tokens  {f}:{l1}-{l2}  <- {srcs}')
        print('   ', snip.replace('\n', ' ')[:300])

if __name__ == '__main__':
    main()
