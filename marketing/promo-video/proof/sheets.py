"""Build review sheets. Native PNGs and the Canvas proof PNGs live under out/.work."""
from pathlib import Path
import sys, subprocess, json
from PIL import Image, ImageDraw, ImageFont
from os import environ

root=Path(__file__).resolve().parent.parent
out=root/'out'
work=out/'.work'
compare=root/'compare'
compare.mkdir(exist_ok=True)
fonts=Path(environ.get('WINDIR','C:/Windows'))/'Fonts'
def font(n,bold=False):
    return ImageFont.truetype(str(fonts/('segoeuib.ttf' if bold else 'segoeui.ttf')),n)
titles={'arrow':'Arrows','shape':'Shapes','pen':'Pen and highlighter','callout':'Text and callout','step':'Numbered steps','pixel':'Blur and pixels','spot':'Spotlight','lens':'Magnifier','menu':'Capture menu','tray':'Tray panel','history':'Clipboard history','pinned':'Pinned entry','code':'Devices / Add device','join':'Devices / Join a group','thumb':'Capture thumbnail','thumbHot':'Click to pin','pin':'Pinned screenshot'}
families=['arrow','shape','pen','callout','step','pixel','spot','lens']
paper='#111c24'
if '--compare' in sys.argv:
    for key,title in titles.items():
        pair=[Image.open(work/t/(key+'.png')).convert('RGB') for t in ['real','canvas']]
        w,h=pair[0].size
        assert pair[1].size==(w,h)
        margin=24; cell=max(w,325); extra=112 if key in families else 0
        sheet=Image.new('RGB',(2*cell+3*margin,h+110+extra),paper);d=ImageDraw.Draw(sheet)
        d.text((margin,13),title,font=font(23,True),fill='#e9f1ef')
        for i,(im,name) in enumerate(zip(pair,['Skyshot 1.11.0  /  Windows test render','HTML Canvas  /  picture master'])):
            x=margin+i*(cell+margin)
            d.text((x,53),name,font=font(15),fill='#93cfc6');sheet.paste(im,(x,85))
            if extra:
                strip=im.crop((26,350,648,456))
                sheet.paste(strip,(x,85+h+6))
        sheet.save(compare/(key+'.png'),optimize=True)
if '--contact' in sys.argv:
    scenes=['hook','quick','pin','markup','history','scroll','devices','end']
    titles=['Drag and copy','Quick captures','Pin and resize','Tool families','Pin a clipboard entry','Scrolling capture','PC to Mac','Skyshot']
    for fmt,targets in [('wide',[75,285,480,825,1000,1180,1392,1500]),('tall',[60,207,345,566,685,799,951,1030])]:
        wide=fmt=='wide'; w,h=(512,288) if wide else (270,480)
        cols=2 if wide else 4
        rows=8//cols;m=24;band=40
        sheet=Image.new('RGB',(cols*w+(cols+1)*m,68+rows*(h+band+m)),paper);d=ImageDraw.Draw(sheet)
        d.text((m,15),'Skyshot 1.11.0   /   '+('16:9' if wide else '9:16'),font=font(26,True),fill='#eef4f2')
        for i,(scene,title,target) in enumerate(zip(scenes,titles,targets)):
            files=sorted((out/('frames-'+fmt)).glob('*-'+scene+'.png'))
            f=min(files,key=lambda f: abs(int(f.name[:4])-target))
            x=m+(i%cols)*(w+m); y=67+(i//cols)*(h+band+m)
            with Image.open(f) as im:sheet.paste(im.resize((w,h),Image.Resampling.LANCZOS),(x,y))
            d.text((x,y+h+5),title,font=font(18,True),fill='#e3eeec')
            d.text((x+w,y+h+9),'f'+f.name[:4],anchor='ra',font=font(14),fill='#90c3bc')
        sheet.save(out/('contact-'+fmt+'.jpg'),quality=94,subsampling=0)
