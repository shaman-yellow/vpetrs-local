import argparse, tarfile, fcntl, json, os, re, shutil, subprocess, sys, tempfile, time, tomllib
from pathlib import Path
from layout import core_root
os.umask(0o077)
home=Path.home()
root=home/'.local/share/vpet-try'
data=root/'data'
mods=data/'mods'
target=mods/'zz_vpet_five'
state=root/'workshop-five'
launcher=Path(os.environ['VPET_MANAGER_SELF'])
packs={'idle':'3021039118','hug':'3060511588','fan':'3026538847','cat':'3027009109','guitar':'3133902323','maid':'3039535967'}
mark='five-v1'
def need(ok,msg):
    if not ok: raise ValueError(msg)
def libraries():
    libs=[home/p for p in ('.local/share/Steam','.steam/steam','.steam/root','.var/app/com.valvesoftware.Steam/.local/share/Steam')]
    for p in libs[:]:
        f=p/'steamapps/libraryfolders.vdf'
        if f.is_file():
            libs.extend(Path(i) for i in re.findall(r'"path"\s+"([^"]+)"',f.read_text(errors='replace')))
    paths=[p/'steamapps/workshop/content/1920960' for p in libs]
    if os.getenv('VPET_WORKSHOP'):paths.insert(0,Path(os.environ['VPET_WORKSHOP']).expanduser())
    paths.append(data/'extra-packs')
    return list(dict.fromkeys(p.resolve() for p in paths))
def fields(line):
    return {p.partition('#')[0].strip().lower():p.partition('#')[2].strip() for p in line.split(':|') if '#' in p}
def lines(s,tag):
    return [l.strip() for l in s.splitlines() if re.match('^'+tag+'(?:#|:\\||$)',l.strip(),re.I)]
def child(folder,name):
    matches=[f for f in folder.iterdir() if f.name.casefold()==name.casefold()]
    need(len(matches)==1,'missing or ambiguous folder: '+str(folder/name))
    return matches[0]
def info(key,folder,quiet=False):
    say = (lambda *a:None) if quiet else print
    tree=list(folder.rglob('*'))
    need(not any(p.is_symlink() for p in tree),'nested symlinks')
    need(not any(p.suffix.lower() in ('.dll','.exe','.so') for p in tree),'code plugin detected')
    files=[p for p in tree if p.is_file() and p.parent.name.lower()=='pet' and p.suffix.lower()=='.lps']
    need(files,'no pet/*.lps file')
    results=[]
    for p in sorted(files):
        s=p.read_text(encoding='utf-8-sig')
        rows=[l.strip() for l in s.splitlines() if l.strip() and not l.strip().startswith('//')]
        def preview(row):
            return ''.join(c if c.isprintable() else '?' for c in row[:220])
        headers=[row for row in rows if re.match(r'(?i)^pet(?:add|mod|load|extend)?(?:#|:\||$)',row)]
        say('  LPS',str(p),preview((headers or rows or ['<empty>'])[0]))
        known=(folder.name==packs[key] and p.name.casefold()=='vup.lps')
        if not known:
            need(len(headers)==1 and fields(headers[0]).get('pet','').casefold()=='vup','unrecognized pet target')
        # For the five curated vup.lps files we import only artwork and work rows.
        # A pack-specific header is not copied into the generated pet config.
        refs={fields(h)['path'].replace(chr(92),'/').strip('/') for h in headers or rows[:1] if fields(h).get('path')}
        for h in headers or rows[:1]:
            raw=fields(h).get('path','').replace(chr(92),'/')
            need(not raw.startswith('/') and ':' not in raw and '..' not in Path(raw).parts,'unsafe pet path')
        need(len(refs)<=1,'multiple animation roots')
        path=next(iter(refs),'vup')
        rel=Path(path)
        need(rel.parts,'empty animation path')
        d=p.parent
        if not refs and known and not any(t.name.casefold()=='vup' for t in d.iterdir()):
            dirs=[t for t in d.iterdir() if t.is_dir() and any(q.suffix.lower() in ('.png','.gif','.apng') for q in t.rglob('*'))]
            need(len(dirs)==1,'cannot identify animation root')
            d=dirs[0]
        else:
            for part in rel.parts:d=child(d,part)
        say('  Assets',d.name,', '.join(preview(x.name) for x in sorted(d.iterdir())[:8]) if d.is_dir() else '')
        need(d.is_dir(),'missing animation directory')
        media=[]
        for f in d.rglob('*'):
            if not f.is_file():continue
            if f.suffix.lower() in ('.png','.gif','.apng'):media.append(f)
            if f.name.lower()=='info.lps':
                for row in f.read_text(encoding='utf-8-sig').splitlines():
                    ref=fields(row).get('path','').replace(chr(92),'/')
                    need(not ref or (f.parent/ref).resolve().is_relative_to(d.resolve()),'external animation reference')
        need(media,'no supported media in '+str(d))
        jobs=lines(s,'work')
        if key=='maid':need(jobs,'No maid activity found')
        need(jobs or not any(re.match(r'(?i)^work',l) for l in rows),'unrecognized work syntax')
        need(not lines(s,'move'),'movement override needs separate review')
        say(f'{key:7} {packs[key]}  {len(media)} images, {len(jobs)} activities  {p}')
        for job in jobs:
            v=fields(job)
            need(v.get('graph') and v.get('name'),'activity lacks name or graph')
            say('        '+'  '.join(k+'='+v[k] for k in ('name','type','time','graph','levellimit','moneybase','strengthfood','strengthdrink','feeling','health','finishbonus') if k in v))
        if not jobs: say('        Animation only. Trigger not verified.')
        results.append((d,jobs,p.parent.parent))
    return results
# Use SteamCMD directly. Dedicated downloads never overwrite live pack files.
def steamcmd():
    override=os.getenv('VPET_STEAMCMD')
    if override:
        exe=Path(override).expanduser().resolve()
        need(os.access(exe,os.X_OK),'VPET_STEAMCMD is not executable')
        return exe
    for name in ('steamcmd','steamcmd.sh'):
        if exe:=shutil.which(name):return Path(exe).resolve()
    cmd=state/'tools/steamcmd.sh'
    if cmd.is_file():return cmd
    need(os.uname().machine=='x86_64','Install SteamCMD first on this architecture.')
    if not Path('/usr/lib/ld-linux.so.2').exists() and not Path('/lib/ld-linux.so.2').exists():
        print('Installing 32-bit SteamCMD dependencies...',flush=True)
        with open('/dev/tty') as tty:
            subprocess.run(['sudo','pacman','-S','--needed','lib32-glibc','lib32-gcc-libs'],stdin=tty,check=True)
    print('Fetching Valve SteamCMD bootstrap...',flush=True)
    with tempfile.TemporaryDirectory(dir=state) as tmp:
        archive=Path(tmp)/'steamcmd.tar.gz'
        subprocess.run(['curl','--proto','=https','-fLSs','--retry','3','--connect-timeout','20','--max-time','180','-o',archive,'https://steamcdn-a.akamaihd.net/client/installer/steamcmd_linux.tar.gz'],check=True)
        import tarfile
        tool=Path(tmp)/'tools'
        tool.mkdir()
        with tarfile.open(archive,'r:gz') as tar:
            tar.extractall(tool,filter='data')
        need((tool/'steamcmd.sh').is_file(),'Invalid SteamCMD bootstrap')
        (tool/'steamcmd.sh').chmod(0o700)
        tool.rename(cmd.parent)
    return cmd
def fetch(keys,login):
    if not keys:return {}
    exe=steamcmd()
    sandbox=state/'steam-home'
    sandbox.mkdir(exist_ok=True)
    account='anonymous'
    if login:
        with open('/dev/tty','r') as tty:
            print('Steam account name (not password): ',end='',flush=True)
            account=tty.readline().strip()
        need(re.fullmatch('[A-Za-z0-9_@.\\-]+',account),'Invalid account name')
    dest=Path(tempfile.mkdtemp(prefix='batch-',dir=state))
    app='1920960'
    args=[str(exe),'+@sSteamCmdForcePlatformType','windows','+force_install_dir',str(dest),'+login',account]
    for key in keys:args+=['+workshop_download_item',app,packs[key],'validate']
    args+=['+quit']
    print('SteamCMD: requesting '+', '.join(keys),flush=True)
    env=dict(os.environ,HOME=str(sandbox),XDG_DATA_HOME=str(sandbox/'.local/share'),XDG_CONFIG_HOME=str(sandbox/'.config'))
    rel=Path('steamapps/workshop/content')/app
    locations=[dest/rel,sandbox/'.local/share/Steam'/rel,sandbox/'.steam/steamcmd'/rel,sandbox/'Steam'/rel,state/'tools'/rel]
    def stamp(p):
        return max((f.stat().st_mtime_ns for f in p.rglob('*') if f.is_file()),default=0)
    before={(d,k):stamp(d/packs[k]) for d in locations[1:] for k in keys}
    with open('/dev/tty' if login else '/dev/null','r') as inp:
        r=subprocess.run(args,cwd=dest,env=env,stdin=inp,timeout=1200)
    if r.returncode: print('SteamCMD exit:',r.returncode,'Checking individual items.')
    done={}
    for k in keys:
        for d in locations:
            src=d/packs[k]
            if not src.is_dir() or src.is_symlink():continue
            if d!=locations[0] and stamp(src)<=before[d,k]:continue
            if not any(p.is_file() for p in src.rglob('*')):continue
            done[k]=src.resolve()
            break
    if not any(dest.iterdir()):dest.rmdir()
    missing=[k for k in keys if k not in done]
    if missing:
        print('No new files for:',', '.join(missing))
        if not login:print('If Steam requires an account, repeat with --login. No password argument is accepted.')
        else:print('Check Steam access to VPet (1920960), item availability and network.')
    return done

def inspect_farm():
    import collections,hashlib,zipfile
    item='3861624599'
    ap=argparse.ArgumentParser(prog='vpet-try.sh farm')
    ap.add_argument('action',choices=['inspect','refresh'],nargs='?',default='inspect')
    g=ap.add_mutually_exclusive_group()
    g.add_argument('--login',action='store_true')
    g.add_argument('--offline',action='store_true')
    a=ap.parse_args()
    need(not (a.offline and a.action=='refresh'),'refresh requires network access')
    state.mkdir(parents=True,exist_ok=True)
    with (state/'lock').open('a') as lock:
        fcntl.flock(lock,fcntl.LOCK_EX|fcntl.LOCK_NB)
        # Never add this code plugin to the installable data pack set.
        packs['farm']=item
        rel=Path('steamapps/workshop/content/1920960')/item
        batches=sorted(state.glob('batch-*/'+str(rel)),key=lambda p:p.stat().st_mtime_ns,reverse=True)
        candidates=[d/item for d in libraries()]+[p for p in batches if p.resolve().is_relative_to(state.resolve())]
        candidates += [state/p/rel for p in ('tools','steam-home/Steam','steam-home/.local/share/Steam','steam-home/.steam/steamcmd')]
        folder=next((p for p in candidates if p.is_dir() and not p.is_symlink() and any(p.iterdir())),None)
        if (folder is None or a.action=='refresh') and not a.offline:
            folder=fetch(['farm'],a.login).get('farm')
        need(folder is not None,'Farm not found. Try farm inspect --login or check Workshop item 3861624599.')
        need(not folder.is_symlink() and folder.name==item,'Unexpected farm folder')
        folder=folder.resolve()
        files=[]
        for p in folder.rglob('*'):
            need(not p.is_symlink(),'Unexpected symlink in package')
            if p.is_file():
                need(p.resolve().is_relative_to(folder),'Unexpected external file')
                files.append(p)
        need(files,'Empty farm package')
        counts=collections.Counter()
        manifest=[]
        hints=set()
        archives=[]
        kinds={'source':'.cs .csproj .sln .xaml .vb .fs .rs .lua .py .js .ts .cpp'.split(),
               'binary':'.dll .exe .so .wasm'.split(),
               'data':'.lps .json .csv .xml .yaml .yml .toml .db .sqlite .ini'.split(),
               'images':'.png .jpg .webp .gif .bmp .jpeg'.split(),
               'archive':'.zip .7z .rar .tar .gz'.split()}
        fingerprint=hashlib.sha256()
        for p in sorted(files):
            name=p.relative_to(folder).as_posix()
            ext=p.suffix.lower()
            group=next((k for k,v in kinds.items() if ext in v),'other')
            counts[group]+=1
            digest=hashlib.sha256()
            with p.open('rb') as stream:
                for buf in iter(lambda:stream.read(262144),b''):digest.update(buf)
            fingerprint.update(name.encode('utf-8','surrogateescape')+b'\0'+digest.digest())
            manifest.append(dict(path=name,kind=group,bytes=p.stat().st_size,sha256=digest.hexdigest()))
            if p.stat().st_size<2_000_000 and (group in ('data','source') or ext in ('.md','.txt','.url')):
                hints.update(re.findall(r'https://(?:github\.com|gitee\.com|gitlab\.com)/[\w.-]+/[\w.-]+',p.read_text(errors='replace'),re.I))
            if ext=='.zip' and p.stat().st_size<32_000_000:
                try:
                    with zipfile.ZipFile(p) as z:
                        archives.append(dict(path=name,entries=len(z.filelist),source_names=[i.filename for i in z.filelist if Path(i.filename).suffix.lower() in kinds['source']][:100]))
                except (zipfile.BadZipFile,OSError,ValueError):archives.append(dict(path=name,error='unreadable'))
        report=dict(app=1920960,item=int(item),sha256=fingerprint.hexdigest(),counts=dict(counts),
                    repository_hints=sorted(hints),zip_index=archives,files=manifest)
        out=root/'farm-report.json'
        with tempfile.NamedTemporaryFile(mode='w',dir=root,delete=False) as f:
            json.dump(report,f,indent=2)
        Path(f.name).replace(out)
        print('Farm inspected only. No plugin loaded. No pet restart.')
        print('Package:',ascii(str(folder)))
        print('Counts:',dict(counts))
        print('Source-like files:',counts['source'],' Binaries:',counts['binary'])
        for entry in [e for e in manifest if e['kind'] in ('source','binary','archive') or e['path'].lower().endswith(('info.lps','license','readme.md'))][:24]:
            print(entry['kind'],ascii(entry['path']),entry['bytes'],'bytes')
        if hints:print('Repository hints (unverified):',ascii(sorted(hints)[:10]))
        if archives:print('ZIP indexes included in report. No extraction.')
        print('Report:',out)

def sources(keys,refresh,login,offline):
    cache=state/'downloads.json'
    saved=json.loads(cache.read_text()) if cache.is_file() else {}
    src={}
    for k in keys:
        candidates=[d/packs[k] for d in libraries()]
        if k in saved:candidates.insert(0,Path(saved[k]))
        batches=sorted(state.glob('batch-*/steamapps/workshop/content/1920960/'+packs[k]),key=lambda p:p.stat().st_mtime_ns,reverse=True)
        candidates.extend(p for p in batches if p.resolve().is_relative_to(state.resolve()))
        location=next((p for p in candidates if p.is_dir() and not p.is_symlink() and any(p.iterdir())),None)
        if location:src[k]=location
    wanted=[k for k in keys if refresh or k not in src]
    if wanted and not offline:
        downloads=fetch(wanted,login)
        for k,path in downloads.items():
            try:info(k,path,quiet=True)
            except (OSError,ValueError) as e:
                src[k]=path
                continue
            saved[k]=str(path)
            src[k]=path
        if refresh:
            for k in wanted:
                if k not in downloads:src.pop(k,None)
        pending=state/'downloads.tmp'
        pending.write_text(json.dumps(saved))
        pending.replace(cache)
    return src
def discover(keys,src):
    found={}
    for k in keys:
        folder=src.get(k)
        if not folder:
            print(k,packs[k],'missing')
            continue
        try:found[k]=info(k,folder)
        except (OSError,ValueError) as e:
            print(k,'downloaded but skipped:',e)
            for f in sorted(folder.rglob('*')):
                if f.name.casefold()=='vup.lps' and f.is_file() and not f.is_symlink():
                    print('  Preview:',repr(f.read_bytes()[:500].decode('utf-8-sig','replace')))
    return found
def active():
    if not target.exists():return []
    need(not target.is_symlink() and (target/mark).is_file(),'Unmanaged directory: '+str(target))
    return json.loads((target/mark).read_text())['keys']
def core_text():
    cfg=tomllib.loads((root/'config.toml').read_text())
    need(cfg.get('pet',{}).get('pet_id','vup')=='vup','Only the original vup pet is supported')
    orig=core_root()
    pet=child(orig,'pet')
    base=child(pet,'vup.lps').read_text(encoding='utf-8-sig')
    need(lines(base,'pet') and lines(base,'work'),'Unrecognized core pet configuration')
    return base
def stage(folder,found):
    base=core_text()
    pet=folder/'pet'
    pet.mkdir(parents=True)
    jobs=[]
    maid_graphs=[]
    seen={fields(l).get('graph','').casefold() for l in lines(base,'work')}
    names={fields(l).get('name','').casefold() for l in lines(base,'work')}
    count=0
    for key,items in found.items():
        for d,rows,pack in items:
            count+=1
            alias=f'assets_{count:03}'
            (pet/alias).symlink_to(d,target_is_directory=True)
            # VPetRS merges image indexes, then the last LPS replaces the pet.
            (pet/f'{count:03}.lps').write_text('pet#vup:|path#'+alias+':|\n')
            for row in rows:
                f=fields(row)
                g=f['graph'].casefold()
                name=f['name'].casefold()
                need(g not in seen and name not in names,'Duplicate activity: '+name)
                if key=='maid':
                    need(re.fullmatch(r'[^\x00-\x1f]{1,160}',g),'Unsafe maid graph')
                    maid_graphs.append(g)
                seen.add(g);names.add(name);jobs.append(row)
            # Keep only native language resources, never global gameplay definitions.
            for lang in pack.iterdir():
                if lang.is_dir() and lang.name.lower()=='lang':
                    for l in lang.glob('*/*'):
                        if l.is_file() and l.suffix.lower()=='.lps':
                            out=folder/'lang'/l.parent.name/(alias+'_'+l.name)
                            out.parent.mkdir(parents=True,exist_ok=True)
                            out.symlink_to(l)
    (pet/'9999.lps').write_text(base.rstrip()+'\n'+'\n'.join(jobs)+'\n')
    if maid_graphs:(folder/'maid-graphs.txt').write_text('\n'.join(maid_graphs))
    (folder/mark).write_text(json.dumps(dict(keys=list(found),jobs=len(jobs))))
    return len(lines(base,'work')),len(jobs)
def ctl(cmd):
    env=dict(os.environ,VPET_CONFIG=str(root/'config.toml'),VPET_DATA_DIR=str(data),VPET_RUNTIME_DIR=str(root/'run'),VPET_SOCKET=str(root/'run/control.sock'),VPET_LOCK=str(root/'run/app.lock'))
    p=subprocess.run([root/'vpet-rs','ctl',cmd],env=env,capture_output=True,text=True,timeout=12)
    if p.returncode:
        if cmd=='status':return None
        raise ValueError(p.stderr or p.stdout or 'IPC failed')
    if cmd=='quit':return True
    x=json.loads(p.stdout)
    return x.get('data',x)
def stop():
    ctl('quit')
    with (root/'run/app.lock').open('a') as lock:
        for _ in range(150):
            try:
                fcntl.flock(lock,fcntl.LOCK_EX|fcntl.LOCK_NB)
                return
            except BlockingIOError:time.sleep(.1)
    raise ValueError('Timed out waiting for VPetRS to save and exit')
def start():
    subprocess.run(['bash',launcher,'start'],check=True)
    need(ctl('status') is not None,'No IPC after restart')
def change(keys,found):
    mods.mkdir(exist_ok=True)
    need(not (mods/'pet').exists() and not (mods/'info.lps').exists(),'The mods root is itself a pack')
    need(not target.is_symlink(),'Unmanaged symlink at destination')
    if keys:
        for other in mods.iterdir():
            if other!=target and (other/'pet').is_dir():
                raise ValueError('Existing pet pack needs a compatibility review: '+str(other))
    with tempfile.TemporaryDirectory(dir=state) as tmp:
        new=Path(tmp)/'new'
        if found:base,extra=stage(new,found)
        else:base,extra=len(lines(core_text(),'work')),0
        need((root/'vpet-rs').is_file() and launcher.is_file(),'Original launcher or binary missing')
        need(os.getenv('WAYLAND_DISPLAY'),'Run in the Hyprland session')
        live=ctl('status')
        if live is None:
            with (root/'run/app.lock').open('a') as lock:
                fcntl.flock(lock,fcntl.LOCK_EX|fcntl.LOCK_NB)
        else:stop()
        old=Path(tmp)/'old'
        replaced=False
        installed=False
        try:
            if target.exists():
                target.rename(old)
                replaced=True
            if found:
                new.rename(target)
                installed=True
            start()
            jobs=ctl('works')['works']
            need(len(jobs)==base+extra,f'Expected {base+extra} activities, got {len(jobs)}')
            print('Verified activity count:',len(jobs),'(base:',base,'added:',extra,')')
            for w in jobs[base:]:print(' +',w['kind'],w['name'],w['time_mins'],'min')
        except BaseException:
            print('Restoring previous pack selection.',file=sys.stderr)
            if installed:target.rename(new)
            if replaced:old.rename(target)
            if ctl('status') is not None:stop()
            if live is not None:start()
            raise
    print('Active:',', '.join(active()) or 'none')
def main():
    ap=argparse.ArgumentParser(prog='vpet-try.sh mods',description='Optional Workshop data for VPetRS 1.9')
    ap.add_argument('action',nargs='?',default='status',choices=['scan','install','add','set','remove','update','sync','off','status'])
    ap.add_argument('packs',nargs='*',help='idle hug fan cat guitar maid or all')
    ap.add_argument('--login',action='store_true',help='Use interactive SteamCMD login for downloads')
    ap.add_argument('--offline',action='store_true',help='Only use local files')
    a=ap.parse_intermixed_args()
    need(not (a.login and a.offline),'Conflicting options')
    need(root.is_dir() and (root/'vpet-rs').is_file(),'Run start first')
    need(a.action in ('install','add','set','remove') or not a.packs,'Unexpected pack names')
    if a.packs==['all']:a.packs=list(packs)
    need(set(a.packs)<=packs.keys(),'Choose from: '+' '.join(packs))
    state.mkdir(exist_ok=True)
    with (state/'lock').open('a') as lock:
        fcntl.flock(lock,fcntl.LOCK_EX|fcntl.LOCK_NB)
        prev=active()
        if a.action=='scan':
            discover(list(packs),sources(list(packs),False,False,True));return
        if a.action=='status':
            print('Active:',', '.join(prev) or 'none')
            if ctl('status') is not None:
                for w in ctl('works')['works']:print(w['kind'],w['name'],w['time_mins'],'min')
            return
        if a.action=='install':keys=prev+(a.packs or list(packs))
        elif a.action in ('update','sync'):
            need(prev,'No packs selected yet. Run mods install.')
            keys=prev
        elif a.action=='off':keys=[]
        else:
            need(a.packs,'Specify one or more pack names.')
            if a.action=='set':keys=a.packs
            elif a.action=='add':keys=prev+a.packs
            else:keys=[k for k in prev if k not in a.packs]
        keys=list(dict.fromkeys(keys))
        if not keys and not prev:print('Already off.');return
        if a.action in ('install','add') and prev==keys and (target/'pet').is_dir() and not any(p.is_symlink() and not p.exists() for p in (target/'pet').iterdir()):
            print('Already enabled:',', '.join(prev),'- use mods update to refresh.');return
        need(os.getenv('WAYLAND_DISPLAY'),'Run inside the Wayland session')
        need(not(a.action=='update' and a.offline),'Use sync --offline instead')
        src=sources(keys,a.action=='update',a.login,a.offline or a.action in ('off','remove'))
        found=discover(keys,src)
        missing=[k for k in keys if k not in found]
        if missing:
            print('Skipped:',', '.join(missing))
            need(a.action in ('install','add') and set(prev)<=found.keys() and set(found)-set(prev),
                 'No change to current selection. See diagnostics above.')
        change(list(found),found)
if __name__=='__main__':
    try:
        if os.environ.get('VPET_MANAGER_ACTION')=='farm':inspect_farm()
        else:main()
    except (OSError,ValueError,KeyError,tarfile.TarError,subprocess.SubprocessError) as e:
        sys.exit('Error: '+str(e))
