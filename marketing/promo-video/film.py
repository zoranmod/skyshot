"""One source frame per output frame. The camera only crops and scales the native picture."""
import csv,io,json,math,os,subprocess,sys
from functools import lru_cache
from pathlib import Path
from PIL import Image,ImageDraw,ImageFont,ImageOps,ImageFilter
from native_assets import HERE,OUT,RAW,MAP,SITE,R,font
from takes import CROP,TAKES
from cursors import cursor
from shell_sample import geometry

EDIT=json.loads((HERE/"edit.json").read_text(encoding="utf-8"))
FORMATS={"wide":(1920,1080),"tall":(1080,1920)}
FF=os.environ.get("PROMO_FFMPEG","ffmpeg")
FONT=lru_cache(maxsize=24)(font)

@lru_cache(maxsize=10)
def path_rows(name):
    with (HERE/"recording-logs"/name/"pointer.csv").open(encoding="utf-8") as f:
        return [(int(r["x"]),int(r["y"]),r["cursor"]) for r in csv.DictReader(f)]

# Time, focus in screen pixels, landscape field width, portrait field width.
# Camera pans keep the departing mark, the pointer and the next target in view.
ring=[(0,850,545,1500,830),(40,960,605,1520,830),(99,1300,795,1400,820),
      (183,1335,805,1390,828),(255,1330,815,1550,838),
      (312,880,665,1220,730),(359,945,730,1280,760),
      (392,1065,879,1440,810),(575,1120,916,1340,810)]
two=[(0,850,550,1500,830),(42,960,605,1520,830),(99,1315,795,1370,823),
     (170,1410,847,1430,834),(248,1460,816,1530,837),(288,1455,800,1540,837),
     (327,900,675,1250,765),(359,945,730,1280,760),(392,1070,875,1430,818),(575,1115,911,1320,810)]
bar=[(0,845,540,1450,825),(66,992,620,1490,825),(94,932,765,1540,820),
     (132,570,865,1280,720),(199,525,892,1120,670),(261,629,929,1100,640),
     (310,930,960,1090,680),(361,980,1110,1150,700),(400,984,1190,994,625),
     (432,980,1165,1000,645),(481,967,694,880,564),(531,953,686,820,520),
     (599,984,979,952,620),(651,1000,1185,997,630),(740,1000,1195,976,570),
     (881,1000,1190,976,562),(936,1000,1100,890,572),(962,974,975,745,505),
     (1017,835,740,1050,650),(1081,880,745,1210,780),(1152,900,754,1220,780)]
same=[(0,1325,821,1450,832)]
def field(take,f,fmt):
    keys=ring if take=="one" else two if take=="two" else bar if take=="bar" else same
    a=keys[0];b=a
    for key in keys[1:]:
        b=key
        if f<=b[0]:break
        a=key
    u=min(1,max(0,(f-a[0])/(b[0]-a[0]))) if b[0]!=a[0] else 0
    u=u*u*(3-2*u)
    return tuple(a[j]+(b[j]-a[j])*u for j in (1,2,3 if fmt=="wide" else 4))
def viewport(cx,cy,width,wh):
    height=width*wh[1]/wh[0]
    # Clamp the camera as a unit; never stretch a cut at a monitor edge.
    k=min(1,(CROP[2]-CROP[0])/width,(CROP[3]-CROP[1])/height)
    width*=k;height*=k
    x=min(max(cx-width/2,CROP[0]),CROP[2]-width)
    y=min(max(cy-height/2,CROP[1]),CROP[3]-height)
    return tuple(round(v) for v in (x,y,x+width,y+height))
def native(take,f,box,wh,with_pointer=True):
    l,t,r,b=box
    with Image.open(RAW/take/f"frame-{f:05}.png") as raw:
        clip=raw.crop((l-CROP[0],t-CROP[1],r-CROP[0],b-CROP[1]))
        result=clip.convert("RGB").resize(wh,Image.Resampling.BICUBIC)
    if with_pointer:
        x,y,kind=path_rows(take)[f];cur,(hx,hy)=cursor(kind)
        sx=wh[0]/(r-l);sy=wh[1]/(b-t)
        stamp=cur.resize((max(1,round(cur.width*sx)),max(1,round(cur.height*sy))),R)
        result.paste(stamp,(round((x-l-hx)*sx),round((y-t-hy)*sy)),stamp)
    return result

@lru_cache(maxsize=1)
def chart():
    return Image.open(MAP).convert("RGB")
def chart_bg(wh):
    return ImageOps.fit(chart(),wh,R,centering=(.54,.46))
def composite_center(base,pic,box):
    pic=ImageOps.contain(pic,(box[2]-box[0],box[3]-box[1]),R)
    pos=(box[0]+(box[2]-box[0]-pic.width)//2,box[1]+(box[3]-box[1]-pic.height)//2)
    base.paste(pic,pos,pic if pic.mode=="RGBA" else None)
@lru_cache(maxsize=16)
def shell_base(name,fmt,state):
    wh=FORMATS[fmt]
    W,H=wh
    im=chart_bg(wh)
    if name=="folder":
        im=Image.new("RGB",wh,"#f5f6f7");d=ImageDraw.Draw(im)
        d.rectangle((0,0,W,H*.125),fill="#e8eef3")
        d.text((W*.065,H*.046),"Field atlas   ›   Survey sheets",font=FONT("segoeui.ttf",max(26,round(W*.027))),fill="#394857")
        for i in range(3):
            w=round(W*.19);p=chart().crop((270+i*400,330,1020+i*400,950)).resize((w,round(w*.68)),R)
            x=round(W*.065+i*W*.25);y=round(H*.24)
            im.paste(p,(x,y));d.text((x,y+p.height+12),["Merrow Sound.png","West Channel.png","North Passage.png"][i],font=FONT("segoeui.ttf",max(20,round(W*.014))),fill="#354445")
    if state!="closed":
        x,y,w,h,_=geometry(name,fmt)
        with Image.open(RAW/f"shell-{name}-{state}.png") as src:
            item=src.convert("RGB").resize((w,h),R)
        border=ImageDraw.Draw(item)
        border.rectangle((0,0,w-1,h-1),outline="#969c9d",width=2)
        shadow=Image.new("RGBA",(w+90,h+90))
        ImageDraw.Draw(shadow).rectangle((37,45,w+37,h+45),fill=(0,0,0,88))
        shadow=shadow.filter(ImageFilter.GaussianBlur(14))
        im.paste(shadow,(x-37,y-34),shadow);im.paste(item,(x,y))
    return im

def shell_frame(name,fmt,f):
    x,y,w,h,row_y=geometry(name,fmt)
    px,py,_=path_rows(name+"-"+fmt)[f]
    release=72 if fmt=="wide" else 36
    state="closed" if f>=release else "hot" if x<=px<x+w and abs(py-row_y)<24 else "idle"
    im=shell_base(name,fmt,state).copy()
    pointer,(hx,hy)=cursor("Arrow")
    im.paste(pointer,(px-hx,py-hy),pointer)
    return pill(im,EDIT["captions"][name],"bottom")

@lru_cache(maxsize=2)
def window_matte(wh):
    # Keep all page typography outside the caption area. The title block is above this crop.
    bg=ImageOps.fit(chart().crop((740,325,2480,1540)),wh,R)
    mask=Image.new("L",(1,wh[1]))
    stop=round(wh[1]*.12);fade=round(wh[1]*.12)
    mask.putdata([round(255*min(1,max(0,(stop+fade-y)/fade))) for y in range(wh[1])])
    return Image.composite(Image.new("RGB",wh,"#264544"),bg,mask.resize(wh))

def window(name,wh,top=0.09,bottom=0.035):
    W,H=wh;im=window_matte(wh).copy()
    shot=Image.open(RAW/(name+".png")).convert("RGBA");shot=shot.crop(shot.getbbox())
    # Full window selftests, with a common chart matte and unobscured native labels.
    composite_center(im,shot,(round(W*.026),round(H*top),round(W*.974),round(H*(1-bottom))))
    return im
def pill(im,txt,pos="top"):
    if not txt:return im
    W,H=im.size;tall=H>W;sz=48 if tall else 40
    f=FONT("seguisb.ttf",sz)
    lines=[""]
    for word in txt.split():
        new=(lines[-1]+" "+word).strip()
        if f.getlength(new)>W*.83 and lines[-1]:lines.append(word)
        else:lines[-1]=new
    text="\n".join(lines)
    x=42 if tall else 52;y=64 if tall else 42
    pad=21;line=math.ceil(sz*1.27);w=math.ceil(max(f.getlength(s) for s in lines))+pad*2;h=line*len(lines)+20
    if pos=="bottom":y=H-y-h
    block=Image.new("RGBA",(w,h));d=ImageDraw.Draw(block)
    d.rounded_rectangle((0,0,w-1,h-1),radius=14,fill=(12,29,30,236))
    for i,s in enumerate(lines):d.text((pad,10+i*line+sz*.55),s,font=f,anchor="lm",fill="#fffdf4")
    im.paste(block,(x,y),block)
    return im

@lru_cache(maxsize=26)
def hold(name,fmt):
    wh=FORMATS[fmt]
    if name=="end":
        im=Image.blend(chart_bg(wh),Image.new("RGB",wh,"#132f33"),.92)
        W,H=wh;d=ImageDraw.Draw(im);logo=Image.open(SITE/"icon-192.png").convert("RGBA")
        icon=125 if fmt=="wide" else 155;logo=logo.resize((icon,icon),R)
        im.paste(logo,((W-icon)//2,H//2-205),logo)
        d.text((W/2,H/2-26),"Skyshot 2.4",anchor="mm",font=FONT("seguisb.ttf",84),fill="#fffdf5")
        d.text((W/2,H/2+90),"Windows  ·  macOS",anchor="mm",font=FONT("segoeui.ttf",43),fill="#c3e3d6")
        d.text((W/2,H/2+185),"zoranmod.github.io/skyshot",anchor="mm",font=FONT("segoeui.ttf",34),fill="#fffdf5")
        return im
    im=window(name,wh,top=.14)
    return pill(im,EDIT["captions"][name])
def frame(chapter,take,f,fmt):
    if take.startswith(("desktop-","folder-")):return shell_frame(take.split("-")[0],fmt,f)
    if take not in TAKES:return hold(take,fmt)
    wh=FORMATS[fmt];pose=field(take,f,fmt)
    im=native(take,f,viewport(*pose,wh),wh)
    c=EDIT["captions"][take]
    txt=next(s for start,s in reversed(c) if start<=f) if isinstance(c,list) else c
    return pill(im,"Skyshot 2.4" if chapter=="opener" else txt)
def encode(fmt):
    path=OUT/("skyshot-"+("16x9" if fmt=="wide" else "9x16")+"-silent.mp4")
    proc=subprocess.Popen([FF,"-v","error","-y","-f","image2pipe","-framerate","60","-c:v","mjpeg","-i","-","-an",
        "-vf","scale=in_range=full:out_range=tv:out_color_matrix=bt709,format=yuv420p","-color_range","tv","-colorspace","bt709","-color_primaries","bt709","-color_trc","bt709",
        "-c:v","libx264","-threads","4","-preset","fast","-crf","22","-maxrate","2000k","-bufsize","3000k","-movflags","+faststart",str(path)],stdin=subprocess.PIPE)
    try:
        for chapter,take,first,last in EDIT["cuts"][fmt]:
            still=None
            for f in range(first,last):
                if still is None:
                    im=frame(chapter,take,f,fmt);stream=io.BytesIO();im.save(stream,"JPEG",quality=96,subsampling=0);data=stream.getvalue()
                    if take not in TAKES and not take.startswith(("desktop-","folder-")):still=data
                else:data=still
                proc.stdin.write(data)
        proc.stdin.close()
        if proc.wait():raise RuntimeError(str(path))
    finally:
        if proc.poll() is None:proc.kill();proc.wait()
if __name__=="__main__":
    for fmt in (sys.argv[1:] or ["wide","tall"]):encode(fmt)
