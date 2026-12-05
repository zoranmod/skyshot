import { spawn } from 'node:child_process';
import { createHash } from 'node:crypto';
import { createServer } from 'node:http';
import { existsSync, mkdirSync, mkdtempSync, readFileSync, readdirSync, rmSync, renameSync, statSync, writeFileSync } from 'node:fs';
import { dirname, join, resolve, sep } from 'node:path';
import { fileURLToPath } from 'node:url';
import { FPS, cuts, scenes, eventFrames } from './timeline.mjs';

const HERE = dirname(fileURLToPath(import.meta.url));
const OUT = join(HERE, 'out');
const args = new Set(process.argv.slice(2));
const MAX_BYTES = 15_000_000;

// --- the files the page may load, and nothing else --------------------------------------------------
const FILES = {
  '/index.html': [join(HERE, 'index.html'), 'text/html; charset=utf-8'],
  '/surfaces.mjs': [join(HERE, 'surfaces.mjs'), 'text/javascript; charset=utf-8'],
  '/draw.mjs': [join(HERE, 'draw.mjs'), 'text/javascript; charset=utf-8'],
  '/timeline.mjs': [join(HERE, 'timeline.mjs'), 'text/javascript; charset=utf-8'],
};
function headers(type) {
  return [{name:'content-type',value:type},{name:'cache-control',value:'no-store'},
    {name:'content-security-policy',value:"default-src 'none'; script-src 'self' 'unsafe-inline'; style-src 'unsafe-inline'; img-src data:; connect-src 'none'"}];
}
function serve() {
  return new Promise((resolve) => {
    const server = createServer((req, res) => {
      const path = new URL(req.url, 'http://x').pathname;
      const f = Object.hasOwn(FILES, path === '/' ? '/index.html' : path) && FILES[path === '/' ? '/index.html' : path];
      if (!f) {
        res.writeHead(404).end();
        return;
      }
      res.writeHead(200, Object.fromEntries(headers(f[1]).map(({name,value})=>[name,value])));
      res.end(readFileSync(f[0]));
    });
    server.listen(0, '127.0.0.1', () => resolve(server));
  });
}

function findTool(env, guesses) {
  if (process.env[env]) return process.env[env];
  for (const g of guesses) {
    try {
      const hit = g();
      if (hit && existsSync(hit)) return hit;
    } catch { /* next */ }
  }
  throw new Error(`Couldn't find it: set ${env}`);
}
const LOCAL = process.env.USERPROFILE ? join(process.env.USERPROFILE, 'AppData', 'Local') : process.env.LOCALAPPDATA;
const chromium = () => findTool('PROMO_CHROMIUM', [
  () => {
    const base = join(LOCAL, 'ms-playwright');
    const dir = readdirSync(base).filter((d) => d.startsWith('chromium_headless_shell-')).sort((a,b) => Number(a.split('-').pop()) - Number(b.split('-').pop())).pop();
    return join(base, dir, 'chrome-headless-shell-win64', 'chrome-headless-shell.exe');
  },
  () => join(process.env['ProgramFiles(x86)'] || '', 'Microsoft', 'Edge', 'Application', 'msedge.exe'),
]);
const ffmpeg = () => findTool('PROMO_FFMPEG', [
  () => {
    const base = join(LOCAL, 'Microsoft', 'WinGet', 'Packages');
    const dir = readdirSync(base).find((d) => d.startsWith('Gyan.FFmpeg'));
    const inner = readdirSync(join(base, dir)).find((d) => d.startsWith('ffmpeg-'));
    return join(base, dir, inner, 'bin', 'ffmpeg.exe');
  },
]);

// A NUL-delimited DevTools pipe avoids reserving a second TCP port for browser control.
async function openPage(format, origin) {
  const cut = cuts[format], exe = chromium();
  mkdirSync(OUT, {recursive:true});
  const profile = mkdtempSync(join(OUT,'.chromium-'));
  const managed = (process.env.LOCALAPPDATA || '').includes('#!sandbox.');
  // The managed Windows AppContainer already isolates this process. Its restricted token
  // cannot create a second Chromium sandbox. All page requests use offline interception here.
  const processMode = managed ? ['--no-sandbox'] : [];
  const proc = spawn(exe, ['--headless','--remote-debugging-pipe','--user-data-dir='+profile,
    '--disable-crashpad-for-testing','--disable-crash-reporter',...processMode,
    '--window-size='+cut.width+','+cut.height,'--disable-gpu','--no-first-run','--disable-sync',
    '--disable-extensions','--disable-background-networking','--disable-component-update','--disable-breakpad',
    '--mute-audio','--force-device-scale-factor=1','about:blank'],{cwd:profile,stdio:['ignore','ignore','ignore','pipe','pipe'],windowsHide:true});
  let session,serial=0,left='',ended=false;
  const waiting=new Map(),outside=[];
  const exited=new Promise(res=>proc.once('close',res));
  function fail(err) {ended=true;for(const item of waiting.values())item.reject(err);waiting.clear();}
  proc.on('error',fail);
  proc.on('exit',code=>fail(new Error('Chromium exited: '+code)));
  const send=(method,params={},sid=session)=>new Promise((resolve,reject)=>{
    if(ended){reject(new Error('Browser closed'));return;}
    const id=++serial;
    const timer=setTimeout(()=>{waiting.delete(id);reject(new Error('DevTools timed out: '+method));},30000);
    waiting.set(id,{resolve:v=>{clearTimeout(timer);resolve(v);},reject:e=>{clearTimeout(timer);reject(e);}});
    proc.stdio[3].write(JSON.stringify({id,method,params,sessionId:sid || undefined})+'\0');
  });
  proc.stdio[3].on('error',fail);
  proc.stdio[4].setEncoding('utf8');
  proc.stdio[4].on('data',chunk=>{
    const parts=chunk.split('\0');
    if(parts.length===1){left+=chunk;return;}
    parts[0]=left+parts[0];left=parts.pop();
    for(const part of parts){
      const m=JSON.parse(part);
      if(m.id){
        const slot=waiting.get(m.id);if(!slot)continue;waiting.delete(m.id);
        if(m.error)slot.reject(new Error(m.error.message));else slot.resolve(m.result);
      }else if(m.method==='Runtime.exceptionThrown'){
        outside.push(m.params.exceptionDetails.exception?.description || m.params.exceptionDetails.text);
      }else if(m.method==='Fetch.requestPaused'){
        // Offline transport for managed hosts: serve the same local bytes and headers over CDP.
        const {requestId,request}=m.params,url=new URL(request.url),file=FILES[url.pathname];
        if(url.origin!==origin || !Object.hasOwn(FILES,url.pathname)){
          outside.push(request.url);send('Fetch.failRequest',{requestId,errorReason:'BlockedByClient'}).catch(fail);
        }else send('Fetch.fulfillRequest',{requestId,responseCode:200,responseHeaders:headers(file[1]),
          body:readFileSync(file[0]).toString('base64')}).catch(fail);
      }else if(m.method==='Network.requestWillBeSent'){
        const url=new URL(m.params.request.url);
        if(url.origin!==origin || !Object.hasOwn(FILES,url.pathname))outside.push(url.href);
      }else if(m.method==='Network.loadingFailed' && m.params.blockedReason)outside.push(m.params.blockedReason);
    }
  });
  async function close(){
    if(!ended) {try{await send('Browser.close',{},null);}catch{}}
    proc.kill();await exited;
    if(!resolve(profile).startsWith(resolve(OUT)+sep+'.chromium-'))throw new Error('Unexpected Chromium profile');
    rmSync(profile,{recursive:true,force:true,maxRetries:8,retryDelay:180});
  }
  async function evaluate(expression){
    const r=await send('Runtime.evaluate',{expression,returnByValue:true,awaitPromise:true});
    if(r.exceptionDetails)throw new Error(r.exceptionDetails.exception?.description || r.exceptionDetails.text);
    return r.result.value;
  }
  try{
    const {targetInfos}=await send('Target.getTargets');
    const page=targetInfos.find(t=>t.type==='page');
    session=(await send('Target.attachToTarget',{targetId:page.targetId,flatten:true})).sessionId;
    await send('Runtime.enable');await send('Network.enable');await send('Page.enable');
    await send('Emulation.setDeviceMetricsOverride',{width:cut.width,height:cut.height,deviceScaleFactor:1,mobile:false});
    if(args.has('--offline') || (process.env.LOCALAPPDATA || '').includes('#!sandbox.')) await send('Fetch.enable',{patterns:[{urlPattern:'*'}]});
    await send('Page.navigate',{url:origin+'/index.html?export&format='+format});
    for(let i=0;i<100;i++){
      if(await evaluate('window.promoReady === true').catch(()=>false))break;
      await new Promise(res=>setTimeout(res,75));
    }
    if(!await evaluate('window.promoReady === true'))throw new Error('Canvas initialization failed: '+outside.join(' / '));
    const fonts=await evaluate('window.fontsOk()');
    if(!Object.values(fonts).every(Boolean))throw new Error('Required fonts unavailable: '+JSON.stringify(fonts));
    return {b:{evaluate,close},outside};
  }catch(e){await close();throw e;}
}

function controlPicks(format) {
  const cut = cuts[format];
  const arg = [...args].find(s => s.startsWith('--at='));
  if (arg) return arg.slice(5).split(',').map(value => {
    const f = Number(value);
    if (!value || !Number.isInteger(f) || f < 0 || f >= cut.frames) throw new Error('Frame outside ' + format + ': ' + value);
    return [f, 'at'];
  });
  const hooks = eventFrames(cut);
  return scenes.flatMap(({id}, i) => {
    const start = cut.starts[i], end = cut.starts[i + 1] ?? cut.frames;
    const selected = [start + 3, Math.round((start+end)/2), end-5,
      ...hooks.filter(e => e.scene === id).map(e => Math.min(e.frame + 5, end-1))];
    return [...new Set(selected)].sort((a,b)=>a-b).map(f=>[f,id]);
  });
}
async function controls(b, format) {
  const dir = join(OUT, 'frames-' + format);
  mkdirSync(dir,{recursive:true});
  const picks = controlPicks(format);
  const grab = f => b.evaluate(`(draw(${f}/${FPS}), document.querySelector('canvas').toDataURL('image/png').split(',')[1])`);
  for (const [f,id] of picks) {
    writeFileSync(join(dir, String(f).padStart(4,'0')+'-'+id+'.png'), Buffer.from(await grab(f),'base64'));
  }
  // Seek away and back in each scene. Cached canvases must not leak any mutable frame state.
  for (const [f] of picks.filter((p,i) => !i || p[1] !== picks[i-1][1])) {
    const before = await grab(f);
    await b.evaluate(`draw(${f + 63}/${FPS})`);
    if (before !== await grab(f)) throw new Error('Non-deterministic frame ' + f);
  }
  console.log(format + ': ' + picks.length + ' control pictures, seek check passed');
}
async function encode(b, format) {
  const cut = cuts[format], name = format === 'wide' ? 'skyshot-16x9' : 'skyshot-9x16';
  const dest = join(OUT, name+'-silent.mp4'), partial = join(OUT, name+'-'+process.pid+'-encoding.mp4');
  const ff = spawn(ffmpeg(), ['-y','-loglevel','error','-framerate',String(FPS),'-f','image2pipe','-c:v','mjpeg','-i','pipe:0',
    '-an','-c:v','libx264','-preset','medium','-crf','18','-maxrate','2250k','-bufsize','3200k',
    '-vf','scale=in_range=pc:out_range=tv:out_color_matrix=bt709,format=yuv420p',
    '-color_range','tv','-colorspace','bt709','-color_primaries','bt709','-color_trc','bt709',
    '-profile:v','high','-threads','1','-movflags','+faststart',partial], {stdio:['pipe','inherit','inherit'], windowsHide:true});
  const done = new Promise((res,rej) => { ff.once('error',rej); ff.once('close',code => code === 0 ? res() : rej(new Error('FFmpeg exited '+code))); });
  done.catch(()=>{}); // consumed below, including when the encoder exits before the first frame
  ff.stdin.on('error',()=>{});
  const pictureHash = createHash('sha256');
  try {
    for (let f=0; f<cut.frames; f+=6) {
      const last = Math.min(f+6,cut.frames);
      const batch = await b.evaluate(`(() => { const c=document.querySelector('canvas'), frames=[];
        for(let i=${f};i<${last};i++) { draw(i/${FPS}); frames.push(c.toDataURL('image/jpeg',0.96).split(',')[1]); }
        return frames; })()`);
      for (const jpeg of batch) {
        const bytes=Buffer.from(jpeg,'base64');
        pictureHash.update(bytes);
        await new Promise((res,rej)=>ff.stdin.write(bytes,e=>e?rej(e):res()));
      }
      if (f % 180 === 0) console.log(format + ': frame ' + f + ' / ' + cut.frames);
    }
    ff.stdin.end();
    await done;
    if (statSync(partial).size >= MAX_BYTES) throw new Error('Video exceeds 15 MB');
    renameSync(partial,dest);
    console.log(format+' picture SHA-256: '+pictureHash.digest('hex'));
    console.log(dest);
  } finally {
    if (ff.exitCode === null) ff.kill();
    await done.catch(()=>{});
    rmSync(partial,{force:true});
  }
}
const server = await serve();
const origin = 'http://127.0.0.1:' + server.address().port;
try {
  if (args.has('--preview')) { console.log('Preview: '+origin+'/index.html'); await new Promise(()=>{}); }
  const formats = args.has('--wide') ? ['wide'] : args.has('--tall') ? ['tall'] : ['wide','tall'];
  for (const format of formats) {
    const {b,outside} = await openPage(format,origin);
    try {
      if (args.has('--proofs')) {
        const {surfaces}=await import('./surfaces.mjs');
        const dir=join(OUT,'.work','canvas');mkdirSync(dir,{recursive:true});
        for(const key of Object.keys(surfaces)){
          writeFileSync(join(dir,key+'.png'),Buffer.from(await b.evaluate('window.proof('+JSON.stringify(key)+')'),'base64'));
        }
      } else if (args.has('--fixtures')) {
        const dir=join(OUT,'.work'); mkdirSync(dir,{recursive:true});
        for(const key of ['desk','chart','surveyDesk','surveyPrint']){
          writeFileSync(join(dir,key+'.png'),Buffer.from(await b.evaluate("window.fixture("+JSON.stringify(key)+")"),'base64'));
        }
      } else if (args.has('--frames')) await controls(b,format);
      else await encode(b,format);
      if (outside.length) throw new Error('Unexpected resource or page error: '+outside[0]);
    } finally { await b.close(); }
  }
} finally { server.close(); }
