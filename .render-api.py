import pathlib,re,json,urllib.request as u,urllib.parse as p
key=re.search(r'^\s*key:\s*(\S+)',(pathlib.Path.home()/'.render/cli.yaml').read_text(),re.M)[1].strip('\"\'')
base='https://api.render.com/v1/services/srv-d6uqr0chg0os73f6bcm0'; out={}
def get(path):return json.load(u.urlopen(u.Request(base+path,headers={'Authorization':'Bearer '+key,'Accept':'application/json'}),timeout=30))
s=get(''); details=s.get('serviceDetails',{}); runtime=details.get('envSpecificDetails',{});out['rocksdb_build']='rocksdb' in str(runtime.get('buildCommand','')).lower();out['disk']=bool(details.get('disk')); out['source']=s.get('branch'); deployments=get('/deploys?limit=20');out['live']=[e['deploy']['commit']['id'][:12] for e in deployments if e['deploy']['status']=='live' and e['deploy'].get('commit')]; env={};cursor='';
while True:
 batch=get('/env-vars?limit=100'+('&cursor='+p.quote(cursor) if cursor else ''));env.update({e['envVar']['key']:e['envVar'].get('value','') for e in batch});
 if len(batch)<100:break
 cursor=batch[-1]['cursor']
db=p.urlsplit(env.get('DATABASE_URL',''));out.update(pg_url=db.scheme in ['postgres','postgresql'],matches_z_billing_db=(db.hostname or '').split('.')[0]=='dpg-d6uqnvndiees73clvhvg-a',cors_explicit=bool(env.get('CORS_ORIGINS','').strip()),data_dir=bool(env.get('DATA_DIR')));pathlib.Path('.render-baseline-safe.json').write_text(json.dumps(out))
