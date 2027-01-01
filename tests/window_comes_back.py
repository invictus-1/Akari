"""The window has to come back whole when Windows has lost its picture (screen off and on, sleep, the graphics driver starting again).

    python window_comes_back.py <akari.exe> <mock_service.exe> <folder for pictures>

It runs itself on a desktop nobody sees, with the stand-in service and a made-up settings folder: no device, no real setting is touched.
What Windows does is done here by hand: the picture is wiped, then the whole window is marked as "to be painted again". The mouse never moves.
"""
import ctypes, os, pathlib, subprocess, sys, time
from ctypes import wintypes as w

HERE = pathlib.Path(__file__).resolve()
if os.environ.get('ON_DESK') != '1':
    sys.path.insert(0, str(HERE.parents[2] / 'Security' / 'fast')); from desk import Desk
    sys.stdout.reconfigure(encoding='utf-8', errors='replace')
    d = Desk([sys.executable, str(HERE), *[os.path.abspath(a) for a in sys.argv[1:4]]], env={'ON_DESK': '1', 'PYTHONIOENCODING': 'utf-8'})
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
service = subprocess.Popen([mock], env=env); app = subprocess.Popen([exe], env=env)
try:
    check(until(30, lambda: window(app.pid)), 'the window opens'); h = window(app.pid)
    whole = lambda: min(picture(h)) > .95
    check(until(20, whole), f'it is drawn: {picture(h, "1 opened")}'); time.sleep(2.5)                    # until the first answers of the service are shown
    for n, how in enumerate(('once', 'again', 'a third time')):
        wipe(h); blank = picture(h)
        check(max(blank) < .05, f'wiped {how}: {blank}')
        u.InvalidateRect(V(h), None, 0)
        ok = until(6, whole); check(ok, f'whole again {how}: {picture(h, f"2 after {n + 1}")}')
    for what, msg, wp in (('the screen changed', 0x7E, 32), ('the PC woke up', 0x218, 18)):                  # WM_DISPLAYCHANGE, WM_POWERBROADCAST: some drivers ask for nothing
        wipe(h); u.PostMessageW(V(h), msg, V(wp), V(0))
        check(until(6, whole), f'whole again after "{what}", without being asked: {picture(h, "3 " + what)}')
    wipe(h); u.InvalidateRect(V(h), None, 0); until(3, whole)
    k = ctypes.WinDLL('kernel32'); times = [w.FILETIME() for _ in range(4)]
    def cpu(): k.GetProcessTimes(V(int(app._handle)), *[ctypes.byref(t) for t in times]); return sum((t.dwHighDateTime << 32 | t.dwLowDateTime) for t in times[2:]) / 1e7
    a = cpu(); time.sleep(5); used = (cpu() - a) / 5
    check(used < .25, f'it does not keep drawing for nothing: {used:.1%} of one core')
finally:
    app.kill(); service.kill()
print(f'{bad} bad'); sys.exit(1 if bad else 0)
