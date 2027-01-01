"""The pictures in README.md: the real window with the stand-in service and made-up devices, on a desktop nobody sees.

    python pictures.py <akari.exe> <mock_service.exe> <folder>

They land in docs/ at once: window.png, fans.png, themes.png, setup.png.
"""
import ctypes, json, os, pathlib, subprocess, sys, time
from ctypes import wintypes as w

HERE = pathlib.Path(__file__).resolve()
if os.environ.get('ON_DESK') != '1':
    sys.path.insert(0, str(HERE.parents[3] / 'Security' / 'fast')); from desk import Desk
    sys.stdout.reconfigure(encoding='utf-8', errors='replace')
    d = Desk([sys.executable, str(HERE), *[os.path.abspath(a) for a in sys.argv[1:4]], *sys.argv[4:]], env={'ON_DESK': '1', 'PYTHONIOENCODING': 'utf-8'})
    code = d.wait(170); d.end(); print(d.text()); sys.exit(1 if code is None else code)

exe, mock, out = sys.argv[1:4]; out = pathlib.Path(out) / f'readme {os.getpid()}'; out.mkdir(parents=True)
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
    time.sleep(1.2); r = w.RECT(); u.GetClientRect(V(h), ctypes.byref(r)); a, b = r.right, r.bottom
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


THEMES = ['hotaru', 'yoake', 'tsukiyo', 'momiji', 'shinkai', 'hanabi', 'sakura', 'chochin']
DOCS = HERE.parents[2] / 'docs'; shots = {}
def run(theme, page, config):
    global h, env
    home = out / f'{theme} {page}'; env = {**os.environ, 'AKARI_PIPE': rf'\\.\pipe\akari-readme-{theme}-{page}-{os.getpid()}', 'APPDATA': str(home / 'roaming'), 'LOCALAPPDATA': str(home / 'local')}
    prefs = home / 'roaming' / 'Akari' / 'ui.json'; prefs.parent.mkdir(parents=True); prefs.write_text(json.dumps({'theme': theme, 'page': page, 'daily': False}), encoding='utf-8')
    service = subprocess.Popen([mock], env=env); app = None
    try:
        until(15, lambda: ask({'cmd': 'state'})); ask({'cmd': 'set_config', 'config': {'language': 'en', **config}})
        app = subprocess.Popen([exe], env=env); check(until(30, lambda: window(app.pid)), f'{theme} {page}'); h = window(app.pid); time.sleep(3)
        # Fireworks are dark between two bursts: the brightest of a few moments.
        lit = lambda i: sum(max(p) for p in i.crop((400, 205, 1700, 227)).resize((130, 2)).getdata())
        return max((picture(f'{theme} {page}') for _ in range(9 if theme == 'hanabi' else 1)), key=lit)
    finally:
        for p in (app, service):
            if p: p.kill()
from PIL import Image
for t in THEMES: shots[t] = run(t, 0, {'effect': t})
shots['hanabi'].save(DOCS / 'window.png', optimize=True)
run('shinkai', 1, {'effect': 'shinkai', 'fans': True}).save(DOCS / 'fans.png', optimize=True)
# The eight side by side: the top of each window, where the preview and the effects are.
a, b = shots['hotaru'].size; s = 20; n = (1770 - s) // 2; m = n * 760 // a
sheet = Image.new('RGB', (1770, 4 * (m + s) - s), '#0b0d14')
for i, t in enumerate(THEMES): sheet.paste(shots[t].crop((0, 0, a, 760)).resize((n, m), Image.LANCZOS), (i % 2 * (n + s), i // 2 * (m + s)))
sheet.save(DOCS / 'themes.png', optimize=True)
env = {**os.environ, 'APPDATA': str(out / 'setup')}; p = subprocess.Popen([exe, '--setup'], env=env); until(15, lambda: window(p.pid)); h = window(p.pid); time.sleep(2); picture('setup').save(DOCS / 'setup.png', optimize=True); p.kill()
print(f'{bad} bad'); sys.exit(1 if bad else 0)
