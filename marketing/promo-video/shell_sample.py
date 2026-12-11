"""An off-screen Windows menu specimen. Draw only into a memory DIB; never open Explorer."""
import ctypes as c
from ctypes import wintypes as wt
from PIL import Image
import csv,json,os,subprocess,tempfile
from pathlib import Path
from native_assets import EXE, RAW, MAP, HERE

ROWS={
    "desktop":["View","Sort by","Refresh","|","New","|","Skyshot","|","Display settings","Personalize"],
    "folder":["View","Sort by","Group by","Refresh","|","Paste","|","Skyshot","New","|","Properties"]
}
SUBMENUS={"View","Sort by","Group by","New"}
WIDTH,ROW,SEP,PAD=480,53,13,6

def layout(name):
    y=PAD; items=[]
    for text in ROWS[name]:
        h=SEP if text=="|" else ROW
        items.append((text,y,h)); y+=h
    return items,y+PAD

def geometry(name,fmt):
    W,H=(1920,1080) if fmt=="wide" else (1080,1920)
    items,h=layout(name); scale=1.18 if fmt=="wide" else 1.38
    w,h=round(WIDTH*scale),round(h*scale)
    x=round(W*.47-w/2);y=round((H-h)*(.50 if fmt=="wide" else .55))
    target=next(top+ht/2 for text,top,ht in items if text=="Skyshot")
    return x,y,w,h,round(y+target*scale)


def draw_menu(name,hot):
    h=c.c_void_p
    def api(dll,name,result,*args):
        f=getattr(getattr(c.windll,dll),name);f.argtypes=args;f.restype=result
        return f
    class Header(c.Structure):
        _fields_=[("size",wt.DWORD),("width",wt.LONG),("height",wt.LONG),("planes",wt.WORD),("bpp",wt.WORD),
                  ("compression",wt.DWORD),("bytes",wt.DWORD),("x",wt.LONG),("y",wt.LONG),("used",wt.DWORD),("important",wt.DWORD)]
    items,height=layout(name);width=WIDTH
    hdr=Header(c.sizeof(Header),width,-height,1,32,0,0,0,0,0,0)
    dc=api("gdi32","CreateCompatibleDC",h,h)(None)
    bits=h()
    dib=api("gdi32","CreateDIBSection",h,h,h,wt.UINT,c.POINTER(h),h,wt.DWORD)(dc,c.byref(hdr),0,c.byref(bits),None,0)
    select=api("gdi32","SelectObject",h,h,h)
    old=select(dc,dib)
    c.memset(bits,248,width*height*4)
    rect=wt.RECT(0,0,width,height)
    theme=api("uxtheme","OpenThemeData",h,h,wt.LPCWSTR)(None,"MENU")
    if theme:
        draw=api("uxtheme","DrawThemeBackground",wt.LONG,h,h,c.c_int,c.c_int,c.POINTER(wt.RECT),h)
        draw(theme,dc,9,0,c.byref(rect),None)  # MENU_POPUPBACKGROUND

    handle=h()
    count=api("shell32","ExtractIconExW",wt.UINT,wt.LPCWSTR,c.c_int,c.POINTER(h),c.POINTER(h),wt.UINT)(str(EXE),0,c.byref(handle),None,1)
    assert count==1 and handle
    icon=api("user32","DrawIconEx",wt.BOOL,h,c.c_int,c.c_int,h,c.c_int,c.c_int,wt.UINT,h,wt.UINT)
    face=api("gdi32","CreateFontW",h,*([c.c_int]*5),*([wt.DWORD]*8),wt.LPCWSTR)(-26,0,0,0,400,0,0,0,1,0,0,5,0,"Segoe UI")
    prev=select(dc,face)
    api("gdi32","SetBkMode",c.c_int,h,c.c_int)(dc,1)
    colour=api("gdi32","SetTextColor",wt.DWORD,h,wt.DWORD)
    label=api("user32","DrawTextW",c.c_int,h,wt.LPCWSTR,c.c_int,c.POINTER(wt.RECT),wt.UINT)
    fill=api("user32","FillRect",c.c_int,h,c.POINTER(wt.RECT),h)
    brush=api("gdi32","CreateSolidBrush",h,wt.DWORD)
    grey=brush(0xd0d0d0);blue=brush(0xeecb96)
    for text,y,ht in items:
        if text=="|":
            rule=wt.RECT(50,y+ht//2,width-9,y+ht//2+1);fill(dc,c.byref(rule),grey);continue
        box=wt.RECT(3,y,width-3,y+ht)
        if text=="Skyshot":
            if hot:
                if theme:draw(theme,dc,14,2,c.byref(box),None)
                else:fill(dc,c.byref(box),blue)
            icon(dc,13,y+(ht-32)//2,handle,32,32,0,None,3)
        colour(dc,0x929292 if text=="Paste" else 0x202020)
        textrect=wt.RECT(61,y,width-42,y+ht)
        label(dc,text,-1,c.byref(textrect),0x24)
        if text in SUBMENUS:
            arrow=wt.RECT(width-40,y,width-12,y+ht)
            label(dc,"›",-1,c.byref(arrow),0x25)
    c.windll.gdi32.GdiFlush()
    Image.frombytes("RGB",(width,height),c.string_at(bits,width*height*4),"raw","BGRX").save(RAW/(f"shell-{name}-"+("hot" if hot else "idle")+".png"))
    select(dc,prev);select(dc,old)
    delete=api("gdi32","DeleteObject",wt.BOOL,h)
    delete(grey);delete(blue);delete(face);delete(dib);api("gdi32","DeleteDC",wt.BOOL,h)(dc)
    api("user32","DestroyIcon",wt.BOOL,h)(handle)
    if theme:api("uxtheme","CloseThemeData",wt.LONG,h)(theme)

def record_path(name,fmt):
    # The film clock supplies all coordinates and input times. Explorer uses the OS Arrow.
    x,y,w,h,row_y=geometry(name,fmt)
    end,release=(108,72) if fmt=="wide" else (72,36)
    arrival=release-14
    target=x+round(w*.46)
    commands=[(0,f"move {x+w+64} {row_y}"),(4,f"glide {target} {row_y} {(arrival-4)/60:.8f}"),
              (release-4,f"down {target} {row_y}"),(release,f"up {target} {row_y}"),(end-1,"monitor 0 0 2560 1600")]
    logs=HERE/"recording-logs"/f"{name}-{fmt}";logs.mkdir(parents=True,exist_ok=True)
    with tempfile.TemporaryDirectory(dir=RAW) as folder:
        tmp=Path(folder);cfg=tmp/"config";cfg.mkdir()
        (cfg/"config.json").write_text(json.dumps({"capture_menu":0,"menu_labels":False}),encoding="utf-8")
        env={k:v for k,v in os.environ.items() if not k.startswith("SKYSHOT_")}
        env.update(SKYSHOT_TESTS="1",SKYSHOT_SELFTEST_SCALE="2",SKYSHOT_SELFTEST_SCREEN=str(MAP),
                   SKYSHOT_CONFIG_DIR=str(cfg),SKYSHOT_FILM_FPS="60",SKYSHOT_FILM_TAIL="0.010",
                   SKYSHOT_FILM_CROP="0 0 16 16", SKYSHOT_FILM=";".join(f"{f/60:.10f} {s}" for f,s in commands))
        # Map portrait compositing coordinates into the synthetic monitor for this auxiliary log.
        assert 0<=row_y<1600 and 0<=x+w+64<2560 and MAP.is_file()
        frames=tmp/"frames";frames.mkdir()
        subprocess.run([EXE,"--selftest-film",frames],check=True,env=env,timeout=90)
        for file in ["pointer.csv","events.csv"]:
            (logs/file).write_text((frames/file).read_text(encoding="utf-8"),encoding="utf-8",newline="\n")
        with (logs/"pointer.csv").open(encoding="utf-8") as f:
            assert len(list(csv.DictReader(f)))==end

def menu_sample():
    for name in ROWS:
        draw_menu(name,False);draw_menu(name,True)
        for fmt in ("wide","tall"):record_path(name,fmt)
if __name__=="__main__":menu_sample()
