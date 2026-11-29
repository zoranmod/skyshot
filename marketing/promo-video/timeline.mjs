// All times in the score are whole beats. Event frames are zero-based.
export const FPS = 30;
export const BPM = 120;
export const BEAT = FPS * 60 / BPM;
export const BAR = BEAT * 4;

export const scenes = [
  { id: 'hook', title: ['Skyshot'], sub: 'Press Print Screen. Drag to capture.' },
  { id: 'markup', title: ['Make your', 'point.'], sub: 'Mark up a shot and copy it.' },
  { id: 'scroll', title: ['The whole', 'page.'], sub: 'Capture a long page as one picture.' },
  { id: 'record', title: ['Catch it', 'in motion.'], sub: 'Record an area and save an MP4.' },
  { id: 'pdf-history', title: ['Keep a', 'copy.'], sub: 'Save a PDF. Reuse earlier clipboard entries.' },
  { id: 'devices', title: ['Copy here.', 'Paste there.'], sub: 'Directly, on your network. No account, no server.' },
  { id: 'polish', title: ['Make it', 'yours.'], sub: 'Your shortcuts. Your choice of theme.' },
  { id: 'end' },
];

function cut(format, width, height, bars) {
  let frames = 0;
  const starts = bars.map(count => {
    const start = frames;
    frames += count * BAR;
    return start;
  });
  return { format, width, height, starts, frames };
}

export const cuts = {
  wide: cut('wide', 1920, 1080, [3, 3.5, 3, 3, 3, 3.5, 2.5, 2.5]),
  tall: cut('tall', 1080, 1920, [2, 2.5, 2, 2, 2, 2.5, 1.5, 1.5]),
};

// Local beat within the scene, separately choreographed for each aspect ratio.
function cue(id, kind, wide, tall) { return { id, kind, wide, tall }; }
export const EVENTS = {
  hook: [cue('print-screen', 'key', 3, 2), cue('drag-start', 'press', 6, 4), cue('area-set', 'shutter', 10, 7)],
  markup: [cue('arrow', 'stroke', 2, 1), cue('rectangle', 'stroke', 4, 3), cue('step', 'tap', 6, 4),
    cue('blur', 'brush', 8, 6), cue('copy', 'click', 11, 8), cue('copied', 'confirm', 12, 9)],
  scroll: [cue('scroll-start', 'click', 1, 1), cue('seam-one', 'stitch', 4, 3),
    cue('seam-two', 'stitch', 7, 5), cue('page-saved', 'confirm', 10, 7)],
  record: [cue('record-start', 'record', 3, 2), cue('record-stop', 'stop', 9, 6), cue('mp4-saved', 'confirm', 10, 7)],
  'pdf-history': [cue('pdf', 'click', 2, 1), cue('pdf-saved', 'confirm', 3, 2),
    cue('history-open', 'open', 6, 4), cue('history-pick', 'click', 10, 7)],
  devices: [cue('code', 'key', 2, 1), cue('paired', 'pair', 5, 3), cue('copy-text', 'copy', 6, 4),
    cue('paste-text', 'paste', 8, 5), cue('copy-image', 'shutter', 10, 7), cue('paste-image', 'paste', 12, 9)],
  polish: [cue('settings', 'open', 2, 1), cue('general', 'tab', 4, 2),
    cue('light', 'switch', 6, 3), cue('oled', 'switch', 8, 5)],
  end: [cue('feather', 'resolve', 1, 1)],
};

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
    scene, id: event.id, kind: event.kind, frame: cut.starts[index] + BEAT * event[cut.format],
  })));
}

// Local beats for draw(t); the sound team uses eventFrames(cuts.wide) or eventFrames(cuts.tall).
export const cueBeats = (id, format) => Object.fromEntries(EVENTS[id].map(c => [c.id, c[format]]));
