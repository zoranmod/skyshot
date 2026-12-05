// Export the two website poster proposals and cue table, then verify both mixes.
import assert from 'node:assert/strict';
import {execFileSync} from 'node:child_process';
import {readFileSync, mkdirSync, writeFileSync} from 'node:fs';
import {fileURLToPath} from 'node:url';
import {dirname,join} from 'node:path';
import {cuts, eventFrames, FPS} from '../timeline.mjs';
const root=fileURLToPath(new URL('../',import.meta.url)),out=join(root,'out');
const ff=process.env.PROMO_FFMPEG||'ffmpeg';
const probe=process.env.PROMO_FFPROBE||(process.env.PROMO_FFMPEG?join(dirname(ff),'ffprobe.exe'):'ffprobe');
function run(tool,args){return execFileSync(tool,args,{encoding:'utf8',windowsHide:true});}
function videoHash(file){return run(ff,['-v','error','-i',file,'-map','0:v:0','-c:v','copy','-f','hash','-hash','sha256','-']).trim();}
const wide=eventFrames(cuts.wide),tall=eventFrames(cuts.tall);
writeFileSync(join(root,'CUES.csv'),['scene,event,kind,wide_frame,tall_frame',...wide.map((e,i)=>[e.scene,e.id,e.kind,e.frame,tall[i].frame].join(','))].join('\n')+'\n');
mkdirSync(join(root,'posters'),{recursive:true});
for(const [format,cut] of Object.entries(cuts)){
  const name='skyshot-'+(format==='wide'?'16x9':'9x16');
  const mixed=join(out,name+'.mp4'),silent=join(out,name+'-silent.mp4');
  const meta=JSON.parse(run(probe,['-v','error','-show_format','-show_streams','-of','json',mixed]));
  const [v,a]=meta.streams;
  assert.equal(meta.streams.length,2);assert.equal(v.codec_name,'h264');assert.equal(+v.nb_frames,cut.frames);
  assert.equal(a.codec_name,'aac');assert.equal(a.channels,2);assert.equal(a.sample_rate,'44100');
  for(const seconds of [v.duration,a.duration,meta.format.duration])assert.ok(Math.abs(+seconds-cut.frames/FPS)<=.024);
  const bytes=readFileSync(mixed);
  assert.ok(bytes.length<15e6);assert.ok(bytes.indexOf(Buffer.from('moov'))>=0 && bytes.indexOf(Buffer.from('moov'))<bytes.indexOf(Buffer.from('mdat')));
  run(ff,['-v','error','-xerror','-i',mixed,'-map','0','-f','null','-']);
  assert.equal(videoHash(mixed),videoHash(silent));
  const cue=format==='wide'?'monochrome':'drag-copy';
  const frame=eventFrames(cut).find(e=>e.id===cue).frame+15;
  const file=join(root,'posters','video-'+format+'.webp');
  run(ff,['-v','error','-y','-i',silent,'-vf','select=eq(n\\,'+frame+')','-frames:v','1','-c:v','libwebp','-quality','92',file]);
  console.log(name+'.mp4',bytes.length,'bytes • decoded • stereo AAC • picture matches silent master • poster frame',frame);
}
