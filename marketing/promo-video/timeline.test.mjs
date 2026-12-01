import assert from 'node:assert/strict';
import test from 'node:test';
import { BAR, BEAT, BPM, FPS, EVENTS, atFrame, makeCuts, cueBeats, cuts, eventFrames, scenes } from './timeline.mjs';

test('the score is 4/4 at 120 BPM and 30 fps',()=>{
  assert.equal(BPM,120);assert.equal(FPS,30);assert.equal(60/BPM*FPS,BEAT);assert.equal(BEAT,15);assert.equal(BAR,60);
});
test('both edits have the specified duration, scene order and beat-aligned cuts',()=>{
  const ids=['hook','quick','pin','markup','history','scroll','devices','end'];
  assert.deepEqual(scenes.map(s=>s.id),ids);
  for(const c of [...Object.values(makeCuts('feature')),...Object.values(makeCuts('compact'))]){
    const seconds=c.edit==='feature' ? (c.format==='wide'?[0,5,11,17,29,35,40,47,52]:[0,4,8,12,20,24,27,32,36]) : (c.format==='wide'?[0,4,9,15,26,32,37,44,48]:[0,3,7,11,18,22,25,29,32]);
    assert.deepEqual([...c.starts,c.frames],seconds.map(s=>s*FPS));
    for(let i=0;i<ids.length;i++){
      assert.equal(c.starts[i]%BEAT,0);assert.equal(atFrame(c,c.starts[i]).id,ids[i]);
      assert.equal(atFrame(c,(c.starts[i+1]??c.frames)-1).id,ids[i]);
    }
  }
});
test('each sound hook identifies one actual picture cue, in order, inside its scene',()=>{
  for(const c of [...Object.values(makeCuts('feature')),...Object.values(makeCuts('compact'))]){
    const events=eventFrames(c);
    assert.deepEqual(events,eventFrames(c));
    assert.equal(events.length,34);assert.equal(new Set(events.map(e=>e.id)).size,34);
    for(const [i,event] of events.entries()){
      const frame=atFrame(c,event.frame);
      assert.equal(frame.id,event.scene);assert.ok(event.frame>frame.start && event.frame<frame.end);
      assert.equal(frame.beat,cueBeats(frame.id,c.format,c.edit)[event.id]);
      assert.equal(event.frame%BEAT,0);assert.ok(event.kind);
      if(i>0)assert.ok(event.frame>events[i-1].frame);
    }
    assert.deepEqual(Object.keys(EVENTS),scenes.map(s=>s.id));
  }
});
test('seeking clamps to the first and last frames, including the preview endpoint',()=>{
  for(const c of [...Object.values(makeCuts('feature')),...Object.values(makeCuts('compact'))]){
    assert.equal(atFrame(c,-1).frame,0);assert.equal(atFrame(c,c.frames).frame,c.frames-1);
  }
});
