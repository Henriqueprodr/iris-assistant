#!/usr/bin/env python3
"""Iris app icons: a bevelled glass squircle,
a soft gradient field, one bold puffy subject. Writes K*.svg (1024, Apple's 824 grid) and
renders them to png/ with headless Chrome. Run: python3 gen.py"""
import math
import os
import subprocess

HERE = os.path.dirname(os.path.abspath(__file__))
CHROME = "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome"

# the tile: 824 square at (100, 100), a superellipse close to Apple's continuous corners
X0, S = 100, 824


def squircle(x0=X0, s=S, n=5.0, k=256):
    c, a = x0 + s / 2, s / 2
    pts = []
    for i in range(k):
        t = 2 * math.pi * i / k
        ct, st = math.cos(t), math.sin(t)
        x = c + a * math.copysign(abs(ct) ** (2 / n), ct)
        y = c + a * math.copysign(abs(st) ** (2 / n), st)
        pts.append(f"{x:.1f} {y:.1f}")
    return "M" + " L".join(pts) + " Z"


TILE = squircle()

DEFS = """
<clipPath id="tile"><path d="{tile}"/></clipPath>
<filter id="drop" x="-15%" y="-15%" width="130%" height="135%"><feDropShadow dx="0" dy="14" stdDeviation="18" flood-color="#000" flood-opacity=".42"/></filter>
<linearGradient id="rim" x1="0" y1="0" x2="0" y2="1">
  <stop offset="0" stop-color="#fff" stop-opacity=".85"/><stop offset=".18" stop-color="#fff" stop-opacity=".28"/>
  <stop offset=".6" stop-color="#fff" stop-opacity=".1"/><stop offset="1" stop-color="#fff" stop-opacity=".45"/>
</linearGradient>
<radialGradient id="sheen" cx=".32" cy="0" r=".9">
  <stop offset="0" stop-color="#fff" stop-opacity=".30"/><stop offset=".55" stop-color="#fff" stop-opacity=".04"/><stop offset="1" stop-color="#fff" stop-opacity="0"/>
</radialGradient>
<filter id="innerdark" x="-5%" y="-5%" width="110%" height="110%"><feGaussianBlur stdDeviation="16"/></filter>
<!-- puffy subject: light catches the top-left edges, the bottom edges fall into shade -->
<filter id="puff" x="-20%" y="-20%" width="140%" height="140%" color-interpolation-filters="sRGB">
  <feGaussianBlur in="SourceAlpha" stdDeviation="{pb}" result="b"/>
  <feOffset in="b" dx="{pdx}" dy="{pdy}" result="down"/>
  <feComposite in="SourceAlpha" in2="down" operator="out" result="topEdge"/>
  <feFlood flood-color="{hi}" flood-opacity="{hio}"/><feComposite in2="topEdge" operator="in" result="hiLayer"/>
  <feOffset in="b" dx="{ndx}" dy="{ndy}" result="up"/>
  <feComposite in="SourceAlpha" in2="up" operator="out" result="botEdge"/>
  <feFlood flood-color="{sh}" flood-opacity="{sho}"/><feComposite in2="botEdge" operator="in" result="shLayer"/>
  <feMerge result="lit"><feMergeNode in="SourceGraphic"/><feMergeNode in="hiLayer"/><feMergeNode in="shLayer"/></feMerge>
  <feComposite in="lit" in2="SourceAlpha" operator="in" result="inside"/>
  <feGaussianBlur in="SourceAlpha" stdDeviation="22" result="sb"/><feOffset in="sb" dy="22" result="so"/>
  <feFlood flood-color="#000" flood-opacity="{cast}"/><feComposite in2="so" operator="in" result="castLayer"/>
  <feMerge><feMergeNode in="castLayer"/><feMergeNode in="inside"/></feMerge>
</filter>
<filter id="glow" x="-60%" y="-60%" width="220%" height="220%"><feGaussianBlur stdDeviation="18"/></filter>
<filter id="soft" x="-60%" y="-60%" width="220%" height="220%"><feGaussianBlur stdDeviation="90"/></filter>
"""


def icon(name, field, subject, extra_defs="", puff=None, rim_opacity=1.0, inner=".22"):
    p = dict(pb=9, pdx=-4, pdy=9, ndx=3, ndy=-10, hi="#fff", hio=".7", sh="#000", sho=".28", cast=".28")
    p.update(puff or {})
    defs = DEFS.replace("{tile}", TILE)
    for k, v in p.items():
        defs = defs.replace("{" + k + "}", str(v))
    svg = f"""<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1024 1024" width="1024" height="1024">
<defs>{defs}{extra_defs}</defs>
<path d="{TILE}" fill="#000" filter="url(#drop)"/>
<g clip-path="url(#tile)">
{field}
<path d="{TILE}" fill="url(#sheen)"/>
{subject}
<path d="{TILE}" fill="none" stroke="#000" stroke-opacity="{inner}" stroke-width="44" filter="url(#innerdark)"/>
<path d="{TILE}" fill="none" stroke="url(#rim)" stroke-opacity="{rim_opacity}" stroke-width="22"/>
</g>
<path d="{TILE}" fill="none" stroke="#fff" stroke-opacity=".10" stroke-width="2"/>
</svg>
"""
    with open(os.path.join(HERE, f"{name}.svg"), "w") as f:
        f.write(svg)


def lin(id_, stops, x1=0, y1=0, x2=0, y2=1):
    s = "".join(f'<stop offset="{o}" stop-color="{c}"/>' for o, c in stops)
    return f'<linearGradient id="{id_}" x1="{x1}" y1="{y1}" x2="{x2}" y2="{y2}">{s}</linearGradient>'


def field(id_):
    return f'<rect width="1024" height="1024" fill="url(#{id_})"/>'


# the B1 robot head: rounded top, antenna ball off to the left, visor pill, dot eyes
def head(cx, top, w, h, r, ant_dx=-0.17, ant_r=40):
    x = cx - w / 2
    body = (f'<path d="M{x} {top + h} V{top + r} A{r} {r} 0 0 1 {x + r} {top} H{x + w - r} '
            f'A{r} {r} 0 0 1 {x + w} {top + r} V{top + h} Z"/>')
    ant = f'<circle cx="{cx + ant_dx * w}" cy="{top - ant_r * 0.35}" r="{ant_r}"/>'
    return body + ant


def visor(cx, cy, w, h, fill):
    return f'<rect x="{cx - w / 2}" y="{cy - h / 2}" width="{w}" height="{h}" rx="{h / 2}" fill="{fill}"/>'


def eyes(cx, cy, gap, rx, ry, fill):
    return (f'<ellipse cx="{cx - gap / 2}" cy="{cy}" rx="{rx}" ry="{ry}" fill="{fill}"/>'
            f'<ellipse cx="{cx + gap / 2}" cy="{cy}" rx="{rx}" ry="{ry}" fill="{fill}"/>')


# ---------------------------------------------------------------- K1 ink robot (black cat style)
icon("K1-ink-robot",
     field("f1"),
     f'<g filter="url(#puff)"><g fill="#0a0d18">{head(512, 360, 470, 700, 175, ant_r=42)}</g>'
     f'{visor(512, 585, 360, 176, "#1a2140")}{eyes(512, 585, 150, 34, 48, "#fff")}</g>',
     extra_defs=lin("f1", [(0, "#d6e2ff"), (.55, "#8fb0ff"), (1, "#4f78ee")]),
     puff=dict(hi="#9cc0ff", hio=".75", pb=12, pdy=12, sh="#000", sho=".5", cast=".22"))

# ---------------------------------------------------------------- K2 pearl robot (pink ghost style)
icon("K2-pearl-robot",
     field("f2"),
     f'<g filter="url(#puff)"><g fill="#eef3ff"><rect x="292" y="330" width="440" height="420" rx="150"/>'
     f'<circle cx="437" cy="316" r="40"/><path d="M372 742 L398 800 L424 742 Z M600 742 L626 800 L652 742 Z" stroke="#eef3ff" stroke-width="18" stroke-linejoin="round"/></g>'
     f'{visor(512, 520, 330, 150, "#3a74f0")}{eyes(512, 520, 140, 26, 38, "#eef3ff")}'
     f'<rect x="470" y="636" width="84" height="22" rx="11" fill="#3a74f0" opacity=".85"/></g>',
     extra_defs=lin("f2", [(0, "#7fb0ff"), (.5, "#3a7bff"), (1, "#1846c9")]),
     puff=dict(hi="#fff", hio=".9", sh="#1846c9", sho=".45", cast=".3"))

# ---------------------------------------------------------------- K3 glass visor (frosted speaker style)
icon("K3-glass-visor",
     field("f3") + '<circle cx="640" cy="560" r="170" fill="#3380ff" opacity=".55" filter="url(#soft)"/>',
     '<g filter="url(#puff)">'
     '<circle cx="380" cy="330" r="62" fill="url(#g3)"/>'
     '<rect x="232" y="420" width="560" height="250" rx="125" fill="url(#g3)"/>'
     f'{eyes(512, 545, 210, 40, 56, "#16306e")}</g>',
     extra_defs=lin("f3", [(0, "#30333b"), (1, "#0f1013")])
     + lin("g3", [(0, "#ffffff"), (.45, "#dfe6f4"), (.8, "#b9c6e2"), (1, "#9cc0ff")], 0, 0, 1, 1),
     puff=dict(hi="#fff", hio=".95", sh="#3d4a6a", sho=".55", cast=".45"))

# ---------------------------------------------------------------- K4 companion cursor (paper-plane style)
aurora = ('<rect width="1024" height="1024" fill="#081233"/>'
          '<circle cx="840" cy="180" r="300" fill="#2f6fe0" filter="url(#soft)"/>'
          '<circle cx="230" cy="820" r="260" fill="#81b6ff" filter="url(#soft)"/>'
          '<circle cx="900" cy="760" r="220" fill="#3a3fd8" filter="url(#soft)"/>'
          '<circle cx="180" cy="230" r="200" fill="#0544a9" filter="url(#soft)"/>'
          '<circle cx="560" cy="980" r="180" fill="#cfe1ff" opacity=".8" filter="url(#soft)"/>')
icon("K4-companion-cursor",
     aurora,
     '<g filter="url(#puff)"><path d="M330 290 L742 470 Q760 478 742 488 L568 548 Q556 552 552 564 L492 748 Q484 768 474 748 Z" '
     'fill="#f4f7ff" stroke="#f4f7ff" stroke-width="34" stroke-linejoin="round"/></g>',
     puff=dict(hi="#fff", hio=".95", sh="#2f4fb0", sho=".5", cast=".35"))

# ---------------------------------------------------------------- K5 mini bar (password pill style)
icon("K5-mini-bar",
     field("f5"),
     '<rect x="200" y="540" width="624" height="250" rx="125" fill="#0b0d12"/>'
     '<rect x="200" y="540" width="624" height="250" rx="125" fill="none" stroke="#000" stroke-opacity=".8" stroke-width="18" filter="url(#glow)"/>'
     '<rect x="200" y="540" width="624" height="250" rx="125" fill="none" stroke="#fff" stroke-opacity=".14" stroke-width="3"/>'
     f'<g opacity=".9" filter="url(#glow)">{eyes(512, 665, 230, 46, 62, "#3380ff")}</g>'
     f'{eyes(512, 665, 230, 40, 56, "#9cc0ff")}{eyes(512, 652, 230, 16, 22, "#eaf2ff")}',
     extra_defs=lin("f5", [(0, "#4a4e59"), (.35, "#2c2f37"), (1, "#17181d")]) + lin("f5b", [(0, "#5b6070"), (1, "#2c2f37")]))

# ---------------------------------------------------------------- K6 night robot (moon toggle style)
stars = "".join(f'<circle cx="{x}" cy="{y}" r="{r}" fill="#fff" opacity="{o}"/>' for x, y, r, o in [
    (250, 250, 4, .9), (330, 190, 3, .6), (470, 230, 3.5, .8), (600, 170, 3, .6), (700, 260, 4, .9),
    (800, 210, 3, .7), (280, 380, 3, .5), (770, 380, 3.5, .7), (560, 320, 2.5, .5), (870, 320, 3, .6), (190, 320, 2.5, .6)])
spark = lambda x, y, s: (f'<path d="M{x} {y - s} Q{x + s * .14} {y - s * .14} {x + s} {y} Q{x + s * .14} {y + s * .14} {x} {y + s} '
                         f'Q{x - s * .14} {y + s * .14} {x - s} {y} Q{x - s * .14} {y - s * .14} {x} {y - s} Z" fill="#fff"/>')
icon("K6-night-robot",
     field("f6") + stars + spark(760, 290, 30) + spark(300, 300, 18),
     f'<g filter="url(#puff)"><g fill="#e9efff">{head(512, 560, 520, 600, 200, ant_r=46)}</g>'
     f'{visor(512, 770, 400, 180, "#1b2f7a")}{eyes(512, 770, 165, 32, 46, "#9cc0ff")}</g>',
     extra_defs=lin("f6", [(0, "#060d33"), (.55, "#14287a"), (1, "#2f6fe0")]),
     puff=dict(hi="#fff", hio=".95", sh="#2f4fb0", sho=".45", cast=".35"))

# ---------------------------------------------------------------- K7 PA monogram (iridescent PP style)
icon("K7-pa-monogram",
     field("f7"),
     '<g filter="url(#puff)" fill="none" stroke="url(#g7)" stroke-width="72" stroke-linecap="round" stroke-linejoin="round">'
     '<path d="M262 720 L334 300 H452 A105 105 0 0 1 432 510 H300"/>'
     '<path d="M545 720 L668 300 L782 720 M606 575 H736"/></g>',
     extra_defs=lin("f7", [(0, "#1b1c21"), (1, "#0b0c0f")])
     + lin("g7", [(0, "#9cc0ff"), (.35, "#e6efff"), (.6, "#b6c8ff"), (.85, "#ffd9c7"), (1, "#81b6ff")], 0, 0, 1, 1),
     puff=dict(hi="#fff", hio=".9", sh="#1c2b55", sho=".55", cast=".5", pb=7, pdy=7, ndy=-7))

# ---------------------------------------------------------------- K8 white tile (blue "C" style)
icon("K8-white-tile",
     field("f8"),
     f'<g filter="url(#puff)"><path fill="#2f6fe0" fill-rule="evenodd" d="'
     'M380 330 H644 A150 150 0 0 1 794 480 V700 A60 60 0 0 1 734 760 H290 A60 60 0 0 1 230 700 V480 A150 150 0 0 1 380 330 Z '
     'M352 470 H672 A80 80 0 0 1 672 630 H352 A80 80 0 0 1 352 470 Z"/>'
     '<circle cx="420" cy="275" r="46" fill="#2f6fe0"/>'
     f'{eyes(512, 550, 170, 30, 42, "#2f6fe0")}</g>',
     extra_defs=lin("f8", [(0, "#ffffff"), (1, "#e7ebf3")]),
     rim_opacity=.6, inner=".10",
     puff=dict(hi="#9cc0ff", hio=".8", sh="#022c70", sho=".35", cast=".18"))


def render():
    out = os.path.join(HERE, "png")
    os.makedirs(out, exist_ok=True)
    for f in sorted(os.listdir(HERE)):
        if f.startswith("K") and f.endswith(".svg"):
            png = os.path.join(out, f.replace(".svg", "-1024.png"))
            subprocess.run([CHROME, "--headless", "--disable-gpu", "--hide-scrollbars", f"--screenshot={png}",
                            "--window-size=1024,1024", "--default-background-color=00000000",
                            "file://" + os.path.join(HERE, f)], check=True, capture_output=True)
            print(png)


if __name__ == "__main__":
    render()
