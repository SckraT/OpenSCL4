import os,subprocess as sp,time,tempfile,hashlib,dbus,sys,traceback
from pathlib import Path
from PIL import ImageGrab
home=Path(tempfile.mkdtemp())
out=Path('proof').resolve()
exe=Path('target/debug/openscl4').resolve()
digest=hashlib.sha256(exe.read_bytes()).hexdigest()
os.environ.update(HOME=str(home),XDG_CONFIG_HOME=str(home/'.config'),LANG='en_US.UTF-8',XDG_CURRENT_DESKTOP='LXQt',SLINT_BACKEND='winit-software',OPENSCL4_TEST_OPENER='virtual',OPENSCL4_TEST_DISCOVERY='A3005')
def run(*a):return sp.check_output(a,text=True,timeout=20).strip()
def start(*a,**kwargs):return sp.Popen(a,stdout=sp.DEVNULL,stderr=sp.DEVNULL,**kwargs)
wm=start("openbox","--sm-disable")
time.sleep(1.5)
print(run('wmctrl','-m'),run('xdotool','getdisplaygeometry'),[s.strip() for s in run('xdpyinfo').splitlines() if 'resolution:' in s])
bus=dbus.SessionBus()
status=dbus.Interface(bus.get_object("org.a11y.Bus","/org/a11y/bus"),"org.freedesktop.DBus.Properties")
status.Set("org.a11y.Status","IsEnabled",dbus.Boolean(True))
import pyatspi as at
desk=at.Registry.getDesktop(0)
def wait(fn,timeout=15):
    until=time.monotonic()+timeout
    while time.monotonic()<until:
        v=fn()
        if v:return v
        time.sleep(.15)
    raise RuntimeError(f'timeout at {fn.__code__.co_firstlineno}')
def window():
    return next((line.split()[0] for line in run('wmctrl','-lp').splitlines() if len(line.split())>=4 and (line.split()[2]==str(p.pid) or 'OpenSCL4' in line)),None)
def geom():
    return tuple(int(s.split(':')[-1]) for s in run('xwininfo','-id',w).splitlines() if any(k in s for k in ['Absolute upper-left X','Absolute upper-left Y','Width:','Height:']))
def size(width,height):
    if geom()[2:]!=(width,height):run('xdotool','windowsize',w,str(width),str(height))
    time.sleep(.4)
    if geom()[2:]!=(width,height):raise RuntimeError(('size',geom()))
def shot(name):
    x,y,a,b=geom()
    assert x>=0 and y>=0 and x+a<=2048 and y+b<=1400,(x,y,a,b)
    ImageGrab.grab(bbox=(x,y,x+a,y+b)).save(out/(name+'.png'))
def walk(n):
    yield n
    for c in n:
        if c:yield from walk(c)
def tree():
    return [(e.getRoleName(),e.name or '',e) for a in desk if a for e in walk(a)]
def names():
    return [n for r,n,e in tree() if n]
def node(word,role=None):
    return next((e for r,n,e in tree() if n==word and (role is None or r==role)),None)
def press(e):
    assert window()==w and int(run('xdotool','getactivewindow'))==int(w,16)
    x,y,a,b=e.queryComponent().getExtents(at.DESKTOP_COORDS)
    left,top,width,height=geom()
    cx=x+a//2
    cy=y+b//2
    assert a>0 and b>0 and left<=cx<left+width and top<=cy<top+height,(e.name,x,y,a,b,geom())
    run('xdotool','mousemove',str(cx),str(cy),'sleep','.08','click','1')
    time.sleep(.45)
def key(seq):
    assert window()==w and int(run('xdotool','getactivewindow'))==int(w,16)
    run('xdotool','key','--clearmodifiers',seq)
    time.sleep(.2)
def launch(lang,scale,theme):
    global w,p,config
    config=Path(tempfile.mkdtemp(dir=home))
    (config/'openscl4-config.toml').write_text(f'language = "{lang}"\ntheme = "{theme}"\ncontentScale = "{scale}"\ntray = false\ncloseToTray = false\n')
    assert hashlib.sha256(exe.read_bytes()).hexdigest()==digest
    p=start(str(exe),env=dict(os.environ,OPENSCL4_CONFIG_DIR=str(config),OPENSCL4_TEST_PROFILE_IMPORT_PATH=str(config/"import.json"),OPENSCL4_TEST_OPEN_URI_PATH=str(config/'uri.txt'),OPENSCL4_TEST_EXPORT_PATH=str(config/'demo.zip')))
    w=wait(window)
    run('xdotool','windowactivate',w)
    run('xdotool','windowmove',w,'40','45')
    time.sleep(2)
    print(lang,scale,theme,geom(),run('xdotool','getwindowname',w))
def close():
    run('wmctrl','-ic',w)
    assert p.wait(timeout=12)==0
    assert not window()
def select(name):
    size(1512,1062)
    item=wait(lambda:node(name,'page tab'))
    press(item)
    title=wait(lambda:run('xdotool','getwindowname',w).startswith(name))
    run('xdotool','mousemove','5','5')
def report(key):
    x,y,a,b=geom()
    assert window()==w and int(run('xdotool','getactivewindow'))==int(w,16)
    print(key,'size',a,b,'title',run('xdotool','getwindowname',w))
    lines=[]
    for r,n,e in tree():
        if not n or r in ['application','frame']:continue
        pos=e.queryComponent().getExtents(at.DESKTOP_COORDS)
        lines.append(f'{r} {n} @ {pos.x-x} {pos.y-y} {pos.width} {pos.height}')
    (out/(key+'.txt')).write_text('\n'.join(lines))
    shot(key)
pages=[('equalizer','Эквалайзер','Equalizer',1602),('settings','Настройки','Settings',1512),('devices','Мои устройства','My devices',1512),('diagnostics','Диагностика','Diagnostics',1512)]
def location(element):
    r=element.queryComponent().getExtents(at.DESKTOP_COORDS)
    return r.x-geom()[0],r.y-geom()[1],r.width,r.height
def frame(prefix,slug,width,height,before):
    size(width,height)
    label=f'{prefix}-{slug}-{width}'
    if before or (lang,scale,theme) in [('ru',100,'dark'),('en',125,'light')]:
        report(label)
    assert window()==w and int(run('xdotool','getactivewindow'))==int(w,16)
    if before:return
    visible=[]
    for role,name,e in tree():
        if role not in ('push button','toggle button','combo box','slider','check box','page tab','entry'):continue
        X,Y,W,H=location(e)
        if W<=0 or H<=0 or Y+H<=0 or Y>=height:continue
        assert X>=-1 and X+W<=width+1,(label,role,name,X,W)
        visible.append((role,name,e))
    def one(name,role):
        group=[e for r,n,e in visible if n==name and role==r]
        assert len(group)==1,(label,name,role,len(group))
        return group[0]
    if slug=='devices':
        one(tr('Добавить устройство','Add device'),'push button')
    if slug=='diagnostics':
        names=[tr('Пробы','Probes'),tr('Состояние','State'),tr('Заряд','Battery'),tr('Зарядка','Charging')]
        points=[location(node(n,'label')) for n in names]
        assert max(r[0] for r in points)-min(r[0] for r in points)<=2 and points[0][0]<width//3,(label,points)
        assert all(a[1]+a[3]<=b[1]+1 for a,b in zip(points,points[1:]))
        names=[n for r,n,e in tree() if r=='label']
        assert tr('Успешно','Succeeded') in names and names.count(tr('Ошибка','Failed'))==2,(label,names[-34:])
    if slug=='equalizer':
        if width<=1097:
            for n in [tr('Мои профили','My profiles'),tr('Импорт и экспорт','Import and export')]:
                assert location(one(n,'push button'))[1]<height//2
        if width>=1602:
            file=one(tr('Открыть файл','Open file'),'push button')
            assert location(file)[0]>width//2
    if slug=='settings':
        for name in (str(scale)+'%',tr('Тёмная','Dark') if theme=='dark' else tr('Светлая','Light')):
            assert one(name,'toggle button').getState().contains(at.STATE_PRESSED),(label,name)
    print('PASS native',label,height,len(visible))
def tr(ru,en):return ru if lang=='ru' else en
def suite(before):
    for slug,ru,en,large in pages:
        select(tr(ru,en))
        if slug=='diagnostics':
            press(wait(lambda:node(tr('Начать запись','Start capture'),'push button')))
            wait(lambda:node(tr('Сохранить ZIP','Save ZIP')),30)
        for width in [large,1097,800,1280,1640]:
            try:
                frame(f'{lang}-{scale}-{theme}',slug,width,600 if width==800 else 820 if width==1280 else 1062,before)
            except Exception:
                traceback.print_exc()
                problems.append((slug,width,lang,scale,theme))
                if len(problems)<=6:report('inspect-'+str(len(problems)))
problems=[]
before=os.environ.get('BASELINE')=='true'
for lang in ['ru','en']:
    for scale,theme in ([(100,'dark'),(125,'light')] if before else [(s,t) for s in [100,110,125] for t in ['dark','light']]):
        launch(lang,scale,theme)
        try:
            suite(before)
        finally:
            close()

assert not problems, problems
