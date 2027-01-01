"""Draws docs/banner.png and docs/social.png: paper lanterns in the colors of Akari's ring, over still water.
    python design/readme/art.py <an empty folder for the browser's own files>
Edge draws them, without a window."""
import math, pathlib, subprocess, sys
ROOT = pathlib.Path(__file__).resolve().parents[2]; sys.path.insert(0, str(ROOT/'design'/'icon'))
from icon import EDGE, RING, body


def lantern(x, y, s, color, n):
    w, h = 25*s, 50*s
    ribs = ''.join(f'<path d="M{x-w*1.1:.1f} {y+d*s:.1f}Q{x:.1f} {y+d*s+h*.085:.1f} {x+w*1.1:.1f} {y+d*s:.1f}"/>' for d in (-14, -2, 10))
    caps = ''.join(f'<rect x="{x-13*s:.1f}" y="{t:.1f}" width="{26*s:.1f}" height="{6*s:.1f}" rx="{2*s:.1f}" fill="#fff2d6"/>' for t in (y-h/2-5*s, y+h/2-s))
    return (f'<defs><linearGradient id="l{n}" x2="0" y2="1"><stop stop-color="{color}"/><stop offset=".45" stop-color="#fff3cf"/><stop offset="1" stop-color="{color}"/></linearGradient>'
            f'<radialGradient id="h{n}"><stop stop-color="{color}" stop-opacity=".55"/><stop offset="1" stop-color="{color}" stop-opacity="0"/></radialGradient><clipPath id="c{n}"><path d="{body(x, y, w, h)}"/></clipPath></defs>'
            f'<circle cx="{x}" cy="{y}" r="{78*s:.1f}" fill="url(#h{n})"/><path d="{body(x, y, w, h)}" fill="url(#l{n})"/><g clip-path="url(#c{n})" fill="none" stroke="{color}" stroke-opacity=".75" stroke-width="{2.6*s:.1f}">{ribs}</g>{caps}')


def picture(w, h):
    wide = w / h > 3
    water, s = h*.74, .92 if wide else 1.25
    x0, x1, y0, sag = (.5*w, 1.02*w, h*.06, h*.17) if wide else (-.02*w, 1.02*w, h*.1, h*.13)
    rope = lambda t: (x0+(x1-x0)*t, y0+sag*4*t*(1-t))
    hills = lambda base, size, step, seed: 'M0 ' + f'{h} ' + ' '.join(f'L{x:.0f} {base-size*(.5+.5*math.sin(x/step+seed)*math.cos(x/step/2.3+seed*2)):.0f}' for x in range(0, w+40, 40)) + f' L{w} {h}Z'
    stars = ''.join(f'<circle cx="{(i*397.3) % w:.0f}" cy="{(i*i*53.7) % (h*.5):.0f}" r="{.7+(i % 3)*.4}" fill="#fff" opacity="{.15+(i % 5)*.09:.2f}"/>' for i in range(70))
    hung = shine = ''
    for n, color in enumerate(RING):
        x, y = rope((n+.75)/6.5); y += 46*s
        hung += f'<path d="M{x:.0f} {y-46*s:.0f}V{y-28*s:.0f}" stroke="#8b93a5" stroke-width="1.6"/>' + lantern(round(x), round(y), s, color, n)
        shine += ''.join(f'<rect x="{x-(26-k*2.4)*s:.1f}" y="{water+4+k*(h-water)/8:.1f}" width="{(52-k*4.8)*s:.1f}" height="{2.6 if wide else 4}" rx="2" fill="{color}" opacity="{.62-k*.07:.2f}"/>' for k in range(8))
    line = ' '.join(f'{"ML"[i > 0]}{rope(i/30)[0]:.1f} {rope(i/30)[1]:.1f}' for i in range(31))
    words = (f'<text x="68" y="{h*.54:.0f}" font-size="86" font-weight="600" fill="#fff">Akari</text><text x="312" y="{h*.525:.0f}" font-size="56" font-family="Yu Mincho" fill="#ffc46b">灯り</text>'
             f'<text x="70" y="{h*.72:.0f}" font-size="28" fill="#c9cfdb">All the lights of your PC in one place</text>') if wide else (
             f'<text x="{w/2}" y="{h*.62:.0f}" text-anchor="middle" font-size="124" font-weight="600" fill="#fff">Akari<tspan dx="34" font-size="84" font-weight="400" font-family="Yu Mincho" fill="#ffc46b">灯り</tspan></text>'
             f'<text x="{w/2}" y="{h*.705:.0f}" text-anchor="middle" font-size="36" fill="#d5dae4">All the lights of your PC in one place</text>')
    return (f'<svg xmlns="http://www.w3.org/2000/svg" width="{w}" height="{h}" font-family="Segoe UI Variable Display, Segoe UI"><defs><linearGradient id="sky" x2="0" y2="1"><stop stop-color="#090b12"/><stop offset=".75" stop-color="#171b2b"/><stop offset="1" stop-color="#0d1019"/></linearGradient>'
            f'<linearGradient id="fade"><stop stop-color="#0b0d14"/><stop offset=".34" stop-color="#0b0d14" stop-opacity=".94"/><stop offset=".62" stop-color="#0b0d14" stop-opacity="0"/></linearGradient></defs>'
            f'<rect width="{w}" height="{h}" fill="url(#sky)"/>{stars}<path d="{hills(water, h*.2, 190, 1.4)}" fill="#1b2033"/><path d="{hills(water, h*.11, 120, 4.1)}" fill="#141828"/>'
            f'<rect y="{water:.0f}" width="{w}" height="{h-water:.0f}" fill="#0c0f19"/>' + (f'<rect width="{w}" height="{h}" fill="url(#fade)"/>' if wide else '') +
            f'{shine}<path d="{line}" fill="none" stroke="#8b93a5" stroke-width="2"/>{hung}{words}</svg>')


if __name__ == '__main__':
    scratch = pathlib.Path(sys.argv[1]).resolve(); scratch.mkdir(parents=True, exist_ok=True)
    for name, w, h in (('banner', 1280, 320), ('social', 1280, 640)):
        page = scratch/f'{name}.html'; page.write_text('<meta charset="utf-8"><body style="margin:0">' + picture(w, h), 'utf-8')
        subprocess.run([EDGE, '--headless=new', '--disable-gpu', '--no-first-run', '--hide-scrollbars', '--force-device-scale-factor=1', f'--user-data-dir={scratch/"edge"}',
                        f'--window-size={w},{h}', f'--screenshot={ROOT/"docs"/(name+".png")}', page.as_uri()], check=True, capture_output=True, timeout=60)
