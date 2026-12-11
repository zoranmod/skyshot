"""Record on the pinned application's 60 Hz clock. Frame numbers below address input events."""
from pathlib import Path
from concurrent.futures import ThreadPoolExecutor
import csv,json,os,subprocess,sys,tempfile
from PIL import Image
from native_assets import RAW,MAP,EXE,make_map,capture
from shell_sample import menu_sample

FPS=60
CROP=(160,80,2080,1580)
LOGS=Path(__file__).resolve().parent/"recording-logs"
# Explicit up events identify the precise frame of each menu entrance and completed mark.
SELECT=[(0,"move 460 290"),(0,"down 460 290"),(16,"glide 1340 820 0.907"),(72,"up 1340 820")]
def take(menu,end,steps,size=100):
    return dict(menu=menu,size=size,end=end,steps=steps)
TAKES={
"one":take(1,648,SELECT+[
    (112,"glide 1340 592 0.403"),(144,"glide 1453 619 0.317"),(180,"glide 1340 682 0.403"),
    (252,"click 1340 682"),(253,"glide 688 590 0.490"),(288,"down 688 590"),
    (289,"glide 938 784 0.965"),(360,"up 938 784"),(396,"glide 1188 752 0.605"),(504,"click 1188 752")]),
"two":take(2,720,SELECT+[
    (110,"glide 1486 985 0.475"),(144,"click 1486 985"),(170,"glide 1558 1052 0.230"),
    (189,"glide 1636 931 0.302"),(216,"glide 1659 806 0.317"),(288,"click 1659 806"),
    (289,"glide 688 590 0.461"),(324,"down 688 590"),(325,"glide 938 784 0.490"),
    (360,"up 938 784"),(396,"glide 1176 759 0.605"),(504,"click 1176 759")]),
"bar":take(0,1224,SELECT+[
    (110,"glide 310 882 0.605"),(187,"glide 558 977 0.432"),(252,"click 558 977"),
    (261,"glide 1000 978 0.605"),(288,"recent 367772 B75A35 D9BE88"),(360,"click 1000 978"),
    (380,"glide 912 1332 0.490"),(432,"click 912 1332"),
    (438,"glide 931 785 0.720"),(482,"glide 939 791 0.230"),(504,"click 939 791"),
    (557,"glide 1000 978 0.518"),(612,"click 1000 978"),
    (625,"glide 1127 1332 0.518"),(684,"click 1127 1332"),
    (710,"glide 1000 1069 0.432"),(756,"down 1000 1069"),(757,"glide 1101 1163 0.648"),
    (828,"up 1101 1163"),(842,"glide 1000 1177 0.346"),(936,"click 1000 1177"),
    (980,"glide 680 570 0.576"),(1008,"down 680 570"),(1009,"glide 940 784 0.806"),(1080,"up 940 784")]),
}
for size in (60,140):
    TAKES["size"+str(size)]=take(1,238,[(0,"move 460 290"),(0,"down 460 290"),(3,"glide 1340 820 0.504"),
        (36,"up 1340 820"),(81,f"glide 1340 {820-round(230*size/100)} 0.432")],size)

def record(name):
    t=TAKES[name];dest=RAW/name;dest.mkdir(exist_ok=True,parents=True)
    with Image.open(MAP) as im:
        assert im.mode=="RGB" and im.size==(2560,1600)
        im.verify()
    with tempfile.TemporaryDirectory(dir=RAW) as tmp:
        cfg={"theme":0,"capture_menu":t["menu"],"menu_size":t["size"],"menu_focus":1,
             "menu_far":50,"menu_labels":False,"keep_selection":False}
        (Path(tmp)/"config.json").write_text(json.dumps(cfg),encoding="utf-8")
        # The final move holds the actual last pointer location by doing no work.
        steps=[(0,"monitor 0 0 2560 1600"),(0,f"menu {t['menu']}"),*t["steps"],(t["end"]-1,"monitor 0 0 2560 1600")]
        script=";".join(f"{f/60:.10f} {s}" for f,s in steps)
        env={k:v for k,v in os.environ.items() if not k.startswith("SKYSHOT_")}
        env.update(SKYSHOT_TESTS="1",SKYSHOT_SELFTEST_SCALE="2",SKYSHOT_SELFTEST_SCREEN=str(MAP),
                   SKYSHOT_CONFIG_DIR=tmp,SKYSHOT_FILM=script,SKYSHOT_FILM_FPS="60",SKYSHOT_FILM_TAIL="0.010",
                   SKYSHOT_FILM_CROP=" ".join(map(str,CROP)))
        subprocess.run([EXE,"--selftest-film",dest],env=env,check=True,timeout=1200,capture_output=True)
    log=LOGS/name;log.mkdir(parents=True,exist_ok=True)
    for file in ("pointer.csv","events.csv"):
        text=(dest/file).read_text(encoding="utf-8")
        (log/file).write_text(text,encoding="utf-8",newline="\n")
    with (dest/"pointer.csv").open(encoding="utf-8") as f:rows=list(csv.DictReader(f))
    assert len(rows)==t["end"] and all((dest/f"frame-{i:05}.png").is_file() for i in range(len(rows)))
    print(name,len(rows),"frames",flush=True)

def windows():
    for i in range(3):
        capture(f"welcome{i}",menu=i,window="welcome",environment={"SKYSHOT_WELCOME_PAGE":"2","SKYSHOT_WELCOME_HOVER":str(i),"SKYSHOT_WELCOME_TIME":"1.5"})
    for n in (60,140):capture("settings"+str(n),menu=1,size=n,window="settings",environment={"SKYSHOT_SETTINGS_TAB":"2"})
    for n in ("menu","history","pin","devices","trim","print"):
        capture(n,window=n,environment={"SKYSHOT_DEVICES_PAGE":"1","SKYSHOT_DEVICES_HOVER":"1"} if n=="devices" else {})
    capture("explorer",window="settings",settings={"desktop_menu":True},environment={"SKYSHOT_SETTINGS_TAB":"1"})
    menu_sample()
if __name__=="__main__":
    make_map()
    names=sys.argv[1:] or ["one","two","bar","size60","size140","windows"]
    with ThreadPoolExecutor(max_workers=3) as workers:
        list(workers.map(lambda n:windows() if n=="windows" else record(n),names))
