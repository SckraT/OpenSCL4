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

class _Actions690:
    def __init__(self, lang, empty=False):
        assert lang in ("ru", "en")
        self.lang = lang
        self.prefix = "action-" + lang + "-"
        self.done = self.tr("Готово", "Done")
        self.about_devices = self.tr("Мои устройства", "My devices")
        self.overview = self.tr("Обзор", "Overview")
        self.eq = self.tr("Эквалайзер", "Equalizer")
        self.presets = self.tr("Быстрые пресеты", "Quick presets")
        self.open_file = self.tr("Открыть файл", "Open file")
        self.band = self.tr("100 Гц, дБ", "100 Hz, dB")
        self.add = self.tr("Добавить устройство", "Add device")
        self.open = self.tr("Открыть", "Open")
        self.forget = self.tr("Забыть устройство", "Forget device")
        self.log = out / (self.prefix + ("empty" if empty else "steps") + ".log")
        # Never act on a normal profile or an app from another run. Examine only
        # named test settings of our own subprocess. Do not copy its environment to logs.
        if not __debug__:
            raise RuntimeError('Assertions are required for native UI validation')
        self.active()
        self.config = Path(config).resolve()
        sandbox = Path(home).resolve()
        assert self.config.parent == sandbox and Path(tempfile.gettempdir()).resolve() in sandbox.parents
        assert Path(f"/proc/{p.pid}/exe").resolve() == Path(exe).resolve()
        wanted = {
            "HOME": str(sandbox),
            "XDG_CONFIG_HOME": str(sandbox / ".config"),
            "OPENSCL4_CONFIG_DIR": str(self.config),
        }
        if empty:
            wanted["OPENSCL4_TEST_OPENER"] = "virtual-empty"
        else:
            wanted.update(OPENSCL4_TEST_OPENER="virtual",
                          OPENSCL4_TEST_PROFILE_IMPORT_PATH=str(self.config / "import.json"),
                          OPENSCL4_TEST_EXPORT_PATH=str(self.config / "demo.zip"))
        settings = Path(f"/proc/{p.pid}/environ").read_bytes().split(b"\0")
        for name, value in wanted.items():
            assert os.fsencode(name + "=" + value) in settings, ("unexpected test setting", name)
        self.app = wait(lambda: next((a for a in desk if a and a.get_process_id() == p.pid), None))
        self.line("session", "empty" if empty else "virtual A3954", lang, digest)

    def tr(self, ru, en):
        return ru if self.lang == "ru" else en

    def active(self):
        assert p.poll() is None and window() == w
        assert int(run("xdotool", "getactivewindow")) == int(w, 16)

    def line(self, *parts):
        print(self.lang, *parts, flush=True)
        with self.log.open("a", encoding="utf-8") as stream:
            print(*parts, file=stream)

    def all(self, role, name=None, scope=None):
        return [e for e in walk(scope if scope is not None else self.app)
                if e.getRoleName() == role and (name is None or e.name == name)]

    def one(self, role, name, scope=None, timeout=12):
        def match():
            found = self.all(role, name, scope)
            assert len(found) <= 1, ("ambiguous", role, name, len(found))
            return found[0] if found else None
        try:
            return wait(match, timeout)
        except RuntimeError as err:
            raise RuntimeError(("missing", role, name, geom())) from err

    def focus(self, role, name):
        def focused():
            el = self.one(role, name)
            return el if el.getState().contains(at.STATE_FOCUSED) else None
        self.active()
        item = wait(focused, 4)
        self.line("focused", role, name, geom()[2:])
        return item

    def click(self, name, role="push button", scope=None):
        item = self.one(role, name, scope)
        self.active()
        assert item.getState().contains(at.STATE_ENABLED), ("disabled", name)
        self.line("click", role, name)
        press(item)

    def title(self, expected):
        self.active()
        wait(lambda: run("xdotool", "getwindowname", w).startswith(expected))

    def page(self, name):
        self.active()
        size(1512, 1062)
        self.click(name, "page tab")
        self.title(name)
        run("xdotool", "mousemove", "5", "5")

    def proof(self, label):
        self.active()
        self.line("evidence", self.prefix + label, geom()[2:])
        report(self.prefix + label)

    def enter(self, name, value):
        self.click(name, "entry")
        self.focus("entry", name)
        key("ctrl+a")
        for char in value:
            assert char.isascii() and char.isalnum()
            key(char)
        self.read_entry(name, value)

    def read_entry(self, name, expected):
        def value():
            field = self.one("entry", name)
            return field.queryText().getText(0, -1)
        self.focus("entry", name)
        wait(lambda: value() == expected, 5)
        self.line("entry", name, expected)

    def band_value(self, expected):
        def confirmed():
            field = self.one("entry", self.band)
            raw = field.queryText().getText(0, -1).strip().replace(",", ".")
            return bool(raw) and float(raw) == expected
        time.sleep(1.0)
        self.click(self.band, "entry")
        self.focus("entry", self.band)
        try:
            wait(confirmed)
        except NotImplementedError:
            key("ctrl+a")
            key("ctrl+c")
            raw=sp.check_output(["xclip","-selection","clipboard","-o"],timeout=4).decode().strip().replace(",",".")
            assert float(raw)==expected
        self.line("confirmed EQ after settle", expected)

    def equalizer(self):
        import json
        self.page(self.eq)
        size(1602, 1062)
        self.enter(self.band, "3")
        size(800, 1062)
        self.read_entry(self.band, "3")
        self.proof("eq-draft-800")
        size(1602, 1062)
        self.read_entry(self.band, "3")
        key("Return")
        self.band_value(3)
        # Re-read after rebuilding the page, so an input draft cannot pass for a device value.
        self.page(self.overview)
        self.page(self.eq)
        self.band_value(3)
        profiles = [
            {"name": "Trial690", "volumeAdjustments": [1.6, -2.4, 3, 0, -1.5, 2.2, -3.8, 4.1]},
            {"name": "Second690", "volumeAdjustments": [-3, 1, 2, 4, -1, .5, -2.5, 3.5]},
        ]
        with (self.config / "import.json").open("x", encoding="utf-8") as fixture:
            json.dump(profiles, fixture)
        size(800, 1062)
        self.click(self.tr("Импорт и экспорт", "Import and export"))
        self.click(self.open_file)
        confirm = self.tr("Импортировать 2 профиля", "Import 2 profiles")
        self.one("push button", confirm)
        for width, height in ((1602, 1062), (800, 600)):
            size(width, height)
            for record in profiles:
                self.one("list item", record["name"])
            self.one("push button", confirm)
            self.proof("eq-preview-" + str(width))
        key("Escape")
        wait(lambda: not self.all("push button", confirm))
        self.focus("push button", self.open_file)
        key("Return")
        self.one("push button", confirm)
        size(1640, 1062)
        self.click(confirm)
        wait(lambda: not self.all("push button", confirm))
        # A transient toast repeats the inline status. Verify the actual imported rows too.
        wait(lambda: self.all("label", self.tr("Импортировано 2 профиля", "Imported 2 profiles")))
        for record in profiles:
            self.one("check box", record["name"])
        key("Escape")
        wait(lambda: not self.all("push button", self.done))
        self.focus("push button", self.open_file)
        self.proof("eq-imported-1640")

    def diagnostics(self):
        import json
        import tomllib
        import zipfile
        diagnostics = self.tr("Диагностика", "Diagnostics")
        start_capture = self.tr("Начать запись", "Start capture")
        self.page(diagnostics)
        self.one("push button", start_capture)
        self.proof("diagnostics-sidebar")
        self.click(self.tr("Скопировать логи", "Copy logs"))
        clipboard = sp.check_output(["xclip", "-selection", "clipboard", "-o"], timeout=4)
        assert clipboard.startswith(b"OpenSCL4 ") and b"linux" in clipboard.splitlines()[0]
        self.line("Copy logs returned the expected application and platform header")
        self.page(self.tr("Настройки", "Settings"))
        original = self.one("panel", self.tr("Масштаб содержимого", "Content scale"))
        assert len(self.all("toggle button", "100%", original)) == 1
        for percent in (110, 125, 100):
            value = str(percent) + "%"
            self.click(value, "toggle button")
            # AccessKit reports selected toggle buttons as PRESSED in AT-SPI.
            wait(lambda: self.one("toggle button", value).getState().contains(at.STATE_PRESSED))
            cfg = self.config / "openscl4-config.toml"
            def saved():
                if not cfg.is_file():
                    return False
                return tomllib.loads(cfg.read_text(encoding="utf-8")).get("contentScale", "100") == str(percent)
            wait(saved)
            self.line("live scale: pressed and saved", value)
            self.proof("settings-scale-" + str(percent))
        self.click(self.tr("Открыть диагностику", "Open diagnostics"))
        self.title(diagnostics)
        self.click(start_capture)
        save = self.tr("Сохранить ZIP", "Save ZIP")
        self.one("push button", save, timeout=40)
        note = self.tr("Заметка (необязательно)", "Note (optional)")
        heading = self.tr("Пробы", "Probes")
        probes = [self.tr("Состояние", "State"), self.tr("Заряд", "Battery"),
                  self.tr("Зарядка", "Charging")]
        for width in (1512, 800):
            size(width, 1062)
            bounds = [self.one("label", name).queryComponent().getExtents(at.DESKTOP_COORDS)
                      for name in [heading] + probes]
            x = [r.x - geom()[0] for r in bounds]
            assert max(x) - min(x) <= 2 and max(x) < width // 3, ("probe alignment", x)
            assert all(a.y + a.height <= b.y + 1 for a, b in zip(bounds, bounds[1:]))
            self.line("probe heading and rows, x", width, x)
        size(1512, 1062)
        # Some pyatspi versions omit the Text interface on this dynamically created entry.
        # Type a different part at each width, without refocusing. Check the exact complete
        # value in the saved manifest, regardless of which interfaces AT-SPI exposed.
        self.click(note, "entry")
        self.focus("entry", note)
        key("ctrl+a")
        marker = ""
        for width, height, part in ((1512, 1062, "check"), (800, 820, "68"), (1512, 1062, "5")):
            size(width, height)
            self.focus("entry", note)
            for char in part:
                key(char)
            marker += part
            try:
                self.read_entry(note, marker)
            except NotImplementedError:
                self.line("AT-SPI note Text unavailable; checking the saved manifest", width)
            if width == 800:
                self.proof("diagnostics-note-800")
        self.proof("diagnostics-review-1512")
        archive = self.config / "demo.zip"
        assert not archive.exists()
        self.click(save)
        wait(lambda: self.all("label", self.tr("Архив сохранён.", "The archive is saved.")))
        with zipfile.ZipFile(archive) as z:
            assert {"manifest.json", "frames.jsonl", "README.txt"} <= set(z.namelist())
            manifest = json.loads(z.read("manifest.json"))
        assert manifest["model"] == "A3954" and manifest["note"] == marker
        assert manifest["probeCount"] == 3 and manifest["frameCount"] > 0
        statuses = [probe["status"] for probe in manifest["probes"]]
        assert statuses == ["ok", "timeout", "timeout"], statuses
        assert all(manifest["redaction"][key] for key in ("serials", "addresses", "unreviewedResponses"))
        self.line("local archive: marker retained, redaction enabled, simulated probes", statuses)
        self.click(self.done)
        self.one("push button", start_capture)

    def count_devices(self, expected):
        wait(lambda: len(self.all("landmark")) == expected)
        assert len(self.all("push button", self.add)) == 1
        assert len(self.all("push button", self.open)) == int(expected > 0)
        assert len(self.all("push button", self.forget)) == max(0, expected - 1)
        self.line("device landmarks, add, open, forget", expected, 1, int(expected > 0), max(0, expected - 1))

    def devices(self):
        self.page(self.about_devices)
        self.count_devices(4)
        self.proof("devices-4")
        # Only the three explicitly named synthetic records are forgettable.
        # Scope the duplicate button names to the chosen card and verify the dialog text.
        for remaining, name in enumerate(("P20i / P25i / R50i · test", "Space One Pro · test",
                                          "Liberty 4 Pro · test")):
            card = self.one("landmark", name)
            self.click(self.forget, scope=card)
            self.one("label", self.tr("Забыть ", "Forget ") + name + "?")
            self.click(self.tr("Забыть", "Forget"))
            wait(lambda: not self.all("landmark", name))
            self.count_devices(3 - remaining)
            self.focus("push button", self.add)
        self.one("landmark", "Liberty 4 Pro")
        self.proof("devices-1-wide")
        size(800, 600)
        self.count_devices(1)
        self.proof("devices-1-narrow")
        self.click(self.open)
        self.title(self.overview)
        self.one("push button", self.tr("Изменить главный экран", "Edit device screen"))
        self.line("single device Open -> Overview")
        self.proof("devices-open-overview")


pages=[('equalizer','Эквалайзер','Equalizer',1602),('settings','Настройки','Settings',1512),('devices','Мои устройства','My devices',1512),('diagnostics','Диагностика','Diagnostics',1512)]
def frame(prefix,slug,width,height,before):
    size(width,height)
    label=f'{prefix}-{slug}-{width}'
    if before or (lang,scale,theme) in [('ru',100,'dark'),('en',125,'light')]:
        report(label)
    else:
        shot(label)
    assert window()==w and int(run('xdotool','getactivewindow'))==int(w,16)
    if before:return
    x,y=geom()[:2]
    def location(element):
        r=element.queryComponent().getExtents(at.DESKTOP_COORDS)
        return r.x-x,r.y-y,r.width,r.height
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
        if width==1512:
            from PIL import Image
            img=Image.open(out/(label+'.png')).convert('RGB')
            x0,y0,sw,sh=location(one(str(scale)+'%','toggle button'))
            patch=img.crop((x0,y0,x0+sw,y0+sh))
            fg,bg=('d4baff','231f29') if theme=='dark' else ('6740b4','ffffff')
            pixels={p:n for n,p in patch.getcolors(1000000)}
            def brightness(code):
                u=[x/255 for x in bytes.fromhex(code)]
                vals=[v/12.92 if v<=.04045 else ((v+.055)/1.055)**2.4 for v in u]
                return sum(c*k for c,k in zip(vals,[.2126,.7152,.0722]))+.05
            def delta(color):
                return sum(abs(x-y) for x,y in zip(color,bytes.fromhex(fg)))
            observed=min(pixels,key=delta)
            a,b=brightness(bytes(observed).hex()),brightness(bg)
            ratio=round(max(a,b)/min(a,b),2)
            print('rendered selection',label,bytes(observed).hex(),bg,'contrast',ratio)
            assert pixels.get(tuple(bytes.fromhex(bg)),0)>sw*sh//2 and ratio>=4.5 and delta(observed)<60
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

if not before:
    for lang in ['ru','en']:
        launch(lang,100,'dark')
        try:
            a=_Actions690(lang)
            for action in (a.equalizer,a.diagnostics,a.devices):
                try:
                    action()
                except Exception:
                    traceback.print_exc()
                    problems.append((action.__name__,lang))
                    report('stopped-'+action.__name__+'-'+lang)
                    key('Escape')
                    key('Escape')
        except Exception:
            traceback.print_exc()
            problems.append(('actions',lang))
            report('stopped-'+lang)
        finally:
            close()
assert not problems, problems
print('ALL PASSED',digest)
