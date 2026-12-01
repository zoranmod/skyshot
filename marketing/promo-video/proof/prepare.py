"""Prepare a disposable copy of v1.11.0's Windows selftests. Run from promo-video."""
from pathlib import Path
import io, subprocess, sys, zipfile

tag = 'v1.11.0'
root = Path('out/.work/native')
root.mkdir(exist_ok=True, parents=True)
archive = subprocess.check_output(['git', '-C', sys.argv[1], 'archive', '--format=zip', tag, 'src', 'Cargo.toml', 'Cargo.lock', 'build.rs', 'assets'])
zipfile.ZipFile(io.BytesIO(archive)).extractall(root)
src = root/'src'
def change(path, fn):
    f = src/path
    f.write_text(fn(f.read_text(encoding='utf-8')), encoding='utf-8')
def inject(s, name, code):
    i = s.index('{', s.index('pub fn '+name+'('))+1
    return s[:i]+'\n    '+code+s[i:]
# Log coordinates and paths, never pixels. Drawing still proceeds through tiny-skia.
change('main.rs', lambda s: s.replace('mod config;', 'mod promo;\nmod config;').replace('    run();','    assert!(test_mode() && std::env::var_os("SKYSHOT_CONFIG_DIR").is_some());\n    assert!(matches!(std::env::args().nth(1).as_deref(), Some("--selftest"|"--selftest-thumb"|"--selftest-pin"|"--selftest-devices"|"--selftest-menu"|"--selftest-history")));\n    run();'))
(src/'promo.rs').write_text(r'''
use std::io::Write;
use tiny_skia::{Path,PathSegment};
pub fn emit(v: serde_json::Value) {
    if let Some(f) = std::env::var_os("PROMO_COMMANDS") {
        writeln!(std::fs::OpenOptions::new().create(true).append(true).open(f).unwrap(),"{}",v).unwrap();
    }
}
pub fn glyph(p:&Path,cx:f32,cy:f32,k:f32,rgb:u32,width:f32) {
    let mut d=String::new();
    for seg in p.segments() {
        d.push_str(&match seg {
            PathSegment::MoveTo(a)=>format!("M{} {}",a.x,a.y),
            PathSegment::LineTo(a)=>format!("L{} {}",a.x,a.y),
            PathSegment::QuadTo(a,b)=>format!("Q{} {} {} {}",a.x,a.y,b.x,b.y),
            PathSegment::CubicTo(a,b,c)=>format!("C{} {} {} {} {} {}",a.x,a.y,b.x,b.y,c.x,c.y),
            PathSegment::Close=>"Z".into()
        });
    }
    emit(serde_json::json!(["path",cx,cy,k,rgb,width,d]));
}
''', encoding='utf-8')
def trace(s):
    args={'fill_rrect':'x,y,w,h,r,rgb,a','stroke_rrect':'x,y,w,h,r,sw,rgb,a','fill_circle':'cx,cy,r,rgb,a','stroke_circle':'cx,cy,r,w,rgb,a','fill_rect':'x,y,w,h,rgb,a','draw_logo':'x,y,s','draw_color_wheel':'cx,cy,r'}
    for name, fields in args.items(): s=inject(s,name,'crate::promo::emit(serde_json::json!(["'+name+'",'+fields+']));')
    i=s.index('pub fn draw_icon('); j=s.index('pub fn draw_color_wheel(',i)
    sec=s[i:j]
    for match,width in [('pm.fill_path(&p,','0.0'),('pm.stroke_path(&p, &paint(rgb, 255), &stroke','stroke.width'),('pm.stroke_path(&p, &paint(rgb, 255), &thin','thin.width')]:
        sec=sec.replace(match,'crate::promo::glyph(&p,cx,cy,k,rgb,'+width+');\n        '+match)
    return s[:i]+sec+s[j:]
change('draw.rs',trace)
change('glass.rs', lambda s:s.replace('    match bd {','    crate::promo::emit(serde_json::json!(["glass",x,y,w,h,r, if bd.is_some() { glass_rgb() } else { solid_rgb() }, if bd.is_some() {tint} else {255}]));\n    match bd {',1))
change('win/text.rs',lambda s:inject(inject(s,'draw','crate::promo::emit(serde_json::json!(["text",x,y,s,([13.0,13.0,11.5,15.0][font as usize]*scale),([400,600,400,600][font as usize]),rgb,alpha]));'),'draw_px','crate::promo::emit(serde_json::json!(["text",x,y,s,px,600,rgb,255]));'))
# The source of capture_rect is replaced entirely, including the hardware fallback.
change('win/capture.rs',lambda s:s[:s.index('pub fn capture_rect(')]+'''
pub fn capture_rect(x:i32,y:i32,w:i32,h:i32,_cursor:bool)->Option<Shot>{
    Some(Shot{x,y,w,h,px:[0x3a,0x34,0x2e,255].repeat((w*h) as usize)})
}
''')
def overlay(s):
    a=s.index('    open(false);',s.index('pub fn selftest('))
    b=s.index('        if let Ok(spec)',a)
    return s[:a]+'''    let img = (|| {
        let pic=output::decode_png(&std::fs::read(std::env::var("PROMO_DESK").ok()?).ok()?)?;
        let (w,h)=(pic.w as i32,pic.h as i32);
        let shot=Shot{x:0,y:0,w,h,px:pic.px};
        let mut pixels=shot.px.clone();
        let frame=pixels.as_mut_slice();
        let mut ov=Overlay::new(shot,1.0,false,None,vec![],vec![R{l:0,t:0,r:w,b:h}],0xffcc00,4.0);
        let ov=&mut ov;
'''+s[b:].replace('    });\n    if let Some(d) = img','    })();\n    if let Some(d) = img',1)
change('win/overlay.rs',overlay)
change('win/devices.rs',lambda s:s.replace('Some(("482915".into(), 104))','Some(("482631".into(), 118))').replace('(Page::Join, "48291", "The code was not accepted")','(Page::Join, "48263", "")'))
change('win/history.rs',lambda s:s.replace('IBAN DE00 0000 0000 0000 0000 00','East bank at low tide').replace('pinned: true, pin_at: now - 100','pinned: std::env::var_os("PROMO_PINNED").is_some(), pin_at: now - 100').replace('Meeting moved to Thursday at 10','North channel survey').replace('https://github.com/zoranmod/skyshot/releases','Depth at buoy seven').replace(r'Dear Ana,\nthanks for the note. The plan cczsd is attached.','Bluewater index').replace('cargo build --release','Sounding 07').replace('OFFICE-PC','Chart desk').replace('selected: 2, hover: if pinned { None } else { Some(Item::Row(2)) }','selected: 0, hover: Some(Item::RowPin(0))'))
change('win/flyout.rs',lambda s:s.replace('hover: Some(Item::Act(0)), x, y, tracking: false','hover: Some(Item::Act(3)), x, y, tracking: false'))

# Populate only made-up history entries and capture the native row confirmation.
import re
change('win/history.rs',lambda s:re.sub(r'"Dear Ana,.*?"\.into\(\)', '"South reach index".into()',s).replace('flash: pinned.then_some((1, 0.2, Did::Pasted))','flash: std::env::var_os("PROMO_PINNED").is_some().then_some((0, 0.2, Did::Pinned))'))
change('win/overlay.rs',lambda s:s.replace('ov.compose(frame, ov.bounds());\n            let full', 'if std::env::var_os("PROMO_MENU").is_some() { ov.open_menu(160,140); }\n            ov.compose(frame, ov.bounds());\n            let full',1))

change('win/history.rs',lambda s:s.replace('text: "North channel survey".into()', 'image: "lowwater".into(), size: (554,277)'))
change('history.rs',lambda s:inject(s,'thumb','if e.image == "lowwater" { let img=crate::output::decode_png(&std::fs::read(std::env::var("PROMO_CHART").ok()?).ok()?)?; let img=crate::output::shrink(&img,92,60); return Some((img.w,img.h,img.px)); }'))
