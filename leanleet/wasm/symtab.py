import re,sys,struct
T,mods,out=sys.argv[1:4]
fn=re.compile(r'^LEAN_EXPORT (\w+\**) (\w+)\((.*)\)\{$')
dat=re.compile(r'^LEAN_EXPORT (?:const )?\w+\** (\w+)(?: = .*)?;$')
F={};D=set()
for m in open(mods):
    m=m.strip()
    if m.split('.')[0] not in ('Init','Std'): continue
    for l in open(f"{T}/c/{m.replace('.','/')}.c"):
        if not l.startswith('LEAN_EXPORT'): continue
        l=l.rstrip('\n')
        if g:=fn.match(l): F[g[2]]=f'{g[1]} {g[2]}({g[3]});'
        elif g:=dat.match(l): D.add(g[1])
# The interpreter asks for the boxed one first.
names=[n for n in F if not(n+'___boxed' in F)]+sorted(D-set(F))
def h(s):
    x=0xcbf29ce484222325
    for b in s.encode(): x=((x^b)*0x100000001b3)&(2**64-1)
    return x
H=sorted((h(n),n) for n in names); assert len({a for a,_ in H})==len(H)
with open(out,'w') as o:
    o.write('#include <lean/lean.h>\n#include <string.h>\n')
    for n in names: o.write((F[n] if n in F else f'extern char {n}[];')+'\n')
    o.write('static const uint64_t hashes[]={'+','.join(f'{a}u' for a,_ in H)+'};\nstatic void*const at[]={'+','.join(f'(void*){n}' for _,n in H)+'};\n')
    o.write('''void * leanleet_symbol(char const * s) {
  uint64_t x = 0xcbf29ce484222325u;
  for (; *s; s++) x = (x ^ (uint8_t) *s) * 0x100000001b3u;
  size_t lo = 0, hi = sizeof hashes / sizeof *hashes;
  while (lo < hi) { size_t m = (lo + hi) / 2; if (hashes[m] < x) lo = m + 1; else hi = m; }
  return lo < sizeof hashes / sizeof *hashes && hashes[lo] == x ? at[lo] : 0;
}
''')
print(len(F),'functions',len(D),'data',len(names),'in the table')
