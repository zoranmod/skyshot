"""Makes the Microsoft Store pictures (1920 x 1080) from the site's pictures, all of made-up content.

python packaging/msix/store-pictures.py <repo> <out folder>. src-settings2.png in the out folder is the
Menu tab: SKYSHOT_SETTINGS_TAB=2 SKYSHOT_SELFTEST_SCALE=2 SKYSHOT_SELFTEST_ALPHA=1
SKYSHOT_SELFTEST_BEHIND=<a made-up PNG of the size it asks for> skyshot --selftest-settings src-settings2.png
"""
import sys, os
from PIL import Image, ImageDraw, ImageFont, ImageFilter
repo, out = sys.argv[1], sys.argv[2]
UF = os.path.expandvars(r'%LOCALAPPDATA%\Microsoft\Windows\Fonts')
def font(n, s): return ImageFont.truetype(os.path.join(UF, n), s)
H1, BODY, MONO = font('SpaceGrotesk-Bold.ttf', 104), font('SpaceGrotesk-Regular.ttf', 38), ImageFont.truetype(r'C:\Windows\Fonts\CascadiaMono.ttf', 30)
NAME = font('SpaceGrotesk-SemiBold.ttf', 40)
W, Hh = 1920, 1080
def backdrop():
    im = Image.new('RGB', (W, Hh))
    px = im.load()
    a, b = (14, 26, 33), (17, 44, 42)
    for y in range(Hh):
        for x in range(0, W):
            t = min(1, max(0, (x / W) * 0.6 + (y / Hh) * 0.4))
            px[x, y] = tuple(int(a[i] + (b[i] - a[i]) * t) for i in range(3))
    return im.convert('RGBA')
BASE = backdrop()
ICON = Image.open(os.path.join(repo, 'site/assets/icon-96.png')).convert('RGBA').resize((64, 64), Image.LANCZOS)
def wrap(d, text, f, width):
    lines, cur = [], ''
    for w in text.split():
        t = (cur + ' ' + w).strip()
        if d.textlength(t, font=f) > width and cur: lines.append(cur); cur = w
        else: cur = t
    return lines + [cur]
def card(pic, box):
    # a picture without its own see-through edge gets a rounded frame like the video's
    bw, bh = box
    k = min(bw / pic.width, bh / pic.height, 1.0)
    p = pic.resize((round(pic.width * k), round(pic.height * k)), Image.LANCZOS)
    if p.mode == 'RGBA' and p.getpixel((0, 0))[3] == 0:
        return p
    pad, r = 28, 26
    c = Image.new('RGBA', (p.width + 2 * pad, p.height + 2 * pad), (0, 0, 0, 0))
    d = ImageDraw.Draw(c)
    d.rounded_rectangle((0, 0, c.width - 1, c.height - 1), r, fill=(36, 58, 62, 235), outline=(90, 120, 124, 255), width=2)
    m = Image.new('L', p.size, 0); ImageDraw.Draw(m).rounded_rectangle((0, 0, p.width - 1, p.height - 1), 14, fill=255)
    c.paste(p.convert('RGBA'), (pad, pad), m)
    return c
def make(name, title, body, key, keytext, src, maxw=1120, maxh=900):
    im = BASE.copy()
    d = ImageDraw.Draw(im)
    im.alpha_composite(ICON, (92, 38))
    d.text((170, 50), 'Skyshot', font=NAME, fill=(236, 244, 244))
    x, y = 92, 330
    d.text((x, y), title, font=H1, fill=(245, 250, 250)); y += 150
    for ln in wrap(d, body, BODY, 560):
        d.text((x, y), ln, font=BODY, fill=(168, 196, 200)); y += 54
    if key:
        y += 50
        tw = d.textlength(key, font=MONO)
        d.rounded_rectangle((x, y, x + tw + 56, y + 62), 12, fill=(20, 34, 40), outline=(150, 175, 180), width=2)
        d.text((x + 28, y + 14), key, font=MONO, fill=(240, 246, 246))
        if keytext: d.text((x + tw + 90, y + 10), keytext, font=BODY, fill=(220, 232, 232))
    pic = card(Image.open(os.path.join(out, 'src-' + src + '.png') if os.path.exists(os.path.join(out, 'src-' + src + '.png')) else os.path.join(repo, 'site/assets', src + '.webp')).convert('RGBA'), (maxw, maxh))
    cx = 700 + (W - 700 - 60 - pic.width) // 2
    cy = (Hh - pic.height) // 2 + 20
    im.alpha_composite(pic, (max(660, cx), cy))
    im.convert('RGB').save(os.path.join(out, name + '.png'), optimize=True)
make('1-markup', 'Mark it up.', 'Arrows, boxes, text, numbered steps and blur. Everything stays editable.', 'Print Screen', 'then drag', 'markup')
make('2-panel', 'One key away.', 'Skyshot waits in the tray. Six actions, each with its own shortcut.', 'Right-click', 'the feather', 'panel', maxh=960)
make('3-history', 'All you copied.', 'Text and screenshots, with small pictures. Pin the ones you use often.', 'Win+Alt+V', '', 'history', maxh=960)
make('4-trim', 'Record it.', 'MP4 or GIF, with pause and stop. Then trim it to the part you want.', 'Ctrl+Print Screen', '', 'trim', maxw=1060)
make('5-print', 'On paper.', 'Choose how the screenshot fits the sheet. See the result before printing.', 'Ctrl+P', '', 'print')
make('7-toolbar', 'Every tool.', 'Draw, number, blur and hide private details. Then copy, save, print, pin or record.', 'Ctrl+Z', 'undoes it', 'toolbar', maxw=1120)
make('6-settings', 'Your way.', 'Toolbar or round menu, Glass or Halo, your own shortcuts. Dark, Light or OLED.', '', '', 'settings2', maxh=980)
make('8-ring', 'Or a ring.', 'Every command around the pointer. Move towards one and click; a tool opens its shapes, colours and size.', 'Right-click', 'brings it back', 'ring', maxw=1120)
