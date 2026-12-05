import assert from 'node:assert/strict';
import test from 'node:test';
import { BAR, BEAT, BPM, FPS, EVENTS, atFrame, makeCuts, cueBeats, cuts, eventFrames, scenes } from './timeline.mjs';

test('the score is 4/4 at 120 BPM and 30 fps',()=>{
  assert.equal(BPM,120);assert.equal(FPS,30);assert.equal(60/BPM*FPS,BEAT);assert.equal(BEAT,15);assert.equal(BAR,60);
});
for(const [edit,lengths] of [['retain',[58,39]],['replace',[57,40]]]){
 test(edit+' durations, cuts, cue order and seek boundaries',()=>{
  for(const [i,cut] of Object.values(makeCuts(edit)).entries()){
   assert.equal(cut.frames,lengths[i]*FPS);
   assert.equal(cut.scenes.some(s=>s.id==='quick'),edit==='retain');
   for(const [j,start] of cut.starts.entries()){
    assert.equal(start%BEAT,0);
    assert.equal(atFrame(cut,start).id,cut.scenes[j].id);
    assert.equal(atFrame(cut,(cut.starts[j+1]??cut.frames)-1).id,cut.scenes[j].id);
   }
   const events=eventFrames(cut);
   assert.equal(new Set(events.map(e=>e.id)).size,events.length);
   for(const [j,e] of events.entries()){
    assert.equal(e.frame%BEAT,0);assert.equal(atFrame(cut,e.frame).id,e.scene);
    assert.ok(e.kind && (!j || events[j-1].frame<e.frame));
   }
  }
 });
}
test('seeking clamps to the first and last frames, including the preview endpoint',()=>{
  for(const c of [...Object.values(makeCuts('replace')),...Object.values(makeCuts('retain'))]){
    assert.equal(atFrame(c,-1).frame,0);assert.equal(atFrame(c,c.frames).frame,c.frames-1);
  }
});
