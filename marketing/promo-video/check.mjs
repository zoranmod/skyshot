// Validate the actual delivery files. Missing files and unexpected streams are failures.
import {spawnSync} from 'node:child_process';
import {readFileSync} from 'node:fs';
import {dirname,join} from 'node:path';
import {fileURLToPath} from 'node:url';
import {FPS,cuts} from './timeline.mjs';
const out=join(dirname(fileURLToPath(import.meta.url)),'out');
function run(exe,args){
  const p=spawnSync(exe,args,{encoding:'utf8',windowsHide:true});
  if(p.error || p.status!==0 || p.stderr.trim())throw new Error(p.error?.message || p.stderr.trim() || 'exit '+p.status);
  return p.stdout;
}
function atoms(data){
  const names=[];
  for(let off=0;off<data.length;){
    if(off+8>data.length)throw new Error('incomplete MP4 box');
    let size=data.readUInt32BE(off),header=8;
    if(size===1){size=Number(data.readBigUInt64BE(off+8));header=16;}
    if(size===0)size=data.length-off;
    if(size<header || off+size>data.length)throw new Error('invalid MP4 box length');
    names.push(data.toString('ascii',off+4,off+8));off+=size;
  }return names;
}
for(const [format,c] of Object.entries(cuts)){
  const name='skyshot-'+(format==='wide'?'16x9':'9x16')+'-silent.mp4',file=join(out,name);
  try{
    const data=readFileSync(file),boxes=atoms(data);
    if(data.length>=15_000_000)throw new Error('15 MB size limit exceeded');
    if(!boxes.includes('moov') || !boxes.includes('mdat') || boxes.indexOf('moov')>boxes.indexOf('mdat'))throw new Error('missing faststart');
    const ff=process.env.PROMO_FFMPEG || 'ffmpeg';
    const probe=process.env.PROMO_FFPROBE || (process.env.PROMO_FFMPEG?join(dirname(ff),'ffprobe.exe'):'ffprobe');
    const meta=JSON.parse(run(probe,['-v','error','-show_streams','-show_format','-of','json',file]));
    if(meta.streams.length!==1)throw new Error('expected one silent video stream');
    const v=meta.streams[0];
    if(v.codec_type!=='video' || v.codec_name!=='h264' || v.pix_fmt!=='yuv420p')throw new Error('wrong video codec or pixel format');
    if(v.width!==c.width || v.height!==c.height)throw new Error('wrong dimensions');
    if(v.avg_frame_rate!==FPS+'/1' || v.r_frame_rate!==FPS+'/1' || Number(v.nb_frames)!==c.frames)throw new Error('wrong frame rate or frame count');
    if(Math.abs(Number(v.duration)-c.frames/FPS)>.001 || Math.abs(Number(meta.format.duration)-c.frames/FPS)>.001)throw new Error('wrong duration');
    run(ff,['-v','error','-xerror','-i',file,'-map','0:v:0','-f','null','-']);
    console.log('OK',name,v.width+'x'+v.height,c.frames+' frames',v.duration+' s',(data.length/1e6).toFixed(2)+' MB','silent, faststart, decoded');
  }catch(err){console.error('FAIL',name,err.message);process.exitCode=1;}
}
