"""Export Skyshot's two drawn cursors from its unmodified Rust modules and load Windows CUR resources."""
import io,json,os,struct,subprocess,shutil,tempfile
from functools import lru_cache
from pathlib import Path
from PIL import Image
from native_assets import HERE,ROOT,RAW

CURSORS=HERE/"cursor-assets"
def export_app_cursors():
    work=RAW/"cursor-export";work.mkdir(parents=True,exist_ok=True)
    manifest=(ROOT/"Cargo.toml").read_text(encoding="utf-8")
    manifest+='\n[[bin]]\nname="promo-cursor-export"\npath="export.rs"\n'
    (work/"Cargo.toml").write_text(manifest,encoding="utf-8")
    shutil.copyfile(ROOT/"Cargo.lock",work/"Cargo.lock")
    modules=["config","draw","glass","history","icon","output","sync","text","trim","ui","update","win"]
    parts=[]
    for module in modules:
        src=ROOT/"src"/(module+".rs")
        if not src.exists():src=ROOT/"src"/module/"mod.rs"
        parts.append(f'#[path=r"{src}"] mod {module};')
    parts.append('''use win::*;
fn main(){
    let cross=ui::overlay::cross_pixmap(2.0).unwrap();
    let (dropper,x,y)=ui::overlay::colors::dropper_pixmap(2.0).unwrap();
    for (name,pic,hx,hy) in [("Cross",&cross,cross.width()/2,cross.height()/2),("Dropper",&dropper,x,y)]{
        std::fs::write(format!("{name}.rgba"),pic.data()).unwrap();
        println!("{name} {} {} {hx} {hy}",pic.width(),pic.height());
    }
}''')
    (work/"export.rs").write_text("\n".join(parts),encoding="utf-8")
    subprocess.run(["cargo","build","--offline","--locked","--release","--quiet","--bin","promo-cursor-export","--target-dir",ROOT/"target"],cwd=work,check=True,stderr=(work/"build.log").open("w",encoding="utf-8"))
    out=subprocess.check_output([ROOT/"target/release/promo-cursor-export.exe"],cwd=work,encoding="utf-8")
    CURSORS.mkdir(exist_ok=True)
    metadata={}
    for row in out.splitlines():
        n,w,h,x,y=row.split()
        im=Image.frombytes("RGBa",(int(w),int(h)),(work/(n+".rgba")).read_bytes()).convert("RGBA")
        im.save(CURSORS/(n+".png"));metadata[n]=[int(x),int(y)]
    (CURSORS/"hotspots.json").write_text(json.dumps(metadata),encoding="utf-8")
WIN={"Arrow":"aero_arrow","Hand":"aero_link","Move":"aero_move","IBeam":"beam_r","SizeWE":"aero_ew","SizeNS":"aero_ns","SizeNWSE":"aero_nwse","SizeNESW":"aero_nesw"}
@lru_cache(maxsize=16)
def cursor(kind):
    if kind in ("Dropper","Cross"):
        return Image.open(CURSORS/(kind+".png")).convert("RGBA"),tuple(json.loads((CURSORS/"hotspots.json").read_text(encoding="utf-8"))[kind])
    data=bytearray((Path(os.environ["WINDIR"])/"Cursors"/(WIN[kind]+".cur")).read_bytes())
    entries=[]
    for i in range(int.from_bytes(data[4:6],"little")):
        w,h,_,_,hx,hy,_,_=struct.unpack_from("<BBBBHHII",data,6+16*i)
        entries.append((w or 256,h or 256,hx,hy))
    w,h,hx,hy=min(entries,key=lambda e:abs(e[0]-64))
    data[2:4]=b"\x01\x00"
    pic=Image.open(io.BytesIO(data)).ico.getimage((w,h)).convert("RGBA")
    if w!=64:pic=pic.resize((64,64),Image.Resampling.LANCZOS)
    return pic,(round(hx*64/w),round(hy*64/h))
if __name__=="__main__":export_app_cursors()
