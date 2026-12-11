"""Build the ten Store cards from the listing copy and native promo takes."""
import re
import shutil
import sys
from pathlib import Path
from PIL import Image, ImageDraw, ImageOps

W,H=1920,1080
LEFT,TOP=658,46
ART=(1216,988)
TEXT_LEFT,TEXT_WIDTH=70,535

def copy_lines(draw,text,font):
    lines=[]
    for word in text.split():
        if not lines or draw.textlength(lines[-1]+" "+word,font=font)>TEXT_WIDTH:
            lines.append(word)
        else:
            lines[-1]+=" "+word
    return lines

def split_view(left,right,wh,moment):
    w,h=wh;gutter=6; half=(w-gutter)//2
    out=Image.new("RGB",wh,"#2d4949")
    for l,shot,width in [(0,left,half),(half+gutter,right,w-half-gutter)]:
        out.paste(moment(shot,(width,h)),(l,0))
    return out

def make(repo,dest):
    sys.path.insert(0,str(repo/"marketing/promo-video"))
    from pictures import moment,MOMENTS,panel
    from native_assets import RAW,SITE,R
    from film import FONT
    shots={"1-markup":("one",469,1038,880,1130),"2-panel":"menu","3-history":"history",
           "4-trim":"trim","5-print":"print","6-settings":"settings140",
           "7-toolbar":MOMENTS["toolbar"],"8-ring":("two",281,1416,805,1060)}
    listing=(repo/"packaging/msix/store-listing.md").read_text(encoding="utf-8")
    rows=re.findall(r"(?m)^\d+\. \x60([\w-]+)\.png\x60 — \*\*(.+?)\*\* (.+)$",listing)
    assert len(rows)==10 and len({r[1] for r in rows})==10
    dest.mkdir(parents=True,exist_ok=True)
    logo=Image.open(SITE/"icon-192.png").convert("RGBA").resize((72,72),R)
    mask=Image.new("L",ART);ImageDraw.Draw(mask).rounded_rectangle((0,0,ART[0]-1,ART[1]-1),24,fill=255)
    for slug,title,body in rows:
        shot=shots.get(slug)
        if slug=="9-colours":
            art=split_view(("bar",399,1000,1165,560),("bar",870,1000,1165,560),ART,moment)
        elif slug=="10-size":
            art=split_view(("size60",149,1340,821,875),("size140",149,1340,821,875),ART,moment)
        elif isinstance(shot,str):
            art=panel(shot,ART,pad=.012)
        else:
            art=moment(shot,ART)
        im=Image.new("RGB",(W,H),"#102827")
        im.paste(art,(LEFT,TOP),mask)
        d=ImageDraw.Draw(im);im.paste(logo,(TEXT_LEFT,70),logo)
        d.text((TEXT_LEFT+92,106),"Skyshot",font=FONT("seguisb.ttf",41),fill="#f4f6ef",anchor="lm")
        title_font=FONT("segoeuib.ttf",88);body_font=FONT("segoeui.ttf",39)
        head=copy_lines(d,title,title_font);copy=copy_lines(d,body,body_font)
        y=round(566-(len(head)*102+42+len(copy)*55)/2)
        for line in head:
            assert d.textlength(line,font=title_font)<=TEXT_WIDTH
            d.text((TEXT_LEFT,y),line,font=title_font,fill="#fffcf2",anchor="lt");y+=102
        y+=28
        for line in copy:
            assert d.textlength(line,font=body_font)<=TEXT_WIDTH
            d.text((TEXT_LEFT,y),line,font=body_font,fill="#c3d7cb",anchor="lt");y+=55
        assert TEXT_LEFT+TEXT_WIDTH<LEFT and y<H-65
        im.save(dest/(slug+".png"),optimize=True)
    shutil.copyfile(RAW/"settings140.png",dest/"src-settings2.png")
if __name__=="__main__":
    make(Path(sys.argv[1]).resolve(),Path(sys.argv[2]).resolve())
