"""Every page in every language, in the real window, on a desktop nobody sees, with the stand-in service. The language is changed while
the window is open, as a choice in another window or in the file would be. The pictures stay, to be looked at.

    python languages.py <akari.exe> <mock_service.exe> <folder> [all]

"all" adds the lower halves of the long pages.

The places are pixels at 150 %.
"""
import ctypes, json, os, pathlib, subprocess, sys, time
from ctypes import wintypes as w

HERE = pathlib.Path(__file__).resolve()
if os.environ.get('ON_DESK') != '1':
    sys.path.insert(0, str(HERE.parents[2] / 'Security' / 'fast')); from desk import Desk
    sys.stdout.reconfigure(encoding='utf-8', errors='replace')
    d = Desk([sys.executable, str(HERE), *[os.path.abspath(a) for a in sys.argv[1:4]], *sys.argv[4:]], env={'ON_DESK': '1', 'PYTHONIOENCODING': 'utf-8'})
    code = d.wait(170); d.end(); print(d.text()); sys.exit(1 if code is None else code)

exe, mock, out = sys.argv[1:4]; out = pathlib.Path(out) / f'languages {os.getpid()}'; out.mkdir(parents=True)
u, g = ctypes.WinDLL('user32'), ctypes.WinDLL('gdi32'); V = ctypes.c_void_p
u.SetProcessDpiAwarenessContext(V(-4))
for f in (u.GetDC, g.CreateCompatibleDC, g.CreateCompatibleBitmap): f.restype = V
bad = 0
def check(ok, what):
    global bad; bad += not ok; print('ok  ' if ok else 'FAIL', what, flush=True)
def until(seconds, f):
    t = time.time()
    while time.time() - t < seconds:
        try:
            if f(): return True
        except OSError: pass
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
def picture(name):
    time.sleep(.45); r = w.RECT(); u.GetClientRect(V(h), ctypes.byref(r)); a, b = r.right, r.bottom
    dc = u.GetDC(V(h)); mem = g.CreateCompatibleDC(V(dc)); bmp = g.CreateCompatibleBitmap(V(dc), a, b); g.SelectObject(V(mem), V(bmp))
    g.BitBlt(V(mem), 0, 0, a, b, V(dc), 0, 0, 0x00CC0020)
    head, buf = (ctypes.c_uint32 * 10)(40, a, 2 ** 32 - b, 1 | 32 << 16), ctypes.create_string_buffer(a * b * 4)
    g.GetDIBits(V(mem), V(bmp), 0, b, buf, head, 0); g.DeleteDC(V(mem)); g.DeleteObject(V(bmp)); u.ReleaseDC(V(h), V(dc))
    from PIL import Image
    i = Image.frombuffer('RGB', (a, b), buf, 'raw', 'BGRX'); i.save(out / f'{name}.png'); return i
def click(x, y):
    for m in (0x200, 0x201, 0x202): u.PostMessageW(V(h), m, V(1 if m == 0x201 else 0), V(y << 16 | x)); time.sleep(.15)
def ask(r):
    with open(env['AKARI_PIPE'], 'r+b', buffering=0) as f:
        f.write((json.dumps(r) + '\n').encode()); b = b''
        while not b.endswith(b'\n'): b += f.read(65536)
    return json.loads(b)

def wheel(n): u.PostMessageW(V(h), 0x200, V(0), V(700 << 16 | 1100)); r = w.RECT(); u.GetWindowRect(V(h), ctypes.byref(r)); u.PostMessageW(V(h), 0x20A, V((n * 120 & 0xFFFF) << 16), V((r.top + 700) << 16 | (r.left + 1100) & 0xFFFF)); time.sleep(.02)

env = {**os.environ, 'AKARI_PIPE': rf'\\.\pipe\akari-languages-{os.getpid()}', 'APPDATA': str(out / 'roaming'), 'LOCALAPPDATA': str(out / 'local'), 'AKARI_PROBLEMS': str(out / 'log'), 'AKARI_ODD': '1'}
prefs = out / 'roaming' / 'Akari' / 'ui.json'; prefs.parent.mkdir(parents=True); prefs.write_text(json.dumps({'theme': 'dark', 'page': 0, 'daily': False}), encoding='utf-8'); (out / 'log').mkdir()
PAGES, NAV = ['lights', 'fans', 'sensors', 'devices', 'settings', 'problems'], [150, 210, 269, 329, 388, 448]
service = subprocess.Popen([mock], env=env); app = None; seen = {}
try:
    check(until(15, lambda: ask({'cmd': 'state'})), 'the stand-in answers'); ask({'cmd': 'problem', 'code': 42}); ask({'cmd': 'set_config', 'config': {'effect': 'thermal', 'night': True, 'fans': True}})
    app = subprocess.Popen([exe], env=env); check(until(30, lambda: window(app.pid)), 'the window opens'); h = window(app.pid)
    for l in ('en', 'de', 'es', 'ru', 'zh', 'ja', 'ko'):
        ask({'cmd': 'set_config', 'config': {'language': l}}); time.sleep(2.3)
        for name, y in zip(PAGES, NAV):
            click(105, y); seen[l, name] = picture(f'{l} {PAGES.index(name) + 1} {name}').tobytes()
            if 'all' in sys.argv[4:] and name in ('lights', 'fans', 'settings'):
                for _ in range(30): wheel(-5)
                picture(f'{l} {PAGES.index(name) + 1} {name} below')
                for _ in range(30): wheel(5)
    for name in PAGES: check(len({seen[k] for k in seen if k[1] == name}) == 7, f'{name}: seven languages, seven pictures')
finally:
    for p in (app, service):
        if p: p.kill()
print(f'{bad} bad'); sys.exit(1 if bad else 0)
