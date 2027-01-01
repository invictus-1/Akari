"""Updates and the Problems page in the real window, on a desktop nobody sees, with the stand-in service, a made-up release and a made-up settings folder.
Nothing goes online. It never presses "Copy report", as the clipboard is the person's own; setup-test.ps1 does, in the throwaway Windows.

    python updates_problems.py <akari.exe> <mock_service.exe> <folder>

The places are pixels at 150 %.
"""
import ctypes, json, os, pathlib, shutil, subprocess, sys, time
from ctypes import wintypes as w

HERE = pathlib.Path(__file__).resolve()
if os.environ.get('ON_DESK') != '1':
    sys.path.insert(0, str(HERE.parents[2] / 'Security' / 'fast')); from desk import Desk
    sys.stdout.reconfigure(encoding='utf-8', errors='replace')
    d = Desk([sys.executable, str(HERE), *[os.path.abspath(a) for a in sys.argv[1:4]]], env={'ON_DESK': '1', 'PYTHONIOENCODING': 'utf-8'})
    code = d.wait(100); d.end(); print(d.text()); sys.exit(1 if code is None else code)

exe, mock, out = sys.argv[1:4]; out = pathlib.Path(out) / f'updates {os.getpid()}'; out.mkdir(parents=True)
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
    time.sleep(.7); r = w.RECT(); u.GetClientRect(V(h), ctypes.byref(r)); a, b = r.right, r.bottom
    dc = u.GetDC(V(h)); mem = g.CreateCompatibleDC(V(dc)); bmp = g.CreateCompatibleBitmap(V(dc), a, b); g.SelectObject(V(mem), V(bmp))
    g.BitBlt(V(mem), 0, 0, a, b, V(dc), 0, 0, 0x00CC0020)
    head, buf = (ctypes.c_uint32 * 10)(40, a, 2 ** 32 - b, 1 | 32 << 16), ctypes.create_string_buffer(a * b * 4)
    g.GetDIBits(V(mem), V(bmp), 0, b, buf, head, 0); g.DeleteDC(V(mem)); g.DeleteObject(V(bmp)); u.ReleaseDC(V(h), V(dc))
    from PIL import Image
    Image.frombuffer('RGB', (a, b), buf, 'raw', 'BGRX').save(out / f'{name}.png')
def click(x, y):
    for m in (0x200, 0x201, 0x202): u.PostMessageW(V(h), m, V(1 if m == 0x201 else 0), V(y << 16 | x)); time.sleep(.15)
def ask(r):
    with open(env['AKARI_PIPE'], 'r+b', buffering=0) as f:
        f.write((json.dumps(r) + '\n').encode()); b = b''
        while not b.endswith(b'\n'): b += f.read(65536)
    return json.loads(b)

page = 'https://github.com/invictus-1/Akari/releases'; name = 'Akari-Setup-99.0.0.exe'
(out / 'release.json').write_text(json.dumps({'tag_name': 'v99.0.0', 'html_url': f'{page}/tag/v99.0.0', 'body': 'x', 'assets': [{'name': n, 'browser_download_url': f'{page}/download/v99.0.0/{n}'} for n in (name, name + '.sig')]}), encoding='utf-8')
env = {**os.environ, 'AKARI_PIPE': rf'\\.\pipe\akari-updates-{os.getpid()}', 'APPDATA': str(out / 'roaming'), 'LOCALAPPDATA': str(out / 'local'), 'AKARI_PROBLEMS': str(out / 'log'), 'AKARI_RELEASE': str(out / 'release.json')}
prefs = out / 'roaming' / 'Akari' / 'ui.json'; prefs.parent.mkdir(parents=True); prefs.write_text(json.dumps({'theme': 'dark', 'page': 4}), encoding='utf-8'); (out / 'log').mkdir()
kept = lambda: json.loads(prefs.read_text(encoding='utf-8'))
codes = lambda: sorted(p['code'] for p in ask({'cmd': 'problems'})['list'])
def serve(): return subprocess.Popen([mock], env=env)
first = serve(); app = service = None
try:
    check(until(15, lambda: ask({'cmd': 'state'})) and not ask({'cmd': 'state'})['crashed'], 'nothing ended badly before the first run: no notice')
    first.kill(); first.wait(); service = serve()
    check(until(15, lambda: ask({'cmd': 'state'})['crashed']), 'ended from outside, the next run knows'); check(codes() == [2], f'and notes it: {codes()}')
    app = subprocess.Popen([exe], env=env); check(until(30, lambda: window(app.pid)), 'the window opens'); h = window(app.pid)
    check(until(15, lambda: kept().get('looked', 0) > 0), 'it looks by itself, once a day'); picture('1 notices')
    at = kept()['looked']; time.sleep(4.5); check(kept()['looked'] == at, 'and not again the same day')
    for what, (x, y) in {'update ok': (1668, 77), 'crash ok': (1668, 77)}.items(): click(x, y); time.sleep(.4)
    check(until(5, lambda: not ask({'cmd': 'state'})['crashed']), 'the notice about the crash goes, once read'); picture('2 settings')
    click(1625, 758); check(until(5, lambda: 42 in codes()), f"what isn't signed is refused and noted: {codes()}"); picture('3 refused')
    click(1499, 691); check(until(5, lambda: kept().get('daily') is False), 'the daily look can be switched off')
    check(kept().get('newest') == '99.0.0', 'the newer version is remembered for the next time')
    click(105, 448); picture('4 problems'); r = ask({'cmd': 'problems'})['report']
    check('code 42' in r and str(out) not in r and '99.0.0' not in r, 'the report has our words only')
    print('the report:\n' + r)
finally:
    for p in (app, service, first):
        if p: p.kill()
print(f'{bad} bad'); sys.exit(1 if bad else 0)
