"""Pictures of the setup's first page and of the uninstaller's, on a desktop nobody sees. Nothing is pressed: installing for real is
setup-test.ps1's job, in the throwaway Windows.

    python setup_looks.py <akari.exe> <folder for pictures>
"""
import ctypes, os, pathlib, subprocess, sys, time
HERE = pathlib.Path(__file__).resolve()
if os.environ.get('ON_DESK') != '1':
    sys.path.insert(0, str(HERE.parents[2] / 'Security' / 'fast')); from desk import Desk
    sys.stdout.reconfigure(encoding='utf-8', errors='replace')
    d = Desk([sys.executable, str(HERE), *[os.path.abspath(a) for a in sys.argv[1:3]]], env={'ON_DESK': '1', 'PYTHONIOENCODING': 'utf-8'})
    code = d.wait(50); d.end(); print(d.text()); sys.exit(1 if code is None else code)
from ctypes import wintypes as w
from PIL import Image
exe, out = sys.argv[1], pathlib.Path(sys.argv[2]); out.mkdir(parents=True, exist_ok=True)
u, g, V = ctypes.WinDLL('user32'), ctypes.WinDLL('gdi32'), ctypes.c_void_p
u.SetProcessDpiAwarenessContext(V(-4)); u.FindWindowW.restype = V
for f in (u.GetDC, g.CreateCompatibleDC, g.CreateCompatibleBitmap): f.restype = V
bad = 0
for how in ('--setup', '--uninstall'):
    p = subprocess.Popen([exe, how]); h = None; end = time.time() + 15
    try:
        while time.time() < end and not h: time.sleep(.1); h = u.FindWindowW(None, 'Akari Setup')
        time.sleep(1.5); r = w.RECT(); u.GetClientRect(V(h), ctypes.byref(r)); a, b = r.right, r.bottom
        dc = u.GetDC(V(h)); m = g.CreateCompatibleDC(V(dc)); bmp = g.CreateCompatibleBitmap(V(dc), a, b); g.SelectObject(V(m), V(bmp)); g.BitBlt(V(m), 0, 0, a, b, V(dc), 0, 0, 0x00CC0020)
        head, buf = (ctypes.c_uint32 * 10)(40, a, 2 ** 32 - b, 1 | 32 << 16), ctypes.create_string_buffer(a * b * 4); g.GetDIBits(V(m), V(bmp), 0, b, buf, head, 0)
        i = Image.frombuffer('RGB', (a, b), buf, 'raw', 'BGRX'); i.save(out / f'setup{how}.png'); n = len(i.getcolors(1 << 24)); ok = n > 200
        u.PostMessageW(V(h), 0x10, V(0), V(0)); ok &= p.wait(8) == 0
        print('ok  ' if ok else 'FAIL', how, a, b, n, 'colours; its X closes it'); bad += not ok
    finally:
        if p.poll() is None: p.kill()
print(f'{bad} bad'); sys.exit(bad > 0)
