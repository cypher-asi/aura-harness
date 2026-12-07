import json,subprocess,pathlib, tempfile,os,shutil
c='/var/tmp/aura-harness-tmp/tmp.ulCqpvz2aE/cli_v2.41.1'; out=[]
with tempfile.TemporaryDirectory() as d:
 p=pathlib.Path(d)/'cli.yaml'; shutil.copy(os.environ.get('RENDER_CLI_CONFIG_PATH',pathlib.Path.home()/'.render/cli.yaml'),p); env=dict(os.environ,RENDER_CLI_CONFIG_PATH=str(p))
 def run(*a):return subprocess.run([c,*a],env=env,stdin=subprocess.DEVNULL,capture_output=True,timeout=40)
 for w in ['tea-d32e1tvdiees738mqdn0','tea-d32ehd7diees738n453g']:
  r=run('workspace','set',w,'-o','json'); s=run('services','-o','json'); data=json.loads(s.stdout) if s.returncode==0 else []; hits=[]
  def walk(a):
   if isinstance(a,list):
    for v in a:walk(v)
   if isinstance(a,dict):
    if 'billing' in str(a.get('name','')).lower() or 'z-billing' in str(a.get('repo','')).lower():hits.append({k:a.get(k) for k in ['name','id','repo','branch','type','suspended']})
    for v in a.values():walk(v)
  walk(data);out.append([w,r.returncode,s.returncode,len(data),hits,list(data[0]) if data and isinstance(data,list) else None])
pathlib.Path('.render-baseline-safe.json').write_text(json.dumps(out))
