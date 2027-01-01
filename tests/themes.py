"""The themes in the real window, on a desktop nobody sees, with the stand-in service and a made-up settings folder.

    python themes.py <akari.exe> <mock_service.exe> <folder> click 524 1575 312 474 1540 588
        presses every theme card (first and last column, both rows) and "Light the devices to match" (the last two numbers)
    python themes.py <akari.exe> <mock_service.exe> <folder> hotaru
        pictures of one theme: the Lighting page with its effect, and Settings

The places are pixels at 150 %.
"""
import ctypes, os, pathlib, subprocess, sys, time
from ctypes import wintypes as w

HERE = pathlib.Path(__file__).resolve()
if os.environ.get('ON_DESK') != '1':
    sys.path.insert(0, str(HERE.parents[2] / 'Security' / 'fast')); from desk import Desk
    sys.stdout.reconfigure(encoding='utf-8', errors='replace')
    d = Desk([sys.executable, str(HERE), *[os.path.abspath(a) for a in sys.argv[1:4]], *sys.argv[4:]], env={'ON_DESK': '1', 'PYTHONIOENCODING': 'utf-8'})
    code = d.wait(100); d.end(); print(d.text()); sys.exit(1 if code is None else code)

exe, mock, out = sys.argv[1:4]; out = pathlib.Path(out); out.mkdir(parents=True, exist_ok=True)
u, g = ctypes.WinDLL('user32'), ctypes.WinDLL('gdi32'); V = ctypes.c_void_p
u.SetProcessDpiAwarenessContext(V(-4))
for f in (u.GetDC, g.CreateCompatibleDC, g.CreateCompatibleBitmap, g.GetStockObject): f.restype = V
bad = 0
def check(ok, what):
    global bad; bad += not ok; print('ok  ' if ok else 'FAIL', what, flush=True)
def until(seconds, f):
    t = time.time()
    while time.time() - t < seconds:
        if f(): return True
        time.sleep(.1)
    return False

def window(pid):
    found = []
    @ctypes.WINFUNCTYPE(w.BOOL, w.HWND, w.LPARAM)
    def each(h, _):
        p = w.DWORD(); u.GetWindowThreadProcessId(V(h), ctypes.byref(p))
        t = ctypes.create_unicode_buffer(99); u.GetWindowTextW(V(h), t, 99)
        if p.value == pid and t.value and u.IsWindowVisible(V(h)): found.append(h)
        return True
    u.EnumWindows(each, 0); return found[0] if found else None

def picture(h, name=None):
    """What stands in the window right now, without asking it to draw: how many of its points differ from the wiped colour, by quarter."""
    r = w.RECT(); u.GetClientRect(V(h), ctypes.byref(r)); a, b = r.right, r.bottom
    dc = u.GetDC(V(h)); mem = g.CreateCompatibleDC(V(dc)); bmp = g.CreateCompatibleBitmap(V(dc), a, b); g.SelectObject(V(mem), V(bmp))
    g.BitBlt(V(mem), 0, 0, a, b, V(dc), 0, 0, 0x00CC0020)
    head, buf = (ctypes.c_uint32 * 10)(40, a, 2 ** 32 - b, 1 | 32 << 16), ctypes.create_string_buffer(a * b * 4)
    g.GetDIBits(V(mem), V(bmp), 0, b, buf, head, 0); g.DeleteDC(V(mem)); g.DeleteObject(V(bmp)); u.ReleaseDC(V(h), V(dc))
    from PIL import Image
    i = Image.frombuffer('RGB', (a, b), buf, 'raw', 'BGRX')
    if name: i.save(out / f'{name}.png')
    white = i.convert('L').point(lambda v: 255 if v > 250 else 0)
    parts = [white.crop((x * a // 2, y * b // 2, (x + 1) * a // 2, (y + 1) * b // 2)) for y in (0, 1) for x in (0, 1)]
    return [round(1 - p.histogram()[255] / (p.width * p.height), 3) for p in parts]

def wipe(h):
    """Everything white, which the dark look never is over a whole quarter."""
    r = w.RECT(); u.GetClientRect(V(h), ctypes.byref(r)); dc = u.GetDC(V(h))
    u.FillRect(V(dc), ctypes.byref(r), V(g.GetStockObject(0))); u.ReleaseDC(V(h), V(dc)); g.GdiFlush()

env = {**os.environ, 'AKARI_PIPE': rf'\\.\pipe\window-comes-back-{os.getpid()}', 'APPDATA': str(out / 'roaming'), 'LOCALAPPDATA': str(out / 'local')}
import json
(out/'roaming'/'Akari').mkdir(parents=True,exist_ok=True); look=sys.argv[4]
if look!='click': (out/'roaming'/'Akari'/'ui.json').write_text(json.dumps({'theme':look,'page':0}),encoding='utf-8')
def ask(r):
    with open(env['AKARI_PIPE'],'r+b',buffering=0) as f:
        f.write((json.dumps(r)+'\n').encode()); b=b''
        while not b.endswith(b'\n'): b+=f.read(65536)
    return json.loads(b)
service = subprocess.Popen([mock], env=env); app = subprocess.Popen([exe], env=env)
try:
    check(until(30, lambda: window(app.pid)), 'the window opens'); h = window(app.pid)
    whole = lambda: min(picture(h)) > .95
    time.sleep(3)
    def click(x, y):
        for m in (0x200, 0x201, 0x202): u.PostMessageW(V(h), m, V(1 if m == 0x201 else 0), V(y << 16 | x)); time.sleep(.15)
    if look!='click':
        ask({'cmd':'set_config','config':{'effect':look if look not in('dark','light') else 'aurora'}}); time.sleep(3.5); picture(h,look+'-light')
        click(105,395); time.sleep(1.5); picture(h,look+'-settings')
    else:
        click(105,395); time.sleep(1); picture(h,'before')
        saved=lambda: json.loads((out/'roaming'/'Akari'/'ui.json').read_text(encoding='utf-8')).get('theme')
        effect=lambda: ask({'cmd':'state'})['config']['effect']
        x0,x1,y0,y1=[int(v) for v in sys.argv[5:9]]
        names=['dark','light','hotaru','yoake','tsukiyo','momiji','shinkai','hanabi','sakura','chochin']
        for n in range(9,-1,-1):
            click(round(x0+(x1-x0)*(n%5)/4), y0 if n<5 else y1); time.sleep(.5); check(saved()==names[n], f'the card {names[n]} is used and kept: {saved()}')
        check(effect()=='static','the lights were left alone: '+effect())
        click(round(x0+(x1-x0)*2/4),y0); time.sleep(.8); picture(h,'button')
        click(int(sys.argv[9]),int(sys.argv[10])); time.sleep(1); check(effect()=='hotaru','the button lights the devices: '+effect()); time.sleep(2.5); picture(h,'after')
finally:
    app.kill(); service.kill()
print(f'{bad} bad'); sys.exit(1 if bad else 0)
