// All times in the score are whole beats. Event frames are zero-based.
export const FPS = 30;
export const BPM = 120;
export const BEAT = FPS * 60 / BPM;
export const BAR = BEAT * 4;

export const SELECTED_EDIT = 'feature';
export const scenes = [
  { id:'hook', title:['Drag.','Copied.'], sub:'Ctrl-drag or use the middle button. Release to copy.' },
  { id:'quick', title:['One more','capture.'], sub:'Take the same area again, or copy the window in front.' },
  { id:'pin', title:['Keep it','in sight.'], sub:'Pin a capture above your work. Pull a corner to resize.' },
  { id:'markup', title:['Make your','point.'], sub:'Seven tool families, right beside the shot.' },
  { id:'history', title:['Keep the','good ones.'], sub:'Pin the clipboard entries you come back to.' },
  { id:'scroll', title:['The whole','page.'], sub:'Stitch a long page into one picture.' },
  { id:'devices', title:['Copy here.','Paste there.'], sub:'Directly, on your network. No account, no server.' },
  { id:'end' },
];
export const bars = {
  feature:{wide:[2.5,3,3,6,3,2.5,3.5,2.5], tall:[2,2,2,4,2,1.5,2.5,2]},
  compact:{wide:[2,2.5,3,5.5,3,2.5,3.5,2], tall:[1.5,2,2,3.5,2,1.5,2,1.5]},
};
export function makeCuts(edit) {
  return Object.fromEntries(['wide','tall'].map(format=>{
    let frames=0;
    const starts=bars[edit][format].map(n=>{const start=frames; frames+=n*BAR; return start;});
    const wide=format==='wide';
    return [format,{edit,format,width:wide?1920:1080,height:wide?1080:1920,starts,frames}];
  }));
}
export const cuts=makeCuts(SELECTED_EDIT);
// Each row gives local beats for feature wide/tall. Optional last two override compact.
function cue(id,kind,wide,tall,compactWide=wide,compactTall=tall) {
  return {id,kind,wide,tall,compactWide,compactTall};
}
export const EVENTS={
  hook:[cue('print-screen','key',1,1),cue('drag-start','press',2,2),cue('drag-copy','shutter',4,3)],
  quick:[cue('tide-update','tap',2,1),cue('repeat-area','shutter',4,3),cue('front-window','shutter',8,5,7,5)],
  pin:[cue('thumb-hover','open',2,1),cue('thumb-pin','click',4,3),cue('corner-grab','press',7,5),cue('pin-resized','confirm',9,6)],
  markup:[cue('tool-open','open',1,1),cue('bent-arrow','stroke',3,2),cue('shape','tap',6,4,5,3),
    cue('highlighter','brush',8,5,7,4),cue('callout','tap',10,7,9,6),cue('step','tap',13,8,12,7),
    cue('pixelate','brush',15,10,14,8),cue('spotlight','switch',18,12,17,10),cue('lens','tap',20,13,19,11),cue('capture-menu','open',22,15,21,13)],
  history:[cue('tray-open','open',1,1),cue('history-open','open',4,3),cue('entry-pin','click',8,5)],
  scroll:[cue('scroll-start','click',1,1),cue('seam-one','stitch',3,2),cue('seam-two','stitch',6,4),cue('page-saved','confirm',8,5)],
  devices:[cue('code','key',2,1),cue('paired','pair',5,3,5,2),cue('copy-text','copy',6,4,6,3),
    cue('paste-text','paste',8,5,8,4),cue('copy-image','shutter',10,7,10,5),cue('paste-image','paste',12,9,12,7)],
  end:[cue('feather','resolve',1,1)]
};
function localBeat(cue,format,edit) {
  return edit==='compact'?cue[format==='wide'?'compactWide':'compactTall']:cue[format];
}
export const clamp = (n, a = 0, b = 1) => Math.min(b, Math.max(a, n));
export const mix = (a, b, p) => a + (b - a) * p;
export const smooth = n => { const p = clamp(n); return p * p * (3 - 2 * p); };
export const ease = n => 1 - (1 - clamp(n)) ** 3;
export const ramp = (t, start, duration) => smooth((t - start) / duration);

export function atFrame(cut, frame) {
  frame = clamp(Math.round(frame), 0, cut.frames - 1);
  const index = cut.starts.findLastIndex(start => start <= frame);
  const start = cut.starts[index], end = cut.starts[index + 1] ?? cut.frames;
  return { ...scenes[index], index, frame, start, end, local: (frame - start) / FPS,
    length: (end - start) / FPS, beat: (frame - start) / BEAT, format: cut.format };
}

export function eventFrames(cut) {
  return scenes.flatMap(({ id: scene }, index) => EVENTS[scene].map(event => ({
    scene, id: event.id, kind: event.kind, frame: cut.starts[index] + BEAT * localBeat(event,cut.format,cut.edit),
  })));
}

// Local beats for draw(t); the sound team uses eventFrames(cuts.wide) or eventFrames(cuts.tall).
export const cueBeats = (id, format, edit=SELECTED_EDIT) => Object.fromEntries(EVENTS[id].map(c => [c.id, localBeat(c,format,edit)]));
