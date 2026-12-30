#!/usr/bin/env python3
"""Build ui/src/lib/britain.json, the map of where saved routes are.

    python3 scripts/britain.py <folder> ui/src/lib/britain.json

The folder holds ne/ne_10m_land.geojson and ne/ne_10m_roads.geojson (Natural
Earth, public domain) and u/cities500.txt (GeoNames, CC BY 4.0).
"""
import json,sys
G=sys.argv[1]
W,E,S_,N=-6.6,2.0,49.8,56.0
def inside(p): return W<=p[0]<=E and S_<=p[1]<=N
def simp(pts,tol):
    if len(pts)<3: return pts
    k=0.62;a,b=pts[0],pts[-1];dx,dy=(b[0]-a[0])*k,b[1]-a[1];L=(dx*dx+dy*dy)**.5
    best,bi=0,0
    for i in range(1,len(pts)-1):
        px,py=(pts[i][0]-a[0])*k,pts[i][1]-a[1]
        d=abs(px*dy-py*dx)/L if L else (px*px+py*py)**.5
        if d>best:best,bi=d,i
    if best<=tol: return [a,b]
    return simp(pts[:bi+1],tol)[:-1]+simp(pts[bi:],tol)
r=lambda ps:[[round(x,3),round(y,3)] for x,y,*_ in ps]
sys.setrecursionlimit(9999)
land=json.load(open(f'{G}/ne/ne_10m_land.geojson'));coast=[]
for f in land['features']:
    g=f['geometry'];polys=g['coordinates'] if g['type']=='MultiPolygon' else [g['coordinates']]
    for p in polys:
        ring=p[0]
        if len(ring)>60000 or not any(inside(q) for q in ring): continue
        xs=[q[0] for q in ring]
        if max(xs)-min(xs)>12: continue  # the continent
        # Split the closed ring in two, so that it has ends to simplify between.
        h=len(ring)//2; s=simp(ring[:h+1],.003)[:-1]+simp(ring[h:],.003)
        if len(s)>4: coast.append(r(s))
roads=[]
for f in json.load(open(f'{G}/ne/ne_10m_roads.geojson'))['features']:
    g=f['geometry'];p=f['properties']
    if not g or p['type']!='Major Highway' : continue
    for L in (g['coordinates'] if g['type']=='MultiLineString' else [g['coordinates']]):
        x,y=L[0][:2]
        if inside((x,y)) and not(x>1.4 and y<51.08): roads.append(r(simp(L,.003)))
towns=[]
for l in open(f'{G}/u/cities500.txt',encoding='utf8'):
    c=l.rstrip('\n').split('\t')
    if c[8]=='GB' and c[7]!='PPLX' and int(c[14])>=500:
        p=(float(c[5]),float(c[4]))
        if inside(p): towns.append((c[1],round(p[0],3),round(p[1],3),int(c[14])))
towns.sort(key=lambda t:-t[3])
print(len(coast),sum(map(len,coast)),len(roads),sum(map(len,roads)),len(towns),towns[:12],file=sys.stderr)
json.dump({'coast':coast,'roads':roads,'towns':towns},open(sys.argv[2],'w'),ensure_ascii=False,separators=(',',':'))
