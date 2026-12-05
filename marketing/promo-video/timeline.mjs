// All times in the score are whole beats. Event frames are zero-based.
export const FPS = 30;
export const BPM = 120;
export const BEAT = FPS * 60 / BPM;
export const BAR = BEAT * 4;

export const SELECTED_EDIT='replace';
const storyboard=[
 ['hook',['Drag.','Copied.'],'Ctrl-drag or use the middle button. Release to copy.'],
 ['quick',['One more','capture.'],'Take the same area again, or copy the window in front.'],
 ['private',['Keep it','private.'],'One click blurs sensitive details in the selection.'],
 ['print',['On paper.'],'Choose how the screenshot fits the sheet. See the result before printing.'],
 ['pdf',['Drop it in.'],'Drag the saved PDF from its corner card into your draft.'],
 ['trim',['Keep the','good part.'],'Trim the recording and save a new copy without re-encoding.'],
 ['history',['Keep it','handy.'],'Pin a clipboard entry you come back to.'],
 ['scroll',['The whole','page.'],'Stitch a long page into one picture.'],
 ['devices',['Pin it','on a Mac.'],'Send a floating screenshot to another computer in your group.'],
 ['end',[], '']
].map(([id,title,sub])=>({id,title,sub}));
const bars={
 retain:{wide:[2.5,1.5,4,4,2,4,1.5,1.5,6,2],tall:[2,1,3,2.5,1.5,2.5,1,1,3.5,1.5]},
 replace:{wide:[2.5,0,5,4.5,2,4.5,1.5,1.5,5,2],tall:[2,0,3.5,3,1.5,3,1,1,3,2]}
};
export function makeCuts(edit){
 return Object.fromEntries(['wide','tall'].map(format=>{
  let frames=0;const starts=[],scenes=[];
  bars[edit][format].forEach((bars,i)=>{if(bars){starts.push(frames);scenes.push(storyboard[i]);frames+=bars*BAR;}});
  return [format,{format,edit,frames,starts,scenes,width:format==='wide'?1920:1080,height:format==='wide'?1080:1920}];
 }));
}
export const cuts=makeCuts(SELECTED_EDIT),scenes=cuts.wide.scenes;
function cue(id,kind,wide,tall){return {id,kind,wide,tall};}
export const EVENTS={
 hook:[cue('print-screen','key',1,1),cue('drag-start','press',2,2),cue('drag-copy','shutter',4,3)],
 quick:[cue('tide-update','tap',1,1),cue('repeat-area','shutter',2,2),cue('front-window','shutter',4,3)],
 private:[cue('select-survey','press',1,1),cue('mark-survey','stroke',3,2),cue('hide-details','brush',8,6)],
 print:[cue('open-print','key',1,1),cue('portrait','switch',5,3),cue('monochrome','switch',9,5),cue('print-sheet','confirm',13,8)],
 pdf:[cue('pdf-saved','confirm',1,1),cue('pdf-drag','press',3,2),cue('pdf-drop','tap',6,4)],
 trim:[cue('film-saved','confirm',1,1),cue('open-trim','open',3,2),cue('trim-start','press',5,3),cue('trim-end','press',8,5),cue('play-trim','click',10,7),cue('save-trim','confirm',14,9)],
 history:[cue('tray-open','open',0,0),cue('history-open','open',2,1),cue('entry-pin','click',4,2)],
 scroll:[cue('scroll-start','click',0,0),cue('seam-one','stitch',2,1),cue('seam-two','stitch',3,2),cue('page-saved','confirm',5,3)],
 devices:[cue('pin-picture','click',2,1),cue('pin-menu','open',5,3),cue('select-mac','click',9,6),cue('pin-arrives','pair',12,8)],
 end:[cue('feather','resolve',1,1)]
};
const localBeat=(e,format)=>e[format];
export const clamp = (n, a = 0, b = 1) => Math.min(b, Math.max(a, n));
export const mix = (a, b, p) => a + (b - a) * p;
export const smooth = n => { const p = clamp(n); return p * p * (3 - 2 * p); };
export const ease = n => 1 - (1 - clamp(n)) ** 3;
export const ramp = (t, start, duration) => smooth((t - start) / duration);

export function atFrame(cut, frame) {
  frame = clamp(Math.round(frame), 0, cut.frames - 1);
  const index = cut.starts.findLastIndex(start => start <= frame);
  const start = cut.starts[index], end = cut.starts[index + 1] ?? cut.frames;
  return { ...cut.scenes[index], index, frame, start, end, local: (frame - start) / FPS,
    length: (end - start) / FPS, beat: (frame - start) / BEAT, format: cut.format };
}

export function eventFrames(cut) {
  return cut.scenes.flatMap(({ id: scene }, index) => EVENTS[scene].map(event => ({
    scene, id: event.id, kind: event.kind, frame: cut.starts[index] + BEAT * localBeat(event,cut.format,cut.edit),
  })));
}

// Local beats for draw(t); the sound team uses eventFrames(cuts.wide) or eventFrames(cuts.tall).
export const cueBeats = (id, format, edit=SELECTED_EDIT) => Object.fromEntries(EVENTS[id].map(c => [c.id, localBeat(c,format,edit)]));
