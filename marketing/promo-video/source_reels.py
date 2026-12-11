"""Store the exact PNG pixels as compact lossless reels, with each source frame addressable."""
import os,subprocess,sys
from native_assets import OUT,RAW
from takes import TAKES
FF=os.environ.get("PROMO_FFMPEG","ffmpeg")
def archive():
    dst=OUT/"recordings";dst.mkdir(exist_ok=True)
    for name,t in TAKES.items():
        files=["-framerate","60","-start_number","0","-i",str(RAW/name/"frame-%05d.png"),"-frames:v",str(t["end"])]
        path=dst/(name+".mkv")
        subprocess.run([FF,"-v","error","-y",*files,"-c:v","libx264rgb","-threads","3","-preset","veryfast","-crf","0","-g","60",str(path)],check=True)
        def digest(args):
            return subprocess.check_output([FF,"-v","error",*args,"-pix_fmt","rgb24","-f","hash","-hash","sha256","-"],encoding="utf-8").strip()
        original=digest(files);stored=digest(["-i",str(path)])
        assert original==stored,(name,original,stored)
        (dst/(name+".sha256")).write_text(original+"\n",encoding="utf-8")
        print(name,t["end"],original,flush=True)
if __name__=="__main__":archive()
