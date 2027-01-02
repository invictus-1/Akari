"""What a screen reader hears, and the keyboard alone: the real window on a desktop nobody sees, with the stand-in service. Windows'
own way to read a window (UI Automation) lists every control of every page, sets some of them, and the keys walk through the rest.

    python reader.py <akari.exe> <mock_service.exe> <folder>
"""
import ctypes, json, os, pathlib, subprocess, sys, time
from ctypes import wintypes as w

HERE = pathlib.Path(__file__).resolve()
if os.environ.get('ON_DESK') != '1':
    sys.path.insert(0, str(HERE.parents[2] / 'Security' / 'fast')); from desk import Desk
    sys.stdout.reconfigure(encoding='utf-8', errors='replace')
    d = Desk([sys.executable, str(HERE), *[os.path.abspath(a) for a in sys.argv[1:4]]], env={'ON_DESK': '1', 'PYTHONIOENCODING': 'utf-8'})
    code = d.wait(150); d.end(); print(d.text()); sys.exit(1 if code is None else code)

exe, mock, out = sys.argv[1:4]; out = pathlib.Path(out) / f'reader {os.getpid()}'; out.mkdir(parents=True)
u, k, g, V = ctypes.WinDLL('user32'), ctypes.WinDLL('kernel32'), ctypes.WinDLL('gdi32'), ctypes.c_void_p
u.SetProcessDpiAwarenessContext(V(-4))
for f in (u.GetDC, g.CreateCompatibleDC, g.CreateCompatibleBitmap): f.restype = V
bad = 0
def check(ok, what, more=''):
    global bad; bad += not ok; print('ok  ' if ok else 'FAIL', what, '' if ok else more, flush=True); return ok
def until(seconds, f):
    t = time.time()
    while time.time() - t < seconds:
        try:
            r = f()
            if r: return r
        except OSError: pass
        time.sleep(.1)
def window(pid):
    found = []
    @ctypes.WINFUNCTYPE(w.BOOL, w.HWND, w.LPARAM)
    def each(h, _):
        p = w.DWORD(); u.GetWindowThreadProcessId(V(h), ctypes.byref(p)); t = ctypes.create_unicode_buffer(99); u.GetWindowTextW(V(h), t, 99)
        if p.value == pid and t.value and u.IsWindowVisible(V(h)): found.append(h)
        return True
    u.EnumWindows(each, 0); return found[0] if found else None
def picture(name):
    time.sleep(.3); r = w.RECT(); u.GetClientRect(V(h), ctypes.byref(r)); a, b = r.right, r.bottom
    dc = u.GetDC(V(h)); mem = g.CreateCompatibleDC(V(dc)); bmp = g.CreateCompatibleBitmap(V(dc), a, b); g.SelectObject(V(mem), V(bmp)); g.BitBlt(V(mem), 0, 0, a, b, V(dc), 0, 0, 0x00CC0020)
    head, buf = (ctypes.c_uint32 * 10)(40, a, 2 ** 32 - b, 1 | 32 << 16), ctypes.create_string_buffer(a * b * 4); g.GetDIBits(V(mem), V(bmp), 0, b, buf, head, 0)
    from PIL import Image
    Image.frombuffer('RGB', (a, b), buf, 'raw', 'BGRX').save(out / f'{name}.png')
def ask(r):
    with open(env['AKARI_PIPE'], 'r+b', buffering=0) as f:
        f.write((json.dumps(r) + '\n').encode()); b = b''
        while not b.endswith(b'\n'): b += f.read(65536)
    return json.loads(b)
def config(): return ask({'cmd': 'state'})['config']

READER = r'''[Console]::InputEncoding = [Console]::OutputEncoding = New-Object Text.UTF8Encoding $false
Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes
$A = [Windows.Automation.AutomationElement]; $all = [Windows.Automation.Condition]::TrueCondition
$P = @{ on = [Windows.Automation.TogglePattern]; sel = [Windows.Automation.SelectionItemPattern]; val = [Windows.Automation.ValuePattern]; go = [Windows.Automation.InvokePattern] }
function Say($e) { $x = $null; $r = @{ name = $e.Current.Name; kind = $e.Current.ControlType.ProgrammaticName -replace '^ControlType\.'; focus = $e.Current.IsKeyboardFocusable; value = $null; on = $null }
  if ($e.TryGetCurrentPattern($P.val::Pattern, [ref]$x)) { $r.value = $x.Current.Value }
  if ($e.TryGetCurrentPattern($P.on::Pattern, [ref]$x)) { $r.on = "$($x.Current.ToggleState)" -eq 'On' }
  if ($e.TryGetCurrentPattern($P.sel::Pattern, [ref]$x)) { $r.on = $x.Current.IsSelected }
  $r }
while ($null -ne ($line = [Console]::In.ReadLine())) {
  try {
    $q = $line | ConvertFrom-Json; $root = $A::FromHandle([IntPtr][int64]$q.h)
    if ($q.do -eq 'read') { $r = @{ nodes = @(foreach ($e in $root.FindAll('Descendants', $all)) { Say $e }) } }
    elseif ($q.do -eq 'where') { $e = $root.FindFirst('Descendants', (New-Object Windows.Automation.PropertyCondition($A::HasKeyboardFocusProperty, $true))); $r = if ($e) { Say $e } else { @{ name = $null; kind = 'nowhere'; value = $null; on = $null; focus = $null } } }
    else {
      $e = @($root.FindAll('Descendants', (New-Object Windows.Automation.PropertyCondition($A::NameProperty, $q.name))) | Where-Object { $_.Current.ControlType.ProgrammaticName -eq "ControlType.$($q.kind)" })[0]; $x = $null; $r = @{ done = $true }
      if (!$e) { $r = @{ error = 'not there' } }
      elseif ($q.do -eq 'write') { $e.GetCurrentPattern($P.val::Pattern).SetValue($q.text) }
      elseif ($q.do -eq 'focus') { $e.SetFocus() }
      elseif ($e.TryGetCurrentPattern($P.sel::Pattern, [ref]$x)) { $x.Select() } elseif ($e.TryGetCurrentPattern($P.on::Pattern, [ref]$x)) { $x.Toggle() } elseif ($e.TryGetCurrentPattern($P.go::Pattern, [ref]$x)) { $x.Invoke() }
      else { $r = @{ error = 'nothing to press' } }
    }
  } catch { $r = @{ error = "$($_.Exception.Message)" } }
  [Console]::Out.WriteLine(($r | ConvertTo-Json -Compress -Depth 4)); [Console]::Out.Flush()
}'''
def tell(**q):
    reader.stdin.write(json.dumps({'h': h, **q}).encode() + b'\n'); reader.stdin.flush(); return json.loads(reader.stdout.readline().decode('utf-8-sig') or '{"error": "the reader ended"}')
def nodes(): return tell(do='read').get('nodes') or []
def has(name, kind, **more): return any(x['name'] == name and x['kind'] == kind and all(x[a] == b for a, b in more.items()) for x in nodes())
def tab_to(name):
    for _ in range(60):
        if where()['name'] == name: return True
        key('tab')
    return check(False, f'Tab reaches {name}')
def press(name, kind): r = tell(do='press', name=name, kind=kind); check('error' not in r, f'{name} can be pressed', r)

KEYS = {'tab': (9, 15, 0), 'left': (37, 75, 1), 'right': (39, 77, 1), 'up': (38, 72, 1), 'down': (40, 80, 1), 'space': (32, 57, 0), 'enter': (13, 28, 0), 'insert': (45, 82, 1), 'delete': (46, 83, 1), 'home': (36, 71, 1)}
def where():
    # No window is ever really in front on this desktop, and now and then Windows tells ours so. Then it is told the opposite; that real
    # keys in a real front window are never lost is reader-box.ps1's job.
    for _ in range(6):
        x = tell(do='where')
        if x['kind'] != 'nowhere': return x
        u.PostMessageW(V(h), 0x86, V(1), V(0)); u.PostMessageW(V(h), 0x7, V(0), V(0)); time.sleep(.15)
    return x
def key(name, times=1):
    for _ in range(times):
        vk, code, far = KEYS[name]; l = 1 | code << 16 | far << 24
        u.PostMessageW(V(h), 0x100, V(vk), V(l)); u.PostMessageW(V(h), 0x101, V(vk), V(l | 0xC0000000)); time.sleep(.12)

env = {**os.environ, 'AKARI_PIPE': rf'\\.\pipe\akari-reader-{os.getpid()}', 'APPDATA': str(out / 'roaming'), 'LOCALAPPDATA': str(out / 'local'), 'AKARI_PROBLEMS': str(out / 'log')}
prefs = out / 'roaming' / 'Akari' / 'ui.json'; prefs.parent.mkdir(parents=True); prefs.write_text(json.dumps({'theme': 'dark', 'page': 0, 'daily': False}), encoding='utf-8'); (out / 'log').mkdir()
(out / 'reader.ps1').write_text(READER, 'utf-8-sig')
service = subprocess.Popen([mock], env=env); app = reader = None
try:
    check(until(15, lambda: ask({'cmd': 'state'})), 'the stand-in answers'); ask({'cmd': 'problem', 'code': 42}); ask({'cmd': 'set_config', 'config': {'language': 'en', 'effect': 'static', 'brightness': 50}})
    app = subprocess.Popen([exe], env=env); check(until(30, lambda: window(app.pid)), 'the window opens'); h = window(app.pid)
    reader = subprocess.Popen(['powershell.exe', '-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', str(out / 'reader.ps1')], stdin=subprocess.PIPE, stdout=subprocess.PIPE, creationflags=0x08000000)
    check(until(25, lambda: len(nodes()) > 30), 'Windows reads the window'); time.sleep(1.5); everything, stops = {}, {}
    u.AttachThreadInput(k.GetCurrentThreadId(), u.GetWindowThreadProcessId(V(h), None), True); u.SetForegroundWindow(V(h)); u.SetFocus(V(h)); time.sleep(.3)
    for page in ('Lighting', 'Fans', 'Sensors', 'Devices', 'Settings', 'Problems'):
        press(page, 'TabItem'); check(until(5, lambda: has(page, 'TabItem', on=True)), f'{page} says it is the one'); time.sleep(.4); n = everything[page] = nodes()
        mute = [x for x in n if not (x['name'] or '').strip() and x['kind'] in ('Button', 'Slider', 'RadioButton', 'TabItem', 'Edit', 'CheckBox', 'Group')]
        check(len(n) > 15 and not mute, f'{page}: {len(n)} things, each with a name', mute)
        # Only what is scrolled into view can be listed; Tab brings the rest there, once around.
        way = []
        for _ in range(60):
            key('tab'); x = where()
            if x['kind'] == 'TabItem' and way: break
            way.append(x)
        stops[page] = way; names = [(x['kind'], x['name'], x['value']) for x in way]; check(len(way) < 60 and all((x['name'] or '').strip() for x in way), f'{page}: Tab goes once around, {len(way)} stops, each with a name', names); print('       ' + ' | '.join(f'{b} {c or ""}'.strip() for _, b, c in names))
        everything[page] = n + [x for x in way if x not in n]
    (out / 'heard.json').write_text(json.dumps(everything, ensure_ascii=False, indent=1), encoding='utf-8')
    for page, name, kind in (('Lighting', 'Purple', 'Button'), ('Lighting', 'Brightness', 'Slider'), ('Fans', 'Fan control', 'Button'), ('Fans', 'CPU curve', 'Group'), ('Settings', 'Hotaru 蛍', 'RadioButton'), ('Settings', '日本語', 'RadioButton')):
        check(any(x['name'] == name and x['kind'] == kind for x in everything[page]), f'{page} has {name}, a {kind}', sorted({(x['kind'], (x['name'] or '')[:30]) for x in everything[page]}))
    # A screen reader sets things.
    press('Lighting', 'TabItem'); time.sleep(.4); tab_to('Brightness'); tell(do='write', name='Brightness', kind='Slider', text='70')
    check(until(5, lambda: has('Brightness', 'Slider', value='70%')), 'the brightness can be set and is said as 70%', [x for x in nodes() if x['name'] == 'Brightness'])
    check(until(5, lambda: config()['brightness'] == 70), 'and the service has it')
    tab_to('Lights off'); press('Comet', 'RadioButton'); check(until(5, lambda: has('Comet', 'RadioButton', on=True)), 'an effect can be picked'); press('Lights off', 'Button')
    check(until(5, lambda: has('Lights off', 'Button', on=True)), 'the switch says it is on', [x for x in nodes() if x['name'] == 'Lights off']); press('Lights off', 'Button')
    # The keyboard alone.
    press('Lighting', 'TabItem'); tell(do='focus', name='Lighting', kind='Tab')
    for _ in range(40):
        if where()['kind'] == 'TabItem': break
        key('tab')
    x = where(); check(x.get('kind') == 'TabItem', 'Tab comes to the pages', x)
    key('home')
    key('down'); x = where(); check(x.get('name') == 'Fans', 'an arrow walks to Fans', x); check(has('Lighting', 'TabItem', on=True), 'and does not open it yet'); picture('1 keyboard on a page')
    key('space'); check(until(5, lambda: has('Fans', 'TabItem', on=True)), 'Space opens it')
    way = []
    for _ in range(9):
        key('tab'); x = where(); way.append((x.get('kind'), x.get('name')))
        if (x.get('name') or '').endswith('°C'): break
    check(way[-1][1] and way[-1][1].endswith('°C'), 'Tab reaches the curve', way); check(len(set(way)) == len(way), 'by one stop each', way)
    def points(): return [(x['name'], x['value']) for x in nodes() if x['kind'] == 'Slider' and x['name'].endswith('°C')]
    a = points(); key('right'); x = where(); check(x.get('name') == a[1][0], 'an arrow goes to the next point', (x, a))
    key('up', 3); b = points(); check(int(b[1][1][:-1]) == int(a[1][1][:-1]) + 3, 'up makes it three percent faster', (a, b)); picture('2 keyboard on the curve')
    key('insert'); d = points(); check(len(d) == len(a) + 1, 'Insert adds a point', d); x = where(); check(x.get('name') == d[2][0], 'and goes there', (x, d))
    key('delete'); check(points() == b, 'Delete takes it away again', points())
    key('home'); key('left', 2); key('down', 90); check(points()[0][1] == '20%', 'nothing goes under 20%', points())
    press('Lighting', 'TabItem'); time.sleep(.4); tab_to('Brightness'); x = where(); check(x['value'] == '70%', 'a slider says where it stands', x)
    key('right', 2); check(until(5, lambda: config()['brightness'] == 72), 'arrows move a slider'); picture('3 keyboard on a slider, scrolled to it')
    # A device can be left alone.
    press('Devices', 'TabItem'); time.sleep(.5); lit = [x for x in nodes() if x['name'].startswith('Akari lights this one') and x['on']]; check(len(lit) > 2, 'each device has a switch, and it is on', lit)
    one = lit[1]; press(one['name'], one['kind']); check(until(5, lambda: len(config()['left_alone']) == 1 and has(one['name'], one['kind'], on=False)), 'a device can be left alone', config()['left_alone']); picture('4 a device left alone')
    check(one['name'].split(': ')[1] in config()['left_alone'][0], 'the right one', config()['left_alone']); press(one['name'], one['kind']); check(until(5, lambda: config()['left_alone'] == [] and has(one['name'], one['kind'], on=True)), 'and be lit again')
    # At the top of Settings, where Akari is installed. Here it only pretends: the PC's own autostart stays as it is.
    press('Settings', 'TabItem'); time.sleep(.5); s = [x for x in nodes() if x['name'] == 'Start with Windows']
    if s:
        import winreg
        def run():
            try:
                with winreg.OpenKey(winreg.HKEY_CURRENT_USER, r'Software\Microsoft\Windows\CurrentVersion\Run') as k: return winreg.QueryValueEx(k, 'Akari')[0]
            except OSError: return None
        real, was = run(), s[0]['on']; press('Start with Windows', s[0]['kind'])
        check(until(5, lambda: has('Start with Windows', s[0]['kind'], on=not was)), 'starting with Windows can be switched'); check(run() == real, "and this PC's own autostart is untouched")
    # `--settings`, how Seikatsu opens them: in the open window, and in a new one.
    two = subprocess.run([exe, '--settings'], env=env, timeout=20); check(two.returncode == 0 and until(5, lambda: has('Settings', 'TabItem', on=True)), 'a second start with --settings shows them in the open window')
    press('Lighting', 'TabItem'); time.sleep(.4); app.kill(); app.wait(10); app = subprocess.Popen([exe, '--settings'], env=env); check(until(30, lambda: window(app.pid)), 'it opens again'); h = window(app.pid)
    check(until(10, lambda: has('Settings', 'TabItem', on=True)), 'and with --settings on that page')
finally:
    for p in (reader, app, service):
        if p: p.kill()
print(f'{bad} bad'); sys.exit(1 if bad else 0)
