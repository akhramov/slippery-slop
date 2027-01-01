# count, then for each: name length, name, size; then the contents
import sys,os,struct
root,listing,out=sys.argv[1:4]
names=sorted(l.strip() for l in open(listing))
head=b''.join(struct.pack('<HI',len(n),os.path.getsize(f'{root}/{n}'))+n.encode() for n in names)
with open(out,'wb') as o:
    o.write(struct.pack('<II',len(names),8+len(head))+head)
    for n in names: o.write(open(f'{root}/{n}','rb').read())
