"""Render the release selftests on invented inputs and export their vector drawing calls."""
from pathlib import Path
import os, json, subprocess, tempfile
from PIL import Image

work=Path('out/.work').resolve()
native=work/'native/target/release/skyshot.exe'
ref=work/'real'
ref.mkdir(exist_ok=True)
surfaces={}
glyphs=[]
def render(key, args, **fixture):
    log=work/(key+'.jsonl')
    log.write_bytes(b'')
    out=ref/(key+'.png')
    with tempfile.TemporaryDirectory(dir=work) as config:
        env={**os.environ,'SKYSHOT_TESTS':'1','SKYSHOT_THEME':'0','SKYSHOT_SELFTEST_SCALE':'1','SKYSHOT_CONFIG_DIR':config,'PROMO_CHART':str(work/'chart.png'),'PROMO_DESK':str(work/'desk.png'),'PROMO_COMMANDS':str(log),**fixture}
        subprocess.run([str(native),*map(str,args),str(out)],env=env,check=True,timeout=45)
    commands=[json.loads(line) for line in log.read_text('utf-8').splitlines()]
    assert commands and out.is_file(), key
    width,height=Image.open(out).size
    for cmd in commands:
        if cmd[0]=='path':
            d=cmd[-1]
            if d not in glyphs:glyphs.append(d)
            cmd[-1]=glyphs.index(d)
    surfaces[key]={'size':[width,height],'commands':commands}
for key,n,v in [('arrow',0,0),('shape',1,1),('pen',2,1),('callout',3,1),('step',4,0),('pixel',5,1),('spot',6,0),('lens',6,1)]:
    render(key,['--selftest'],SKYSHOT_SELFTEST_MARKS=f'sel 140 139 694 416;tool {n} {v}')
for key,env in [('surveyBefore',{}),('surveyAfter',{'PROMO_PRIVATE':'1'})]:
    render(key,['--selftest'],SKYSHOT_SELFTEST_MARKS='sel 140 139 694 416;tool 0 0',PROMO_DESK=str(work/'surveyDesk.png'),**env)
render('menu',['--selftest'],SKYSHOT_SELFTEST_MARKS='sel 140 139 694 416;tool 6 1',PROMO_MENU='1')
render('tray',['--selftest-menu'])
render('history',['--selftest-history'])
render('pinned',['--selftest-history'],PROMO_PINNED='1')
render('code',['--selftest-devices'],SKYSHOT_DEVICES_PAGE='2')
render('join',['--selftest-devices'],SKYSHOT_DEVICES_PAGE='3')
for key,env in [('thumb',{}),('thumbHot',{'SKYSHOT_THUMB_HOVER':'0'})]:
    render(key,['--selftest-thumb',work/'chart.png'],**env)
render('pin',['--selftest-pin',work/'chart.png'],SKYSHOT_PIN_SEND='1')
render('pick',['--selftest-pick'])
for key,env in [('printAuto',{}),('printPortrait',{'SKYSHOT_PRINT_TURN':'portrait'}),('printBW',{'SKYSHOT_PRINT_TURN':'portrait','SKYSHOT_PRINT_BW':'1'}),('printing',{'SKYSHOT_PRINT_TURN':'portrait','SKYSHOT_PRINT_BW':'1','SKYSHOT_PRINT_STATE':'printing'})]:
    render(key,['--selftest-print',work/'surveyPrint.png'],**env)
for key,kind,label,hover in [('pdf','pdf','Saved as PDF',''),('pdfDrag','pdf','Saved as PDF','0'),('film','film','Recording saved',''),('filmTrim','film','Recording saved','4')]:
    render(key,['--selftest-thumb',work/'chart.png'],SKYSHOT_THUMB_KIND=kind,SKYSHOT_THUMB_LABEL=label,SKYSHOT_THUMB_HOVER=hover)
from PIL import ImageDraw
frames=[]
for i in range(32):
    im=Image.open(work/'chart.png').convert('RGB')
    ImageDraw.Draw(im).ellipse((112+8*i,130,124+8*i,142),fill='#ffc759',outline='#123944',width=2)
    frames.append(im)
film=work/'Lowwater.gif'
frames[0].save(film,save_all=True,append_images=frames[1:],duration=100,loop=0)
render('trimWhole',['--selftest-trim',film],SKYSHOT_TRIM_STATE='whole')
for i in range(1,9):
    start=min(i,4)*200
    end=3200-max(0,i-4)*200
    render('trim'+str(i),['--selftest-trim',film],PROMO_HANDLES=f'{start} {end}')
for i in range(8):render('play'+str(i),['--selftest-trim',film],PROMO_PLAY=str(800+i*200))
render('trimSave',['--selftest-trim',film],SKYSHOT_TRIM_STATE='saving')
def rounded(val):
    if isinstance(val,list):return [rounded(x) for x in val]
    if isinstance(val,float):return round(val,3)
    return val
for surface in surfaces.values():surface['commands']=rounded(surface['commands'])
def js(v):return json.dumps(v,separators=(',',':'),ensure_ascii=False)
Path('surfaces.mjs').write_text('// Vector design coordinates from the macos 2.1 print fixtures. No pixel assets.\nexport const glyphs='+js(glyphs)+';\nexport const surfaces={\n'+',\n'.join(js(k)+':'+js(v) for k,v in surfaces.items())+'\n};\n',encoding='utf-8')
