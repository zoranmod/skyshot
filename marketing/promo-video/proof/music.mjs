import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
import {execFileSync} from 'node:child_process';
import {fileURLToPath} from 'node:url';
import {join} from 'node:path';
import {cuts,eventFrames,BEAT,BPM,FPS} from '../timeline.mjs';
import {CUTS,RATE,composeScore} from '../music.mjs';

const out=fileURLToPath(new URL('../out/',import.meta.url));
const ff=process.env.PROMO_FFMPEG||'ffmpeg';
assert.equal(BPM,100);
assert.equal(BEAT,36);
assert.equal(RATE*60/BPM,26460);

function verifySamples(file,format) {
  const wav=readFileSync(file);
  const [left,right]=composeScore(CUTS[format]);
  assert.equal(wav.toString('ascii',0,4),'RIFF');
  assert.equal(wav.readUInt16LE(22),2);
  assert.equal(wav.readUInt32LE(24),RATE);
  assert.equal(wav.readUInt16LE(34),16);
  assert.equal(wav.length,44+left.length*4);
  const mono=new Float32Array(left.length);
  for(let i=0;i<mono.length;i++){
    const l=wav.readInt16LE(44+i*4),r=wav.readInt16LE(46+i*4);
    assert.equal(l,Math.round(Math.max(-1,Math.min(1,left[i]))*32767)||0);
    assert.equal(r,Math.round(Math.max(-1,Math.min(1,right[i]))*32767)||0);
    mono[i]=(l+r)/2;
  }
  return mono;
}

// Compare the decoded AAC waveform to the PCM master around each event. Search a
// 60 ms window to expose a mux/encoder delay even if the edit grid is correct.
function estimateLag(pcm,decoded,origin) {
  let best=-Infinity,index=0;
  function tryLag(lag) {
    let dot=0,a2=0,b2=0;
    for(let j=0;j<3528;j+=4) {
      const a=pcm[origin+j],b=decoded.readInt16LE((origin+j+lag)*2);
      dot+=a*b;a2+=a*a;b2+=b*b;
    }
    const corr=dot/Math.sqrt(a2*b2);
    if(corr>best){best=corr;index=lag;}
  }
  for(let lag=-1320;lag<=1320;lag+=8)tryLag(lag);
  const coarse=index;
  for(let lag=coarse-7;lag<=coarse+7;lag++)tryLag(lag);
  assert.ok(best>.85,'AAC waveform correlation '+best);
  return {lag:index,corr:best};
}
for(const [format,cut] of Object.entries(cuts)){
  const stem='skyshot-'+(format==='wide'?'16x9':'9x16');
  const pcm=verifySamples(join(out,stem+'.wav'),format);
  const aac=execFileSync(ff,['-v','error','-i',join(out,stem+'.mp4'),'-map','0:a:0','-af','pan=mono|c0=0.5*c0+0.5*c1','-ar',String(RATE),'-f','s16le','pipe:1'],{maxBuffer:20e6,windowsHide:true});
  const events=eventFrames(cut);
  let maxLag=0,minCorrelation=1;
  for(const event of events){
    const beat=(event.bar-1)*4+(event.beat-1);
    assert.equal(event.frame,beat*BEAT);
    assert.equal(event.offset,0);
    const origin=event.frame*RATE/FPS;
    assert.equal(origin,beat*26460);
    const {lag,corr}=estimateLag(pcm,aac,origin);
    maxLag=Math.max(maxLag,Math.abs(lag));minCorrelation=Math.min(minCorrelation,corr);
  }
  assert.ok(maxLag*1000/RATE<20);
  console.log(format,events.length+' cues; all WAV samples verified; maximum decoded AAC lag '+(maxLag*1000/RATE).toFixed(3)+' ms; minimum correlation '+minCorrelation.toFixed(3));
}
