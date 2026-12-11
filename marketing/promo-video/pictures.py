"""Generate site and Store pictures from the same native film frames and window selftests."""
import shutil
from pathlib import Path
from PIL import Image, ImageDraw, ImageFilter, ImageOps
from film import native, viewport, chart, composite_center, FONT
from native_assets import RAW, SITE, R

CARD = (1920, 1080)
# Film, source frame, centre in screen coordinates, field width.
MOMENTS = {
    "toolbar": ("bar", 210, 890, 918, 1480),
    "ring": ("two", 281, 1435, 806, 1160),
    "markup": ("one", 469, 1050, 886, 1450),
    "colours": ("bar", 399, 994, 1171, 740),
}
SITE_SIZE = {"toolbar": (1440,954), "ring": (1544,1134), "markup": (1460,790),
             "colours": (1440,954), "settings": (1376,1000), "welcome": (1216,936), "history": (936,1140)}
WINDOWS = {"settings":"settings140", "welcome":"welcome2", "history":"history"}
def moment(shot, wh):
    take, frame, x, y, width = shot
    return native(take, frame, viewport(x,y,width,wh), wh)

def matte(wh):
    backdrop = ImageOps.fit(chart().crop((740,325,2480,1540)),wh,R).filter(ImageFilter.GaussianBlur(5))
    return Image.blend(backdrop, Image.new("RGB",wh,"#365652"), .26)

def panel(name, wh, pad=0.018, header=0):
    im = matte(wh)
    with Image.open(RAW/(name+".png")) as shot:
        shot=shot.convert("RGBA"); shot=shot.crop(shot.getbbox())
        w,h=wh
        composite_center(im,shot,(int(w*pad),int(h*pad)+header,int(w*(1-pad)),int(h*(1-pad))))
    return im

def site_pictures():
    for name,wh in SITE_SIZE.items():
        im = moment(MOMENTS[name],wh) if name in MOMENTS else panel(WINDOWS[name],wh,0.012)
        im.save(SITE/(name+".webp"),quality=94,method=6)

if __name__=="__main__":
    site_pictures()
