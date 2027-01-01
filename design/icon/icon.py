"""Draws Akari's icon: a paper lantern in a ring of light. Makes assets/icon.svg, assets/icon.png and assets/akari.ico.
    python design/icon/icon.py <an empty folder for the browser's own files>
Edge draws it, without a window. Up to 24 pixels a simpler drawing with fewer and thicker lines is used."""
import io, math, pathlib, re, struct, subprocess, sys
from PIL import Image
ROOT = pathlib.Path(__file__).resolve().parents[2]; EDGE = r'C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe'
RING = ['#ff4f7b', '#ff9d3d', '#ffe066', '#3fe08f', '#38c6ff', '#9a6bff']
SIZES = [16, 20, 24, 32, 40, 48, 64, 96, 128, 256]


def body(cx, cy, w, h, e=.62, o=1.127):
    return (f'M{cx-w*e:.2f} {cy-h/2:.2f}H{cx+w*e:.2f}C{cx+w*o:.2f} {cy-h*.3:.2f} {cx+w*o:.2f} {cy+h*.3:.2f} {cx+w*e:.2f} {cy+h/2:.2f}'
            f'H{cx-w*e:.2f}C{cx-w*o:.2f} {cy+h*.3:.2f} {cx-w*o:.2f} {cy-h*.3:.2f} {cx-w*e:.2f} {cy-h/2:.2f}Z')


def mix(t):
    a, b = RING[int(t*6) % 6], RING[(int(t*6)+1) % 6]; f = t*6 % 1
    return '#' + ''.join(f'{round(int(a[i:i+2], 16)*(1-f) + int(b[i:i+2], 16)*f):02x}' for i in (1, 3, 5))


def ring(r, wide):
    p = lambda a: f'{64+r*math.sin(a):.2f} {64-r*math.cos(a):.2f}'
    return f'<g fill="none" stroke-width="{wide}">' + ''.join(f'<path d="M{p(n*math.pi/36)}A{r} {r} 0 0 1 {p((n+1.15)*math.pi/36)}" stroke="{mix(n/72)}"/>' for n in range(72)) + '</g>'


def svg(small=False):
    w, h, cap, ribs, thick = (29, 52, 34, (55, 71), 7) if small else (25, 50, 26, (50, 62, 74), 3.6)
    top, high = 64-h/2-(9 if small else 8), 10 if small else 8
    edge = '' if small else '<rect x="3.2" y="3.2" width="121.6" height="121.6" rx="28.8" fill="none" stroke="#4a5161" stroke-width="2.4"/>'
    lines = ''.join(f'<path d="M{64-w*1.1:.1f} {y}Q64 {y+h*.085:.1f} {64+w*1.1:.1f} {y}"/>' for y in ribs)
    caps = ''.join(f'<rect x="{64-cap/2}" y="{y}" width="{cap}" height="{high}" rx="3" fill="#fff2d6"/>' for y in (top, 128-top-high))
    return ('<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 128 128"><defs>'
            '<linearGradient id="t" x2="0" y2="1"><stop stop-color="#20242f"/><stop offset="1" stop-color="#090b10"/></linearGradient>'
            '<linearGradient id="b" x2="0" y2="1"><stop stop-color="#ffb15c"/><stop offset=".333" stop-color="#fff0b8"/><stop offset=".667" stop-color="#ffe39a"/><stop offset="1" stop-color="#ff8f56"/></linearGradient>'
            '<radialGradient id="g"><stop stop-color="#ffc46b" stop-opacity=".5"/><stop offset="1" stop-color="#ffc46b" stop-opacity="0"/></radialGradient>'
            f'<clipPath id="p"><path d="{body(64, 64, w, h)}"/></clipPath></defs>'
            f'<rect x="2" y="2" width="124" height="124" rx="30" fill="url(#t)"/>{ring(51 if small else 50, 13 if small else 10)}<circle cx="64" cy="64" r="44" fill="url(#g)"/>'
            f'<path d="{body(64, 64, w, h)}" fill="url(#b)"/><g clip-path="url(#p)" fill="none" stroke="#e0693c" stroke-width="{thick}">{lines}</g>{caps}{edge}</svg>\n')


def drawn(scratch):
    """Every size in one picture, cut apart afterwards."""
    at, x = {}, 0; parts = []
    for s in SIZES + [512]:
        one = re.sub(r'(id="|url\(#)', lambda m: f'{m[1]}s{s}', svg(s <= 24)).replace('<svg ', f'<svg width="{s}" height="{s}" style="position:absolute;top:0;left:{x}px" ', 1)
        parts.append(one); at[s] = x; x += s + 8
    page, shot = scratch/'icon.html', scratch/'icon.png'
    page.write_text('<meta charset="utf-8"><body style="margin:0;background:transparent">' + ''.join(parts), 'utf-8')
    subprocess.run([EDGE, '--headless=new', '--disable-gpu', '--no-first-run', '--hide-scrollbars', '--force-device-scale-factor=1', '--default-background-color=00000000',
                    f'--user-data-dir={scratch/"edge"}', f'--window-size={x},700', f'--screenshot={shot}', page.as_uri()], check=True, capture_output=True, timeout=40)
    whole = Image.open(shot).convert('RGBA'); return {s: whole.crop((l, 0, l+s, s)) for s, l in at.items()}


def entry(i):
    """One picture of the .ico: plain up to 128, so that Akari can read it by itself; the large one as PNG."""
    n = i.width
    if n > 128:
        b = io.BytesIO(); i.save(b, 'PNG', optimize=True); return b.getvalue()
    r, g, b, a = i.transpose(Image.Transpose.FLIP_TOP_BOTTOM).split()
    return struct.pack('<IiiHHIIiiII', 40, n, n*2, 1, 32, 0, 0, 0, 0, 0, 0) + Image.merge('RGBA', (b, g, r, a)).tobytes() + bytes((n+31)//32*4*n)


if __name__ == '__main__':
    got = drawn(pathlib.Path(sys.argv[1]).resolve()); out = ROOT/'assets'
    (out/'icon.svg').write_text(svg(), 'utf-8', newline='\n'); got[512].save(out/'icon.png', optimize=True)
    pics = [entry(got[s]) for s in SIZES]; head = struct.pack('<HHH', 0, 1, len(SIZES)); off = 6 + 16*len(SIZES)
    for s, p in zip(SIZES, pics): head += struct.pack('<BBBBHHII', s % 256, s % 256, 0, 0, 1, 32, len(p), off); off += len(p)
    (out/'akari.ico').write_bytes(head + b''.join(pics))
