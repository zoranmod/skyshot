"""Build the 2.4 stills from the unmodified Windows release binary. All input pixels are invented."""
import json
import math
import os
from pathlib import Path
import subprocess
import tempfile
from PIL import Image, ImageDraw, ImageFont, ImageOps

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
OUT = HERE / "out"
RAW = OUT / ".native"
SITE = ROOT / "site/assets"
EXE = Path(os.environ.get("PROMO_SKYSHOT", ROOT / "target/release/skyshot.exe"))
MAP = RAW / "Merrow Sound.png"
FONTS = Path(os.environ.get("WINDIR", "C:/Windows")) / "Fonts"
R = Image.Resampling.LANCZOS

def font(name, size):
    return ImageFont.truetype(str(FONTS / name), size)

def make_map():
    RAW.mkdir(parents=True, exist_ok=True)
    im = Image.new("RGB", (2560,1600), "#d0e3da")
    d = ImageDraw.Draw(im)
    # Nested depth contours surround a fictional chain of islands.
    for cx,cy,rx,ry,phase in [(440,850,270,380,1.3),(1120,680,230,180,3.8),(1990,240,450,240,0.7),(2170,1450,390,400,1.7),(-60,-60,440,290,2.4)]:
        for j in range(27,-1,-1):
            a=j/27
            pts=[]
            for k in range(257):
                t=math.tau*k/256
                wave=1+.13*math.sin(t*3+phase)+.075*math.cos(t*5-phase)+.04*math.sin(t*8+phase)
                pts.append((cx+rx*(.35+1.45*a)*wave*math.cos(t)+30*a,cy+ry*(.35+1.45*a)*wave*math.sin(t)))
            if j>14:
                d.line(pts,fill="#a9c8c1",width=2 if j%4 else 3)
            else:
                if j==14:d.polygon(pts,fill="#f5edd4")
                d.line(pts,fill="#958f71" if j==14 else "#c9b993",width=3 if j==14 else 2)
    for x in range(64,2560,160):
        for y in range(48,1600,160):
            d.line((x-4,y,x+4,y),fill="#85a89e");d.line((x,y-4,x,y+4),fill="#85a89e")
    for x,y,text in [(730,435,"WEST CHANNEL"),(1200,965,"MERROW SOUND"),(335,1100,"ALDER REACH"),(2020,700,"EAST BANK")]:
        d.text((x,y),text,font=font("segoeuisl.ttf",24),fill="#466b64",stroke_width=1,stroke_fill="#cfdfd2")
    track=[(520,605),(768,542),(937,790),(1210,858),(1485,716),(1630,560)]
    d.line(track,fill="#326f72",width=4)
    for i,(x,y) in enumerate(track):
        d.ellipse((x-9,y-9,x+9,y+9),fill="#b75a35",outline="#fff9e6",width=3)
        d.text((x+13,y-29),f"M{i+1:02}",font=font("CascadiaMono.ttf",16),fill="#33443e")
    d.rounded_rectangle((78,74,710,251),radius=6,fill="#f7f3e6",outline="#697b68",width=2)
    d.text((105,92),"COASTAL FIELD ATLAS     /     SHEET 07",font=font("CascadiaMono.ttf",19),fill="#4c665c")
    d.text((100,126),"Merrow Sound",font=font("georgia.ttf",64),fill="#193e3c")
    d.text((106,209),"Depth survey   /   North passage",font=font("segoeui.ttf",22),fill="#456159")
    im.save(MAP)
    pic=im.crop((530,390,1330,870))
    pic.save(RAW/"Chart.png")
    frames=[]
    for i in range(16):
        f=pic.resize((400,240));pen=ImageDraw.Draw(f);x=72+i*13;y=80+int(12*math.sin(i/3))
        pen.ellipse((x-5,y-5,x+5,y+5),fill="#c45d39",outline="white",width=2);frames.append(f)
    frames[0].save(RAW/"Soundings.gif",save_all=True,append_images=frames[1:],duration=160,loop=0)

SIZES={"welcome":(1216,936),"settings":(1376,1272),"history":(936,1140),"devices":(936,824),
       "menu":(784,1048),"pin":(936,616),"print":(1576,1028),"trim":(1256,1044)}
def capture(name,menu=0,marks="",window="",size=100,settings=None,environment=None):
    with Image.open(MAP) as im:
        assert im.mode=="RGB" and im.size==(2560,1600)
        im.verify()
    with tempfile.TemporaryDirectory(dir=RAW) as tmp:
        temp=Path(tmp)
        cfg={"theme":0,"capture_menu":menu,"menu_size":size,"menu_labels":False,"menu_focus":1,"menu_far":50,
             "shots_dir":r"C:\Atlas\Captures","videos_dir":r"C:\Atlas\Films",**(settings or {})}
        (temp/"config.json").write_text(json.dumps(cfg),encoding='utf-8')
        env={k:v for k,v in os.environ.items() if not k.startswith("SKYSHOT_")}
        env.update(SKYSHOT_CONFIG_DIR=tmp,SKYSHOT_TESTS="1",SKYSHOT_SELFTEST_SCALE="2",
                   SKYSHOT_SELFTEST_SCREEN=str(MAP),SKYSHOT_OUT_DIR=r"C:\Atlas\Captures",
                   SKYSHOT_SELFTEST_ORIGIN=str(temp/"origin"),SKYSHOT_SELFTEST_BAR=str(temp/"bar"))
        env.update(environment or {})
        args=[str(EXE),"--selftest"+("-"+window if window else "")]
        if window:
            dims=SIZES[window]
            with Image.open(MAP) as im: im.crop((320,180,320+dims[0],180+dims[1])).save(temp/"behind.png")
            env.update(SKYSHOT_SELFTEST_BEHIND=str(temp/"behind.png"),SKYSHOT_SELFTEST_ALPHA="1")
            if window in ["pin","print","trim"]:
                args.append(str(RAW/("Soundings.gif" if window=="trim" else "Chart.png")))
        else:
            env["SKYSHOT_SELFTEST_MARKS"]="monitor 0 0 2560 1600;menu %d;"%menu+marks
        out=temp/"shot.png"
        result=subprocess.run([*args,str(out)],env=env,capture_output=True,timeout=60,check=True)
        if not out.exists():raise RuntimeError(name+": "+result.stderr.decode(errors="replace"))
        with Image.open(out) as im:
            if window:assert im.size==dims,(name,im.size,dims)
            im.verify()
        out.replace(RAW/(name+".png"))
        if (temp/"origin").exists():(RAW/(name+".xy")).write_text((temp/"origin").read_text(encoding='utf-8'),encoding='utf-8')
        if (temp/"bar").exists():(RAW/(name+".bar")).write_text((temp/"bar").read_text(encoding='utf-8'),encoding='utf-8')
