// The music and sounds of the promo video, made entirely in code (no samples, nothing to
// license). 120 BPM, A minor to C major (Am, F, C, G). Calm pads over the opening; the beat
// comes in at the first cut, an arpeggio at the second; a sound lands exactly on each cue of
// the picture; the end resolves on C. Seeded, so every run gives the same file.
//
//   node music.mjs            out/skyshot-16x9.wav and out/skyshot-9x16.wav
//   node music.mjs --mix      also joins each with its silent master (out/*-silent.mp4) into
//                             out/skyshot-16x9.mp4 and out/skyshot-9x16.mp4 (the picture is copied)
//
// The cues below are the picture's own (README, "Sound handoff"): when the picture's
// timeline.mjs is in this folder, check them against `eventFrames`.

import { spawnSync } from 'node:child_process';
import { existsSync, readdirSync, writeFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

export const FPS = 30;
export const BEAT = 15; // frames per beat at 120 BPM
export const RATE = 44100;
const SPB = (BEAT / FPS) * RATE; // samples per beat (22050)
const TAU = Math.PI * 2;
const midi = (n) => 440 * 2 ** ((n - 69) / 12);

// Scene starts in frames, and each cue as [kind, frame].
export const CUTS = {
  wide: {
    frames: 1440,
    starts: [0, 180, 390, 570, 750, 930, 1140, 1290],
    cues: [
      ['key', 45], ['press', 90], ['shutter', 150],
      ['stroke', 210], ['stroke', 240], ['tap', 270], ['brush', 300], ['click', 345], ['confirm', 360],
      ['click', 405], ['stitch', 450], ['stitch', 495], ['confirm', 540],
      ['record', 615], ['stop', 705], ['confirm', 720],
      ['click', 780], ['confirm', 795], ['open', 840], ['click', 900],
      ['key', 960], ['pair', 1005], ['copy', 1020], ['paste', 1050], ['shutter', 1080], ['paste', 1110],
      ['open', 1170], ['tab', 1200], ['switch', 1230], ['switch', 1260],
      ['resolve', 1305],
    ],
  },
  tall: {
    frames: 960,
    starts: [0, 120, 270, 390, 510, 630, 780, 870],
    cues: [
      ['key', 30], ['press', 60], ['shutter', 105],
      ['stroke', 135], ['stroke', 165], ['tap', 180], ['brush', 210], ['click', 240], ['confirm', 255],
      ['click', 285], ['stitch', 315], ['stitch', 345], ['confirm', 375],
      ['record', 420], ['stop', 480], ['confirm', 495],
      ['click', 525], ['confirm', 540], ['open', 570], ['click', 615],
      ['key', 645], ['pair', 675], ['copy', 690], ['paste', 705], ['shutter', 735], ['paste', 765],
      ['open', 795], ['tab', 810], ['switch', 825], ['switch', 855],
      ['resolve', 885],
    ],
  },
};

// Am, F, C, G: the root, then the chord, as MIDI notes.
const CHORDS = [[45, [57, 60, 64]], [41, [57, 60, 65]], [48, [55, 60, 64]], [43, [55, 59, 62]]];
const HOME = [48, [60, 64, 67]]; // C major, for the end

function rng(seed) {
  let a = seed >>> 0;
  return () => {
    a = (a + 0x6d2b79f5) >>> 0;
    let t = a;
    t = Math.imul(t ^ (t >>> 15), t | 1);
    t ^= t + Math.imul(t ^ (t >>> 7), t | 61);
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}

class SVF { // a state-variable filter (TPT form): stable while its frequency moves
  constructor() { this.a = 0; this.b = 0; }
  step(x, fc, q) {
    const gg = Math.tan((Math.PI * Math.min(fc, RATE * 0.45)) / RATE), k = 1 / q;
    const a1 = 1 / (1 + gg * (gg + k)), a2 = gg * a1, a3 = gg * a2;
    const v3 = x - this.b, v1 = a1 * this.a + a2 * v3, v2 = this.b + a2 * this.a + a3 * v3;
    this.a = 2 * v1 - this.a;
    this.b = 2 * v2 - this.b;
    return [v1, v2];
  }
  low(x, fc, q = 0.7) { return this.step(x, fc, q)[1]; }
  band(x, fc, q = 1) { return this.step(x, fc, q)[0]; }
}
function blep(t, dt) {
  if (t < dt) { t /= dt; return t + t - t * t - 1; }
  if (t > 1 - dt) { t = (t - 1) / dt; return t * t + t + t + 1; }
  return 0;
}

class Reverb { // Freeverb-style: eight combs and four all-passes per side
  constructor(offset) {
    this.c = [1116, 1188, 1277, 1356, 1422, 1491, 1557, 1617].map((n) => ({ buf: new Float32Array(n + offset), i: 0, f: 0 }));
    this.p = [556, 441, 341, 225].map((n) => ({ buf: new Float32Array(n + offset), i: 0 }));
  }
  run(x, room = 0.86, damp = 0.3) {
    let out = 0;
    for (const c of this.c) {
      const y = c.buf[c.i];
      c.f = y * (1 - damp) + c.f * damp;
      c.buf[c.i] = x + c.f * room;
      c.i = (c.i + 1) % c.buf.length;
      out += y;
    }
    for (const p of this.p) {
      const b = p.buf[p.i];
      p.buf[p.i] = out + b * 0.5;
      p.i = (p.i + 1) % p.buf.length;
      out = b - out;
    }
    return out * 0.05;
  }
}

// One cut of the video -> stereo Float32 arrays of exactly its length.
export function composeScore(cut) {
  const n = Math.round((cut.frames / FPS) * RATE);
  const L = new Float32Array(n), R = new Float32Array(n);
  const sendL = new Float32Array(n), sendR = new Float32Array(n);
  const duck = new Float32Array(n).fill(1);
  const rand = rng(1506);
  const at = (b) => Math.round(b * SPB);
  const beats = cut.starts.map((f) => f / BEAT);
  const [, drumsFrom, arpFrom, hatsFrom, , liftFrom, calmFrom, endFrom] = beats;
  const add = (buf, i, v) => { if (i >= 0 && i < n) buf[i] += v; };
  const both = (i, l, r, send = 0) => {
    add(L, i, l);
    add(R, i, r);
    if (send) { add(sendL, i, l * send); add(sendR, i, r * send); }
  };
  const chordAt = (beat) => (beat >= endFrom ? HOME : CHORDS[Math.floor(beat / 4) % 4]);

  // kick (and its duck on the pads): four on the floor, lighter once the last scene calms
  for (let b = drumsFrom; b < endFrom; b++) {
    const s0 = at(b), soft = b >= calmFrom ? 0.7 : 1;
    let ph = 0;
    for (let i = 0; i < 0.32 * RATE; i++) {
      const tt = i / RATE;
      ph += (TAU * (44 + 105 * Math.exp(-tt * 30))) / RATE;
      const v = (Math.sin(ph) * Math.exp(-tt * 9) * 0.5 + (i < 40 ? (rand() - 0.5) * 0.12 : 0)) * soft;
      both(s0 + i, v, v);
      if (s0 + i < n) duck[s0 + i] = Math.min(duck[s0 + i], 1 - 0.5 * Math.exp(-tt * 7));
    }
  }
  // a clap on 2 and 4 (counted from where the drums come in), hats on the off-beats, and on
  // every eighth once the two computers meet
  const clapF = new SVF(), hatF = new SVF();
  for (let b = hatsFrom; b < endFrom; b++) {
    if ((b - drumsFrom) % 2 === 1 && b < calmFrom) {
      const s0 = at(b);
      for (let i = 0; i < 0.2 * RATE; i++) {
        const tt = i / RATE;
        const flam = tt < 0.03 ? (Math.floor(tt / 0.01) % 2 ? 0.4 : 1) : 1;
        const v = clapF.band(rand() * 2 - 1, 1700, 0.9) * Math.exp(-tt * 20) * 0.42 * flam;
        both(s0 + i, v * 0.95, v, 0.3);
      }
    }
    for (const off of b >= liftFrom && b < calmFrom ? [0, 0.5] : [0.5]) {
      const s0 = at(b + off), vol = off === 0 ? 0.07 : 0.14;
      for (let i = 0; i < 0.05 * RATE; i++) {
        const x = rand() * 2 - 1;
        const v = (x - hatF.low(x, 7500)) * Math.exp(-(i / RATE) * 70) * vol;
        both(s0 + i, v * 0.8, v);
      }
    }
  }

  // pads: detuned saws per chord tone, through a filter that opens as the film goes
  const padF = [new SVF(), new SVF()];
  const phases = Array.from({ length: 9 }, () => rand());
  for (let i = 0; i < n; i++) {
    const beat = i / SPB;
    const [, notes] = chordAt(beat);
    const final = beat >= endFrom;
    const inBar = final ? Math.min(1, (beat - endFrom) / 0.3) : ((beat % 4) / 4) * 12;
    const env = Math.min(1, inBar) * (final ? Math.exp(-(beat - endFrom) * 0.1) : 1);
    let l = 0, r = 0;
    notes.forEach((m, k) => {
      for (let d = 0; d < 3; d++) {
        const idx = k * 3 + d;
        const f = midi(m) * (1 + (d - 1) * 0.0035);
        const dt = f / RATE;
        phases[idx] = (phases[idx] + dt) % 1;
        const saw = 2 * phases[idx] - 1 - blep(phases[idx], dt);
        if (d === 0) l += saw; else if (d === 2) r += saw; else { l += saw * 0.5; r += saw * 0.5; }
      }
    });
    const intro = beat < drumsFrom ? 0.3 + 0.7 * (beat / drumsFrom) : 1;
    const fc = 420 + 1500 * intro + 450 * Math.sin((beat / 16) * TAU) + (beat >= liftFrom && !final ? 500 : 0);
    const vol = 0.058 * env * duck[i];
    l = padF[0].low(l, fc) * vol;
    r = padF[1].low(r, fc) * vol;
    both(i, l, r, 0.9);
  }

  // bass: the root in eighths once the beat is in, with the octave on the last eighth of a bar
  let bph = 0;
  const bassF = new SVF();
  for (let i = at(drumsFrom); i < n; i++) {
    const beat = i / SPB;
    const [root] = chordAt(beat);
    const final = beat >= endFrom;
    const up = !final && Math.floor(beat * 2) % 8 === 7 ? 12 : 0;
    bph = (bph + midi(root + up) / RATE) % 1;
    const eighth = (beat * 2) % 1;
    const env = final ? Math.exp(-(beat - endFrom) * 0.9) : Math.exp(-eighth * 4.5) * 0.7 + 0.25;
    const raw = Math.sin(TAU * bph) * 0.8 + (2 * bph - 1) * 0.2;
    const v = bassF.low(raw, 400) * env * 0.3 * (0.6 + 0.4 * duck[i]);
    both(i, v, v);
  }

  // arpeggio: a soft FM pluck over the chord, with an echo on the other side
  const pattern = [0, 2, 1, 3, 2, 1, 3, 2];
  for (let s = arpFrom * 2; s < endFrom * 2; s++) { // eighths
    const beat = s / 2;
    const [, chord] = chordAt(beat);
    const tones = [...chord, chord[0] + 12];
    const m = tones[pattern[s % 8]] + (beat >= liftFrom && beat < calmFrom && s % 4 === 3 ? 24 : 12);
    const f = midi(m), s0 = at(beat), pan = s % 2 ? 0.72 : 0.28;
    for (let i = 0; i < 0.5 * RATE; i++) {
      const tt = i / RATE;
      const mod = Math.sin(TAU * f * 2 * tt) * 1.1 * Math.exp(-tt * 11);
      const v = Math.sin(TAU * f * tt + mod) * Math.exp(-tt * 7) * 0.07;
      both(s0 + i, v * (1 - pan), v * pan, 0.6);
      const e = s0 + i + Math.round(1.5 * SPB);
      add(L, e, v * pan * 0.33);
      add(R, e, v * (1 - pan) * 0.33);
    }
  }

  // a breath of air into each new scene
  const airF = new SVF();
  for (const b of beats.slice(1)) {
    const len = Math.round(0.7 * RATE), start = at(b) - len;
    for (let i = 0; i < len; i++) {
      const q = i / len;
      const v = airF.band(rand() * 2 - 1, 400 + 3200 * q * q, 1.3) * q * q * 0.1;
      both(start + i, v * (1 - q * 0.5), v * (0.5 + q * 0.5), 0.5);
    }
  }

  // the sounds on the picture's cues
  const fx = (kind, s0) => {
    const tone = (f, when, dur, vol, decay) => {
      const a = s0 + Math.round(when * RATE);
      for (let i = 0; i < dur * RATE; i++) {
        const tt = i / RATE;
        const v = Math.sin(TAU * f * tt) * Math.exp(-tt * decay) * vol * Math.min(1, i / 60);
        both(a + i, v, v, 0.8);
      }
    };
    const noise = (when, dur, vol, decay, f0, f1, q = 1.2, pan = 0.5) => {
      const flt = new SVF();
      const a = s0 + Math.round(when * RATE), len = Math.round(dur * RATE);
      for (let i = 0; i < len; i++) {
        const k = i / len;
        const v = flt.band(rand() * 2 - 1, f0 + (f1 - f0) * k, q) * Math.exp(-(i / RATE) * decay) * vol * Math.min(1, i / 30);
        both(a + i, v * (1 - pan) * 2, v * pan * 2, 0.35);
      }
    };
    const blip = (f0, f1, dur, vol, decay) => { // a short tone whose pitch slides
      let ph = 0;
      for (let i = 0; i < dur * RATE; i++) {
        const tt = i / RATE;
        ph += (TAU * (f0 + (f1 - f0) * Math.min(1, tt / (dur * 0.5)))) / RATE;
        const v = Math.sin(ph) * Math.exp(-tt * decay) * vol * Math.min(1, i / 40);
        both(s0 + i, v, v, 0.7);
      }
    };
    switch (kind) {
      case 'key': // a key going down: a low thock and a click on top
        blip(190, 110, 0.09, 0.3, 45);
        noise(0, 0.03, 0.28, 220, 3000, 2400);
        break;
      case 'press':
        blip(260, 180, 0.07, 0.2, 55);
        noise(0, 0.02, 0.14, 260, 2600, 2200);
        break;
      case 'click':
        noise(0, 0.03, 0.3, 280, 2800, 2400);
        tone(2300, 0, 0.03, 0.14, 170);
        break;
      case 'tab':
        noise(0, 0.025, 0.2, 300, 2000, 1800);
        tone(1500, 0, 0.04, 0.09, 120);
        break;
      case 'switch': // a switch sliding over: a tick, then a small note
        noise(0, 0.02, 0.2, 320, 3200, 2600);
        tone(midi(88), 0.015, 0.25, 0.05, 16);
        break;
      case 'tap': // the numbered step lands
        blip(620, 1250, 0.12, 0.15, 30);
        break;
      case 'copy':
        blip(700, 1400, 0.11, 0.13, 32);
        break;
      case 'paste':
        blip(1300, 760, 0.13, 0.13, 28);
        tone(midi(79), 0.05, 0.35, 0.04, 12);
        break;
      case 'stroke': // an arrow or a box drawn: a short rising swish
        noise(0, 0.2, 0.2, 9, 900, 4200, 1.6, 0.6);
        break;
      case 'brush': // the blur: softer and longer
        noise(0, 0.38, 0.17, 5, 500, 1800, 0.9, 0.4);
        break;
      case 'shutter': // two leaves of a shutter
        noise(0, 0.035, 0.36, 150, 3600, 2800, 1.1);
        noise(0.055, 0.05, 0.3, 110, 2400, 1600, 1.1);
        blip(150, 90, 0.08, 0.16, 50);
        break;
      case 'stitch': // two pieces zipped together
        for (let k = 0; k < 5; k++) tone(900 + k * 260, k * 0.022, 0.03, 0.07, 150);
        noise(0, 0.13, 0.1, 14, 1500, 4000, 2);
        break;
      case 'record':
        tone(midi(81), 0, 0.16, 0.1, 14);
        tone(midi(81), 0.2, 0.3, 0.1, 9);
        break;
      case 'stop':
        tone(midi(76), 0, 0.14, 0.1, 16);
        tone(midi(72), 0.13, 0.4, 0.1, 8);
        break;
      case 'open': // a window arriving
        noise(-0.12, 0.2, 0.1, 6, 700, 3000, 1.4);
        blip(520, 880, 0.14, 0.09, 26);
        break;
      case 'confirm': // the note that says it is done
        tone(midi(84), 0, 0.8, 0.075, 6.5);
        tone(midi(91), 0.085, 1.0, 0.065, 5.5);
        break;
      case 'pair': // two computers find each other
        tone(midi(76), 0, 0.6, 0.065, 7);
        tone(midi(79), 0.075, 0.6, 0.065, 7);
        tone(midi(84), 0.15, 1.1, 0.075, 5);
        break;
      case 'resolve': // the end: the home chord, rung
        [72, 76, 79, 84, 88].forEach((m, k) => tone(midi(m), k * 0.035, 2.6, 0.045, 1.7));
        break;
      default:
        break;
    }
  };
  for (const [kind, frame] of cut.cues) fx(kind, Math.round((frame / FPS) * RATE));

  // reverb, then a gentle fade in and out
  const revL = new Reverb(0), revR = new Reverb(23);
  for (let i = 0; i < n; i++) {
    L[i] += revL.run(sendL[i]);
    R[i] += revR.run(sendR[i]);
    const tt = i / RATE, end = n / RATE;
    const fade = Math.min(1, tt / 0.4) * Math.min(1, (end - tt) / 1.4);
    L[i] = Math.tanh(L[i] * 1.1 * fade);
    R[i] = Math.tanh(R[i] * 1.1 * fade);
  }
  return [L, R];
}

export function writeScore(file, cut) {
  const [L, R] = composeScore(cut);
  const n = L.length;
  const buf = Buffer.alloc(44 + n * 4);
  buf.write('RIFF', 0);
  buf.writeUInt32LE(36 + n * 4, 4);
  buf.write('WAVEfmt ', 8);
  buf.writeUInt32LE(16, 16);
  buf.writeUInt16LE(1, 20);
  buf.writeUInt16LE(2, 22);
  buf.writeUInt32LE(RATE, 24);
  buf.writeUInt32LE(RATE * 4, 28);
  buf.writeUInt16LE(4, 32);
  buf.writeUInt16LE(16, 34);
  buf.write('data', 36);
  buf.writeUInt32LE(n * 4, 40);
  let peak = 0, sq = 0;
  for (let i = 0; i < n; i++) {
    peak = Math.max(peak, Math.abs(L[i]), Math.abs(R[i]));
    sq += L[i] * L[i] + R[i] * R[i];
    buf.writeInt16LE(Math.round(Math.max(-1, Math.min(1, L[i])) * 32767), 44 + i * 4);
    buf.writeInt16LE(Math.round(Math.max(-1, Math.min(1, R[i])) * 32767), 46 + i * 4);
  }
  writeFileSync(file, buf);
  return { seconds: n / RATE, peak, rms: Math.sqrt(sq / (2 * n)) };
}

function ffmpeg() {
  if (process.env.PROMO_FFMPEG) return process.env.PROMO_FFMPEG;
  const base = join(process.env.LOCALAPPDATA || '', 'Microsoft', 'WinGet', 'Packages');
  if (existsSync(base)) {
    for (const d of readdirSync(base).filter((x) => x.startsWith('Gyan.FFmpeg'))) {
      for (const v of readdirSync(join(base, d))) {
        const exe = join(base, d, v, 'bin', 'ffmpeg.exe');
        if (existsSync(exe)) return exe;
      }
    }
  }
  return 'ffmpeg';
}

if (process.argv[1] && fileURLToPath(import.meta.url) === process.argv[1]) {
  const out = join(dirname(fileURLToPath(import.meta.url)), 'out');
  for (const [format, name] of [['wide', 'skyshot-16x9'], ['tall', 'skyshot-9x16']]) {
    const wav = join(out, `${name}.wav`);
    const s = writeScore(wav, CUTS[format]);
    console.log(`${name}.wav: ${s.seconds.toFixed(2)} s, peak ${s.peak.toFixed(3)}, level ${s.rms.toFixed(3)}`);
    if (process.argv.includes('--mix')) {
      const silent = join(out, `${name}-silent.mp4`);
      const r = spawnSync(ffmpeg(), ['-y', '-loglevel', 'error', '-i', silent, '-i', wav, '-map', '0:v:0', '-map', '1:a:0',
        '-c:v', 'copy', '-af', 'loudnorm=I=-16:TP=-1.5:LRA=11', '-ar', '44100', '-c:a', 'aac', '-b:a', '160k',
        '-shortest', '-movflags', '+faststart', join(out, `${name}.mp4`)], { stdio: 'inherit' });
      if (r.status !== 0) throw new Error(`the mix of ${name} failed`);
      console.log(`${name}.mp4: the silent picture with the music`);
    }
  }
}
