import test from 'node:test';
import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
import {cuts,edit,FPS,BEAT,BAR,BPM,atFrame,cueCsv,eventFrames} from './timeline.mjs';
test('native frame clock and 4/4 tempo use an integer beat',()=>{
  assert.equal(FPS,60);assert.equal(BPM,100);assert.equal(BEAT,36);assert.equal(BAR,144);
});
for(const c of Object.values(cuts)){
 test(c.format+' covers the edit with contiguous native frame indices',()=>{
  assert.equal(c.frames,c.format==='wide'?3600:2808);
  assert.equal(atFrame(c,-10).frame,0);assert.equal(atFrame(c,c.frames).frame,c.frames-1);
  const ptr=new Map();
  for(const s of c.scenes){
   assert.equal(atFrame(c,s.start).source,s.first);assert.equal(atFrame(c,s.end-1).source,s.last-1);
   if(!edit.cues[s.take])continue;
   if(!ptr.has(s.take))ptr.set(s.take,readFileSync(new URL('./recording-logs/'+s.take+'/pointer.csv',import.meta.url),'utf8').trim().split(/\r?\n/).slice(1));
   const rows=ptr.get(s.take);for(let f=s.start;f<s.end;f++){
    const index=atFrame(c,f).source;assert.equal(Number(rows[index].split(',')[0]),index);
   }
  }
 });
 test(c.format+' cue provenance, musical offset and principal downbeats',()=>{
  const e=eventFrames(c);assert.ok(e.length>=20);
  for(const [i,k] of e.entries()){
   assert.ok(Math.abs(k.offset)<20);assert.ok(!i||e[i-1].frame<k.frame);
   assert.equal(atFrame(c,k.frame).source,k.source);
   if(['Open one ring','Open two rings','Finish arrow / ring returns','Sample chart pixel','Choose custom tone','Finish coloured arrow','Copy marked chart','Open toolbar','Open menu at 60%','Open menu at 140%'].includes(k.id))assert.equal(k.beat,1);
  }
  assert.ok(e.some(k=>k.id==='Sample chart pixel'));assert.ok(e.some(k=>k.id==='Choose custom tone'));
 });
}
test('delivered cue sheet is derived from both edits and the native logs',()=>{
 assert.equal(readFileSync(new URL('./CUES.csv',import.meta.url),'utf8').replaceAll('\r\n','\n'),cueCsv());
});

test('native pointer holds for a full beat after opening, finishing and picking',()=>{
 for(const [take,frame] of [['one',72],['two',72],['one',360],['two',360],['bar',504],['bar',936]]){
   const rows=readFileSync(new URL('./recording-logs/'+take+'/pointer.csv',import.meta.url),'utf8').trim().split(/\r?\n/).slice(1);
   const pos=i=>rows[i].split(',').slice(1,3);
   for(let i=0;i<BEAT;i++)assert.deepEqual(pos(frame+i),pos(frame));
 }
});
