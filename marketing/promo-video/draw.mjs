// Picture master. Coordinates are design pixels; all movement is a function of the requested frame.
import { FPS, atFrame, clamp, cuts, cueBeats, ease, mix, ramp, smooth } from './timeline.mjs';

const canvas = document.querySelector('canvas');
let g = canvas.getContext('2d', {alpha: false});
const DISPLAY = '"Segoe UI Variable Display"';
const TEXT = '"Segoe UI Variable", "Segoe UI Variable Display"';
const MONO = '"Cascadia Mono"';
const ink = '#f3f5f8', muted = '#adb9c7', blue = '#4a90ff', sea = '#59d8d1', paper = '#eee9d7', coral = '#ff885e';
const glass = '#1e2127', line = '#ffffff24', surface = '#ffffff0c';
const GOLD = '#ffcc00';
let format, cut, W, H;
export function setFormat(f) {
  format = f === 'tall' ? 'tall' : 'wide';
  cut = cuts[format];
  W = cut.width / 1.5; H = cut.height / 1.5;
  canvas.width = cut.width; canvas.height = cut.height;
}
setFormat(new URLSearchParams(location.search).get('format'));
export const duration = () => cut.frames / FPS;
function saved(fn) { g.save(); try { fn(); } finally { g.restore(); } }
function move(x,y,s,fn) { saved(()=>{ g.translate(x,y); g.scale(s,s); fn(); }); }
function fade(opacity,fn) { if (opacity>0) saved(()=>{g.globalAlpha*=clamp(opacity);fn();}); }
function box(x,y,w,h,r,fill,stroke=null,lw=1) {
  if (w<=0 || h<=0) return;
  g.beginPath(); g.roundRect(x,y,w,h,Math.max(0,Math.min(r,w/2,h/2)));
  if(fill){g.fillStyle=fill;g.fill();} if(stroke){g.lineWidth=lw;g.strokeStyle=stroke;g.stroke();}
}
function crop(x,y,w,h,r,fn) { saved(()=>{ g.beginPath();g.roundRect(x,y,w,h,r);g.clip();fn(); }); }
function dot(x,y,r,color,edge=null,lw=1) {
  g.beginPath();g.arc(x,y,r,0,Math.PI*2);if(color){g.fillStyle=color;g.fill();}
  if(edge){g.lineWidth=lw;g.strokeStyle=edge;g.stroke();}
}
function path(points,color,width=1,dash=[]) {
  if(points.length<2) return;
  saved(()=>{g.lineCap='round';g.lineJoin='round';g.strokeStyle=color;g.lineWidth=width;g.setLineDash(dash);
    g.beginPath();g.moveTo(...points[0]);for(const p of points.slice(1))g.lineTo(...p);g.stroke();});
}
function label(str,x,y,sz=14,color=ink,weight=450,face=TEXT,align='left') {
  g.font=weight+' '+sz+'px '+face; g.textAlign=align;g.textBaseline='alphabetic';g.fillStyle=color;g.fillText(str,x,y);
}
function gradient(x,y,x2,y2,stops) {
  const p=g.createLinearGradient(x,y,x2,y2);stops.forEach(([k,c])=>p.addColorStop(k,c));return p;
}
function shadowBox(x,y,w,h,r,fill) {
  saved(()=>{g.shadowBlur=22;g.shadowColor='#0009';g.shadowOffsetY=9;box(x,y,w,h,r,fill);});
  box(x+.5,y+.5,w-1,h-1,r,null,line);
}
function layer(x,y,w,h,r=9){box(x,y,w,h,r,surface,line);}
function around(cx,cy,k,fn){saved(()=>{g.translate(cx,cy);g.scale(k,k);g.translate(-cx,-cy);fn();});}
const feather = [
  new Path2D('M11 57L19.91 43.59Q22.8 40.14 26.94 40.35L51.37 11.24C52.37 18.61 49.63 31.98 42.21 38.8L32.19 39.53L38.85 41.86C34.48 45.37 25.13 44.05 21.38 47.43Z'),
  new Path2D('M51 7.01C43.84 6.22 37.3 8.56 32.67 12.52L33.15 22.06L29.55 15.77C24.57 21.39 21.08 30.21 20.29 37.38Q24.32 38.8 26.57 36.12Z')
];
function logo(x,y,size) { move(x,y,size/64,()=>{g.fillStyle=gradient(11,57,51,7,[[0,'#2f6dff'],[.55,'#1fa8f5'],[1,'#12c8c0']]);feather.forEach(p=>g.fill(p));}); }
const icons=Object.fromEntries(Object.entries({
  arrow:'M3 16L17 3M8 4L17 3L16 12', rect:'M4 5H16V15H4Z', text:'M4 5H16M10 5V16',
  step:'M17 10a7 7 0 1 0-14 0a7 7 0 1 0 14 0M8.5 8l2-1v6',
  blur:'M10 2C8 6 4 9 4 12C4 20 16 20 16 12C16 9 12 5 10 2Z',
  undo:'M3 8l4-4M3 8l4 4M4 8h8c6 0 6 8 0 8',copy:'M7 6V3h9v11h-2M4 7h9v10H4Z',
  save:'M3 3h12l2 2v12H3ZM7 3v5h6M7 17v-5h7v5',
  pdf:'M5 2h7l4 4v12H5ZM12 2v5h4M7 14c4-1 5-7 3-5-1 2 2 6 4 5',
  scroll:'M5 13V3h10v7M10 9v8M6 14l4 4 4-4',video:'M2.5 5.5h11v9h-11ZM14 9l4-2.5v7l-4-2.5',
  close:'M5 5l10 10M5 15L15 5',check:'M3 10l4 4L17 5',area:'M3 7V3h4M13 3h4v4M17 13v4h-4M7 17H3v-4',
  monitor:'M2 4h16v10H2ZM10 14v3M6 17h8',folder:'M2 6V4h6l2 2h8v10H2Z',move:'M10 2v16M2 10h16M7 5l3-3 3 3M7 15l3 3 3-3',
  gear:'M8 2h4l1 3 3 1 2 3-2 2v3l-3 2-2 2-3-2H5l-2-3 1-3-1-3 3-2Z M13 10a3 3 0 1 0-6 0a3 3 0 1 0 6 0',
  keys:'M2 5h16v11H2ZM5 8h1M9 8h1M13 8h1M6 12h8',power:'M10 2v8M6 5a7 7 0 1 0 8 0',
  info:'M17 10a7 7 0 1 0-14 0a7 7 0 1 0 14 0M10 9v5M10 6v.3',pause:'M7 5v10M13 5v10'
}).map(([id,d])=>[id,new Path2D(d)]));
function icon(id,x,y,size,color=ink){move(x-size/2,y-size/2,size/20,()=>{g.lineCap='round';g.lineJoin='round';g.strokeStyle=color;g.lineWidth=1.65;g.stroke(icons[id]);});}
function point(keys,t){
  if(t<=keys[0][0]) return keys[0].slice(1);
  for(let i=1;i<keys.length;i++) if(t<=keys[i][0]){
    const [a,x,y]=keys[i-1],[b,X,Y]=keys[i],p=smooth((t-a)/(b-a));
    const bow=Math.sin(Math.PI*p)*Math.min(13,Math.hypot(X-x,Y-y)*.05);
    return [mix(x,X,p),mix(y,Y,p)-bow];
  }return keys.at(-1).slice(1);
}
function pointer(x,y,{cross=false,hit=-1}={}) {
  if(hit>=0 && hit<.58) {const p=hit/.58;dot(x,y,5+p*14,null,'rgba(255,255,255,'+(1-p)*.8+')',1.5);}
  move(x,y,1,()=>{if(cross){
    const arms=[[[-11,0],[-3,0]],[[3,0],[11,0]],[[0,-11],[0,-3]],[[0,3],[0,11]]];
    for(const a of arms){path(a,'#062333',3);path(a,'#fff',1.4);}dot(0,0,1.4,'white');
  }else{
    const p=new Path2D('M0 0L1 20L6.5 15L11 22L14 20L9.5 13L17 12Z');
    g.fillStyle='#fff';g.strokeStyle='#17222c';g.lineWidth=2.4;g.stroke(p);g.fill(p);
  }});
}
function keycap(text,x,y,down=0){
  g.font='550 18px '+MONO;const w=g.measureText(text).width+34;
  box(x,y+3,w,38,8,'#050e16');box(x,y+down*3,w,37,8,down>.2?'#254650':'#1b2b36','#718590');
  label(text,x+w/2,y+25+down*3,17,'#e5f4ef',550,MONO,'center');
  return w;
}
// Cache only immutable drawings, keyed by the source parameters, at production pixel density.
const atlasCache=new Map();
function cache(key,w,h,paint,density=1.5){
  if(!atlasCache.has(key)){
    const c=document.createElement('canvas');c.width=Math.ceil(w*density);c.height=Math.ceil(h*density);
    const previous=g;g=c.getContext('2d');g.scale(density,density);
    try{paint();}finally{g=previous;} atlasCache.set(key,c);
  }return atlasCache.get(key);
}
const TAU=Math.PI*2;
function island(cx,cy,rx,ry,i,seed) {
  const p=new Path2D();
  for(let j=0;j<=100;j++){
    const a=j/100*TAU, rough=1+.16*Math.cos(3*a+seed)+.09*Math.sin(5*a-seed)+.045*Math.cos(9*a+seed);
    const u=(rx+i)*rough*Math.cos(a),v=(ry+i*.73)*rough*Math.sin(a);
    const x=cx+u*.91+v*.42,y=cy-u*.42+v*.91;
    if(!j)p.moveTo(x,y);else p.lineTo(x,y);
  }p.closePath();return p;
}
// The fictional chart is the same physical object throughout: source, marked crop, history and paste.
function chartArt(){
  box(0,0,600,330,0,'#184f59');
  for(let i=0;i<600;i+=42)path([[i,0],[i,330]],'#aacbba25',.7);
  for(let i=0;i<330;i+=42)path([[0,i],[600,i]],'#aacbba25',.7);
  const sites=[[455,158,78,106,1.7],[156,239,106,69,.5],[196,39,38,48,2.1],[595,329,62,42,3.7]];
  for(const s of sites){
    for(let i=65;i>=0;i-=6.5){const p=island(...s.slice(0,4),i,s[4]);g.strokeStyle=i%13===0?'#9cd5c280':'#8dbdb366';g.lineWidth=.9;g.stroke(p);}
    const land=island(...s.slice(0,4),0,s[4]);g.fillStyle=paper;g.fill(land);g.strokeStyle='#d4dec6';g.stroke(land);
    saved(()=>{g.clip(land);for(let inset=6;inset<Math.min(s[2],s[3]);inset+=5){
      const p=island(...s.slice(0,4),-inset,s[4]);g.strokeStyle='#738f794d';g.lineWidth=.9;g.stroke(p);}
    });
  }
  const route=[[58,259],[117,161],[221,137],[298,105],[357,136],[370,212],[493,274]];
  path(route,'#f5cf91',1.6,[4,5]);
  for(const j of [1,3,5]){const [x,y]=route[j];dot(x,y,5.5,'#ff9167','#173f46',1.7);dot(x,y,1.5,'#14373e');}
  label('LOWER SHELF',85,239,9,'#486858',600,MONO);
  label('EAST BANK',421,165,9,'#466456',600,MONO);
  label('SOUNDING 07',311,93,10,'#fff1c4',600,MONO);
  path([[538,42],[538,15],[533,25],[538,22],[543,25],[538,15]],paper,1.4);label('N',538,12,8,paper,600,MONO,'center');
  path([[20,299],[20,304],[81,304],[81,299]],paper,1);label('500 m',20,317,8,paper,500,MONO);
}
function chart(x,y,w,h){g.drawImage(cache('chart',600,330,chartArt),x,y,w,h);}
function backdrop(){
  const bg=cache('back-'+format,W,H,()=>{
    box(0,0,W,H,0,gradient(0,0,W,H,[[0,'#142530'],[.46,'#101b27'],[1,'#081319']]));
    const cx=W*.84,cy=H*.52,rad=Math.max(W,H)*.72;
    const glow=g.createRadialGradient(cx,cy,5,cx,cy,rad);glow.addColorStop(0,'#204941a3');glow.addColorStop(1,'#123c4200');box(0,0,W,H,0,glow);
    for(let i=0;i<19;i++){const p=island(W*1.06,H*1.21,W*.32,H*.32,i*12,.25);g.strokeStyle='#83d9c20c';g.lineWidth=1;g.stroke(p);}
  },1);
  g.drawImage(bg,0,0,W,H);
}

const pageTitle = ['Lowwater Sound','Tide levels','Depth profile'];
function reportPart(i,x,y,w,h) {
  saved(()=>{g.translate(x,y);g.scale(w/340,h/228);
    box(0,0,340,228,0,paper);
    label('TIDE ATLAS   /   FIELD NOTES',18,22,9,'#506657',600,MONO);
    label(pageTitle[i],18,52,28,'#243e36',680,DISPLAY);
    if(i===0){chart(18,65,304,131);}
    else if(i===1){
      box(18,65,304,131,0,'#cbd7be');
      for(let j=0;j<24;j++){const v=28+60*(.5+.5*Math.sin(j*.33-.6));box(29+j*12,178-v,7,v,2,j===9?'#cc6d43':'#406957');}
      path([[26,179],[312,179]],'#3a5b4a');
    }else{
      box(18,65,304,131,0,'#193f48');
      const pts=[];for(let j=0;j<76;j++){const x=24+j*3.9, y=110+Math.sin(j*.067)*27+Math.sin(j*.29)*8;pts.push([x,y]);}
      for(let j=0;j<5;j++) path(pts.map(([x,y])=>[x,y+7*j]),j?'#497878':'#f2c58f',j?1:2);
    }
    label(['Chart detail','Six-hour observation','Sounding transect'][i],18,214,11,'#49614f',500);
    label(String(i+1).padStart(2,'0'),322,214,10,'#49614f',500,MONO,'right');
  });
}
const SX=140,SY=139,SW=554,SH=277;
function deskPaint(){
  box(0,0,800,540,0,gradient(0,0,800,540,[[0,'#1a3048'],[.5,'#263f51'],[1,'#34605d']]));
  for(let j=0;j<25;j++){const p=island(812,628,300,145,j*11,1.3);g.strokeStyle='#9ccdbd23';g.lineWidth=1.1;g.stroke(p);}
  // Partially covered windows give the opening a recognisable, busy desktop.
  shadowBox(18,78,228,276,9,'#26323b');
  label('Field notes',31,106,17,'#ecf0df',620);path([[30,120],[215,120]],line);
  ['Lowwater Sound','Survey log','Tide levels','Depth profile'].forEach((s,i)=>{
    icon(i?'text':'folder',42,145+36*i,15,i?muted:sea);label(s,58,150+i*36,13,i?muted:ink);
  });
  shadowBox(545,28,226,163,9,'#ded8c4');label('Tide levels',561,55,16,'#3e5648',650);
  for(let i=0;i<14;i++){let h=20+24*(Math.sin(i*.45)+1);box(562+i*14,139-h,8,h,1,'#5d8874');}
  shadowBox(102,61,625,385,10,'#15292e');
  box(102,61,625,34,9,'#243239');box(102,84,625,11,0,'#243239');
  icon('folder',121,78,16,'#9dcaba');label('Tide Atlas',136,83,13,'#d7e6e1',550);
  path([[680,77],[687,77]],muted);icon('close',706,77,13,muted);
  box(112,99,605,335,3,paper);
  label('Lowwater Sound',127,126,21,'#294e44',670,DISPLAY);
  label('SURVEY CHART   /   07',700,124,10,'#4b6960',550,MONO,'right');
  chart(SX-10,SY-5,SW+20,SH+10);
  box(0,496,800,44,0,'#14232ee0');path([[0,496],[800,496]],'#ffffff1f');
  for(let i=0;i<4;i++)box(300+(i%2)*7,511+Math.floor(i/2)*7,5.8,5.8,.3,'#64b1ec');
  icon('folder',340,518,18,'#e9c881');icon('text',371,518,17,'#c2cfcd');logo(388,504,27);
  label('10:24',780,523,13,ink,450,MONO,'right');
}
function desktop(){g.drawImage(cache('desktop',800,540,deskPaint),0,0,800,540);}
function note(x,y,title,detail,p,w=230){
  if(p<=0)return;
  fade(ease(p),()=>move(x,y+(1-ease(p))*17,1,()=>{
    shadowBox(0,0,w,52,14,'#21272efa');box(12,11,30,30,8,'#7fd9a42e','#7fd9a44a');
    icon('check',27,26,18,'#7fd9a4');label(title,54,detail?24:32,15,ink,620);
    if(detail)label(detail,54,42,12,muted);
  }));
}
function dimArea(x,y,w,h,alpha){
  fade(alpha,()=>{g.fillStyle='#05091395';g.beginPath();g.rect(0,0,800,540);if(w>0 && h>0)g.rect(x,y,w,h);g.fill('evenodd');});
}
function guides(x,y){for(const pts of [[[0,y],[x-14,y]],[[x+14,y],[800,y]],[[x,0],[x,y-14]],[[x,y+14],[x,540]]]){
  path(pts,'#09212c90',2.5);path(pts,'#ffffffcb',.9,[5,4]);
}}
function selection(x,y,w,h,handles=true,color=blue) {
  if (w<2 || h<2) return;
  box(x,y,w,h,0,null,color,1.7);
  if(handles)for(const i of [0,.5,1])for(const j of [0,.5,1]){
    if(i===.5 && j===.5)continue;dot(x+i*w,y+j*h,3.5,'#fff',color,1.5);
  }
  box(x,y-32,110,24,7,'#202a31ee',line); icon('move',x+14,y-20,13,muted);
  label(Math.round(w)+' x '+Math.round(h),x+26,y-16,12,ink,500);
}
const toolGroups=[
  [['arrow',31],['rect',31],['text',31],['step',31],['blur',31]],
  [['red',24],['yellow',24],['green',24],['blue',24],['black',24],['wheel',24]],
  [['size',116]],[['undo',31]],[['copy',31],['save',31],['pdf',31],['scroll',31],['video',31],['gif',31]],[['close',31]]
];
const toolPositions={},separators=[];
let toolWidth=18;
toolGroups.forEach((group,i)=>{
  if(i){separators.push(toolWidth+4.5);toolWidth+=9;}
  for(const [id,w] of group){toolPositions[id]=toolWidth+w/2;toolWidth+=w;}
});
toolWidth+=5;
const TX=(800-toolWidth)/2, TY=SH+SY+11;
const swatches={red:'#ff3b30',yellow:GOLD,green:'#34c759',blue:'#0a84ff',black:'#111111'};
function toolbar(active,p=1){
  fade(p,()=>move(TX,TY+8*(1-p),1,()=>{
    shadowBox(0,0,toolWidth,41,11,'#22272df8');
    for(const x of separators)path([[x,10],[x,31]],line);
    for(const x of [8,12.5])for(const y of [15.5,20,24.5])dot(x,y,1.2,'#a4aab2');
    for(const [id,x] of Object.entries(toolPositions)){
      if(active===id)box(x-14,5,28,31,7,'#4a90ff38','#97c0ff66');
      if(swatches[id]){dot(x,20.5,6.3,swatches[id],'#ffffff42');if(id==='yellow')dot(x,20.5,9.2,null,ink,1.4);}
      else if(id==='wheel'){const gr=g.createConicGradient(0,x,20);['#2f6bff','#e23bd0','#ff3b30','#ffd60a','#34c759','#32d6e6','#2f6bff'].forEach((c,i)=>gr.addColorStop(i/6,c));dot(x,20.5,7.5,gr);dot(x,20.5,2,'#fff');}
      else if(id==='size'){box(x-47,18.5,94,4,2,'#ffffff35');box(x-47,18.5,23,4,2,blue);dot(x-24,20.5,6,'#fff');}
      else if(id==='gif'){box(x-12,14,24,14,4,null,'#ff8195');label('GIF',x,24.5,9,'#ff8195',650,MONO,'center');}
      else icon(id,x,20.5,19,id==='video'?'#ff8195':ink);
    }
  }));
}
const markupActions=[
  ['arrow','arrow',[249,344],[424,236]],
  ['rectangle','rect',[457,203],[567,271]],
  ['step','step',[445,193],[445,193]],
  ['blur','blur',[409,201],[485,223]]
];
function marks(amount){
  const color=GOLD;
  for(const [id,,[x,y],[X,Y]] of markupActions){
    const p=amount[id]??0;if(p<=0)continue;
    const mx=mix(x,X,p),my=mix(y,Y,p);
    if(id==='arrow'){
      const a=Math.atan2(Y-y,X-x),len=Math.min(21,Math.hypot(mx-x,my-y)*.4);
      path([[x,y],[mx,my]],color,4.4);
      path([[mx-len*Math.cos(a-.5),my-len*Math.sin(a-.5)],[mx,my],[mx-len*Math.cos(a+.5),my-len*Math.sin(a+.5)]],color,4.4);
    }else if(id==='rectangle'){box(x,y,Math.max(.1,mx-x),Math.max(.1,my-y),1,null,color,4);}
    else if(id==='step'){around(x,y,.7+.3*p,()=>{dot(x,y,14,color);label('1',x,y+5.5,16,'#222318',700,TEXT,'center');});}
    else{
      const w=Math.max(1,mx-x),h=Math.max(1,my-y);
      crop(x,y,w,h,0,()=>{g.drawImage(cache('blur',80,28,()=>{
        saved(()=>{g.filter='blur(5px)';g.drawImage(cache('desktop',800,540,deskPaint),-x,-y,800,540);});
      }),x,y,80,28);});
      if(p<1)box(x,y,w,h,0,null,'#fff9');
    }
  }
}
const completeMarks={arrow:1,rectangle:1,step:1,blur:1};
function captured(x,y,w,h,annotated=true){
  g.drawImage(cache(annotated?'capture-marked':'capture-clean',SW,SH,()=>{
    move(-SX,-SY,1,()=>{desktop();if(annotated)marks(completeMarks);});
  }),x,y,w,h);
}
function hook(sc,e){
  desktop();
  const t=sc.beat,drag=e['drag-start'],release=e['area-set'],down=e['print-screen'];
  const pos=point([[0,684,383],[down,571,334],[drag,SX,SY],[release,SX+SW,SY+SH],[release+1,SX+SW,SY+SH]],t);
  const p=ramp(t,drag,release-drag),dx=t<release?Math.max(0,pos[0]-SX):SW,dy=t<release?Math.max(0,pos[1]-SY):SH;
  const active=t>=drag;
  dimArea(SX,SY,active?dx:0,active?dy:0,ramp(t,down,.45));
  if(t>=down && t<release)guides(...pos);
  if(active && p>0)selection(SX,SY,dx,dy,t>=release);
  pointer(...pos,{cross:t>=down,hit:t-drag});
}
function markup(sc,e){
  const t=sc.beat, copy=e.copy,after=t>=copy+.4;
  desktop();
  const amount={},keys=[[0,SX+SW,SY+SH]];
  for(const [id,tool,from,to] of markupActions){
    const start=e[id],end=start+(id==='step'?.18:.62);
    const approach=Math.max(start-.54,keys.at(-1)[0]+.09);
    keys.push([approach,TX+toolPositions[tool],TY+20],[start,...from],[end,...to]);
    amount[id]=ramp(t,start,end-start);
  }
  keys.push([copy-.05,TX+toolPositions.copy,TY+20],[copy+.35,TX+toolPositions.copy,TY+20],[copy+1.1,684,419]);
  const active=markupActions.filter(([id])=>t>=e[id]-.53).at(-1)?.[1];
  if(!after){
    dimArea(SX,SY,SW,SH,1);marks(amount);selection(SX,SY,SW,SH);
    toolbar(t>=copy-.35?'copy':active,ease(t/.45));
  }
  note(538,423,'Copied','Screenshot on the clipboard',ramp(t,e.copied,.38),235);
  pointer(...point(keys,t),{hit:t-copy});
}

function pageStrip(){
  return cache('strip',340,684,()=>{for(let i=0;i<3;i++)reportPart(i,0,i*228,340,228);});
}
function scrollScene(sc,e){
  const t=sc.beat,start=e['scroll-start'],seam1=e['seam-one'],seam2=e['seam-two'],done=e['page-saved'];
  const enter=ramp(t,start,1.15),first=ramp(t,start+.35,seam1-start-.35),second=ramp(t,seam1+.35,seam2-seam1-.35);
  const offset=228*(first+second);
  const x=mix(166,44,enter),y=85,w=432,scale=(w-16)/340;
  const viewH=228*scale;
  shadowBox(x,y,w,viewH+58,11,'#243039');
  icon('folder',x+20,y+19,16,sea);label('Tide Atlas',x+36,y+24,15,ink,590);
  crop(x+8,y+35,w-16,viewH,2,()=>{g.drawImage(pageStrip(),x+8,y+35-offset*scale,340*scale,684*scale);});
  const thumbY=y+42+offset/456*(viewH-91);
  box(x+w-14,thumbY,3,71,2,'#668c7d');
  label('Field notes',x+12,y+viewH+50,10,muted,520,MONO);
  // The first strip arrives, then each additional section settles exactly on its stitch cue.
  const reveal=(ramp(t,start+.1,.9)+ramp(t,seam1-.85,.85)+ramp(t,seam2-.85,.85))/3;
  const px=565,py=64,pw=174,ph=350.05;
  fade(enter,()=>{box(px-7,py-7,pw+14,ph+14,6,null,'#8facab54');});
  if(reveal>0){
    crop(px,py,pw,ph*reveal,0,()=>g.drawImage(pageStrip(),px,py,pw,ph));
    for(const [idx,at] of [[1,seam1],[2,seam2]]){
      fade(1-clamp((t-at)/.75),()=>{if(t>=at)path([[px-4,py+idx*ph/3],[px+pw+4,py+idx*ph/3]],sea,2.4);});
    }
  }
  fade(enter,()=>{path([[491,254],[541,254]],'#a2c4b3',1.2,[3,5]);path([[534,249],[541,254],[534,259]],'#a2c4b3',1.3);});
  fade(ramp(t,seam2,.55),()=>label('One continuous image',px+pw/2,py+ph+27,16,'#d3e5dc',530,TEXT,'center'));
  note(236,448,'Scrolling capture saved','Screenshot 2.png',ramp(t,done,.4),244);
  const at=[x+w-36,y+viewH+12];
  pointer(...point([[0,396,385],[start,...at],[seam1,x+233,y+165],[seam2,x+243,y+156]],t),{hit:t-start});
}
function recording(sc,e){
  const t=sc.beat,start=e['record-start'],stop=e['record-stop'];
  desktop();
  const p=ramp(t,.15,start-.15), x=SX,y=SY,w=SW*p,h=SH*p;
  if(t<start){dimArea(x,y,w,h,1);selection(x,y,w,h,false,'#ff6b81');pointer(x+w,y+h,{cross:true});return;}
  // Only the illustrated chart moves inside the recorded region.
  const recorded=Math.max(0,Math.min(t,stop)-start)*.5;
  crop(x,y,SW,SH,0,()=>{
    const z=1+.09*smooth(recorded/2);
    around(x+SW*.57,y+SH*.42,z,()=>{chart(SX-10,SY-5,SW+20,SH+10);});
    const u=(Math.sin(recorded*1.6-.9)+1)/2,px=x+152+u*207,py=y+163-Math.sin(u*Math.PI)*60;
    dot(px,py,10,'#fff2','#f6d7a2',1.5);dot(px,py,3.6,coral);
  });
  const px=441,py=430;
  if(t<stop+.75){
    box(x-1,y-1,SW+2,SH+2,0,null,'#ff453a',2.6);shadowBox(px,py,172,40,20,glass);
    if(t<stop){
      dot(px+20,py+20,5,Math.floor(recorded*2)%2?'#a63730':'#ff453a');
      label('00:'+String(Math.floor(recorded)).padStart(2,'0'),px+34,py+26,17,ink,650);
      dot(px+118,py+20,14,'#ffffff22');icon('pause',px+118,py+20,17);
      dot(px+152,py+20,14,'#e74138');box(px+147,py+15,10,10,2,'#fff');
    }else label('Saving…',px+86,py+26,15,ink,600,TEXT,'center');
  }
  note(530,424,'Recording saved','Recording 1.mp4',ramp(t,e['mp4-saved'],.45),237);
  pointer(...point([[start,x+SW,y+SH],[stop-2,681,361],[stop,px+152,py+20],[stop+1,650,410]],t),{hit:t-stop});
}
function chip(x,y,w,h,text,active=false,light=false){
  box(x,y,w,h,6,active?blue:light?'#0000000b':'#ffffff0e',light?'#0000001d':line);
  label(text,x+w/2,y+h/2+4.3,12,active?'#fff':light?'#33414b':ink,530,TEXT,'center');
}
function historyWindow(t,pick){
  shadowBox(0,0,420,486,16,'#1e2329');
  logo(22,22,44);label('Clipboard history',82,45,22,ink,650);label('What you copied lately; a click copies it again',82,65,12,muted);
  icon('close',388,30,15,muted);layer(20,92,380,328,10);
  const rows=[['Screenshot 554 x 277','This PC · now',true],['East bank at low tide','This PC · 1 min'],
    ['Screenshot 340 x 684','This PC · 2 min',true],['Check the depth profile','This PC · 4 min'],['Sounding 07','This PC · 6 min']];
  rows.forEach(([name,meta,image],i)=>{
    const y=96+i*40;if(i)path([[32,y],[388,y]],'#ffffff12');
    if(i===(t>=pick?2:0))box(25,y+2,369,36,6,'#ffffff12');
    if(image){
      box(33,y+5,46,30,4,'#fff1');
      if(i===0)captured(34,y+10,44,22);else g.drawImage(pageStrip(),49,y+6,14,28);
    }
    label(name,image?88:36,y+25,13.5,ink,450);label(meta,385,y+25,11.6,muted,450,TEXT,'right');
  });
  path([[0,430],[420,430]],line);label('5 of 25 kept on this computer',24,463,12,muted);chip(318,442,82,30,'Clear all');
}
function pdfHistory(sc,e){
  const t=sc.beat,pdf=e.pdf,open=e['history-open'],h=ramp(t,open,.85),file=ramp(t,e['pdf-saved'],.6);
  fade(1-h,()=>{
    desktop();dimArea(SX,SY,SW,SH,1);marks(completeMarks);selection(SX,SY,SW,SH);toolbar('pdf');
    const x=TX+toolPositions.pdf;
    if(t<pdf+.45)pointer(...point([[0,357,294],[pdf,x,TY+20]],t),{hit:t-pdf});
    if(t>=pdf-.8 && t<pdf+.45){box(x-49,TY+46,98,25,6,glass,line);label('Save as PDF',x,TY+63,13,ink,500,TEXT,'center');}
    if(file>0){fade(file,()=>{box(0,0,800,540,0,'#07151da8');});
      move(233,100+(1-file)*23,1,()=>{
        shadowBox(0,0,334,256,9,'#eceadf');
        label('Screenshot 1.pdf',18,32,19,'#253d43',630);captured(15,51,304,152);
        path([[16,217],[318,217]],'#4e696149');label('1 / 1',18,241,12,'#47645b',550,MONO);
      });note(529,425,'Screenshot saved','Screenshot 1.pdf',file,235);
    }
  });
  const picked=ramp(t,e['history-pick'],.5);
  fade(h*(1-picked),()=>{
    const scale=.99+.03*h,x=400-210*scale,y=266-243*scale+(1-h)*27;
    move(x,y,scale,()=>{historyWindow(t,e['history-pick']);pointer(...point([[open,385,398],[e['history-pick'],170,194]],t),{hit:t-e['history-pick']});});
  });
  fade(picked,()=>{desktop();note(532,425,'Copied','Screenshot on the clipboard',picked,236);});
}

const pairing='482631', transferText='East bank at low tide';
function deviceWindow(isMac,t,e){
  const fraction=clamp((t-e.code)/Math.max(.5,e.paired-e.code-.25));
  const digits=t<e.code?0:Math.min(6,1+Math.floor(fraction*5));
  shadowBox(0,0,420,364,16,'#1e2329');logo(22,22,44);
  label('Devices',84,45,22,ink,650);label('Share between your computers on this network',84,65,12,muted);icon('close',388,30,15,muted);
  layer(20,92,380,200,10);
  if(isMac){
    for(let i=0;i<6;i++){
      const x=62+i*48+(i>=3?12:0);
      box(x,118,40,50,8,'#ffffff12',i===digits?blue:line);
      if(i<digits)label(pairing[i],x+20,153,28,ink,580,TEXT,'center');
    }
    label('Type the code that Add device shows on the other computer',210,201,12,muted,450,TEXT,'center');
  }else{
    label(pairing.slice(0,3)+' '+pairing.slice(3),210,162,44,ink,580,TEXT,'center');
    label('On the other computer: Devices, Join a group, this code',210,203,12,muted,450,TEXT,'center');
    label('Good for 1:58, and for one try',210,226,12,muted,450,TEXT,'center');
  }
  path([[0,308],[420,308]],line);chip(204,322,84,30,'Back');chip(299,322,101,30,isMac?'Join':'Done',true);
}
function monitorShell(x,y,w,h,isMac){
  const k=w/338;
  move(x,y,k,()=>{
    const H=h/k;
    if(!isMac){
      box(154,H-2,30,30,4,gradient(0,H,0,H+30,[[0,'#253038'],[1,'#51606a']]));
      box(118,H+23,102,7,3,'#687880');
    }
    shadowBox(0,0,338,H,12,isMac?'#7f898f':'#394751');
    box(2,2,334,H-4,11,'#101820','#9aaab143');
    if(isMac){
      const p=new Path2D('M-9 '+H+'h356l17 8q-1 5-13 5H-14q-8 0-12-5Z');
      g.fillStyle='#8d989f';g.fill(p);box(142,H,55,3,2,'#4c5c66');
    }
  });
}
function transferDoc(isMac,t,e){
  box(0,0,317,190,0,paper);
  box(0,0,317,26,0,isMac?'#d2d8cf':'#c5d3c9');
  if(isMac){['#d47a68','#d6b46b','#7ca98c'].forEach((c,i)=>dot(12+i*10,13,3,c));}
  label('Tide Atlas',isMac?48:13,17,11,'#34534a',590);label('Field notes',16,57,23,'#29493e',660,DISPLAY);
  const hasText=!isMac || t>=e['paste-text'];
  if(hasText){
    const selected=!isMac && t>=e['copy-text'] && t<e['copy-image'];
    if(selected)box(14,67,183,23,2,'#a4ccda');
    label(transferText,17,84,17,'#29463c',560);
  } else{path([[17,70],[17,86]],'#5a7f78',1.5);}
  if(isMac && t>=e['paste-image'])captured(17,98,152,76);
}
// Fit the same desktop and capture tools used in the opening into the PC monitor.
// The selected pixels, flying card and Mac paste all use the same marked crop.
const pcScreenScale=317/800, pcScreenTop=-9;
function deviceCapture(t,copy){
  const drag=ramp(t,copy-1.48,.65);
  const overlay=1-ramp(t,copy,.32);
  move(0,pcScreenTop,pcScreenScale,()=>{
    desktop();
    fade(overlay,()=>{
      const w=SW*drag,h=SH*drag;
      dimArea(SX,SY,w,h,1);
      if(drag<1)guides(SX+w,SY+h);
      fade(ramp(t,copy-.82,.29),()=>captured(SX,SY,SW,SH));
      selection(SX,SY,w,h,drag===1);
      toolbar(t>=copy-.4?'copy':null,ramp(t,copy-.8,.22));
      pointer(SX+w,SY+h,{cross:true});
    });
  });
  note(83,132,'Copied','Screenshot on the clipboard',ramp(t,copy+.25,.35),230);
}
function deviceScene(sc,e){
  const t=sc.beat,paired=ramp(t,e.paired,.55);
  const screens=[[29,132,337,221,false],[435,137,337,221,true]];
  for(const [x,y,w,h,isMac] of screens){
    label(isMac?'Mac':'Windows PC',x+w/2,y-21,22,ink,600,DISPLAY,'center');
    monitorShell(x,y,w,h,isMac);
    crop(x+8,y+8,w-16,h-24,5,()=>{
      box(x+8,y+8,w-16,h-24,0,isMac?'#31424e':'#27474b');
      fade(1-paired,()=>{const k=.535;move(x+(w-420*k)/2,y+10,k,()=>deviceWindow(isMac,t,e));});
      fade(paired,()=>move(x+10,y+12,(w-20)/317,()=>{
        const capture=isMac?0:ramp(t,e['copy-image']-1.65,.2);
        if(capture<1)transferDoc(isMac,t,e);
        fade(capture,()=>deviceCapture(t,e['copy-image']));
      }));
    });
  }
  // The two transfers run through the same gap. The paste cue lands on the receiving machine.
  const wires=[[357,261],[442,261]];
  fade(paired,()=>path(wires,'#70d4bc',1.5,[3,5]));
  for(const [from,to,isShot] of [[e['copy-text'],e['paste-text'],false],[e['copy-image'],e['paste-image'],true]]){
    if(t<from || t>=to)continue;
    const p=smooth((t-from)/(to-from)),arc=Math.sin(p*Math.PI);
    if(isShot){
      const [pc,mac]=screens;
      const startX=pc[0]+10+(SX+SW/2)*pcScreenScale;
      const startY=pc[1]+12+pcScreenTop+(SY+SH/2)*pcScreenScale;
      const x=mix(startX,mac[0]+10+17+76,p),y=mix(startY,mac[1]+12+98+38,p)-arc*44;
      const w=mix(SW*pcScreenScale,152,p)-arc*66,h=w*SH/SW;
      shadowBox(x-w/2-1,y-h/2-1,w+2,h+2,3,'#25303a');
      captured(x-w/2,y-h/2,w,h);
    }else{
      move(mix(289,506,p),258-arc*50,1,()=>{
        box(-20,-16,40,32,7,'#d6f5e5','#81d7b6');icon('text',0,0,19,'#28594f');
      });
    }
  }
  // A larger view of the transferred material makes the transfer legible on a phone.
  if(t<e.paired){label('Pairing code',400,432,15,muted,500,TEXT,'center');
    label(pairing.slice(0,3)+' '+pairing.slice(3),400,474,39,ink,550,MONO,'center');}
  else if(t<e['copy-text']){dot(345,453,5,'#7fd9a4');label('Connected',365,460,21,ink,580);}
  else{
    const image=t>=e['copy-image'],pasted=t>=(image?e['paste-image']:e['paste-text']);
    const caption=pasted?'Pasted on Mac':image?'Screenshot copied on Windows':'Copied on Windows';
    label(caption,400,418,image?20:16,image?ink:muted,500,TEXT,'center');
    if(image){captured(330,431,140,70);}else{label('“'+transferText+'”',400,465,29,'#e1f4e9',590,DISPLAY,'center');}
  }
}
const actions=[
  ['Capture area','Select, mark up, copy or save','area','#7dacff','PrtSc'],
  ['Full screen','Saved straight to your folder','monitor','#b6a3ff','Shift+PrtSc'],
  ['Record video','Select an area to record','video','#f6809e','Ctrl+PrtSc'],
  ['Clipboard history','What you copied lately','copy','#7fd9a4','Win+Alt+V']
];
function tray(){
  shadowBox(0,0,320,392,14,'#1e2329');logo(18,18,40);label('Skyshot',64,34,19,ink,640);label('Screenshots and screen recording',64,53,12,muted);
  layer(12,64,296,216);actions.forEach(([name,sub,ico,tint,keys],i)=>{
    const y=64+i*54;if(i)path([[64,y],[308,y]],line);
    box(22,y+11,32,32,8,tint+'24');icon(ico,38,y+27,19,tint);
    label(name,64,y+23,14,ink,590);label(sub,64,y+41,11.4,muted);
    g.font='450 10px '+TEXT;const w=g.measureText(keys).width+12;
    box(298-w,y+16,w,19,5,'#ffffff0e');label(keys,292,y+29,10,muted,450,TEXT,'right');
  });
  layer(12,290,296,38);icon('monitor',30,309,16,muted);label('Devices',44,314);label('1 of 1 connected',296,313,11,muted,450,TEXT,'right');
  path([[0,340],[320,340]],line);label('Skyshot 1.5.0',22,371,11,muted);chip(122,350,100,32,'Settings');chip(230,350,78,32,'Quit');
}
const themes=[
  {base:'#1e2127',side:'#22272d',card:'#2a2e35',text:'#f3f5f8',sub:'#b3bbc6',edge:'#ffffff20'},
  {base:'#f3f4f7',side:'#e8eaee',card:'#f8f9fb',text:'#1a1c21',sub:'#566070',edge:'#00000020'},
  {base:'#000000',side:'#060607',card:'#0b0b0c',text:'#f5f6f8',sub:'#b0b7c1',edge:'#ffffff22'}
];
function settings(tab,theme){
  const c=themes[theme],light=theme===1;
  shadowBox(0,0,640,452,15,c.base);
  crop(0,0,640,452,15,()=>box(0,0,172,452,0,c.side));path([[172,1],[172,451]],c.edge);
  logo(17,13,33);label('Skyshot',56,32,18,c.text,650);label('Settings',56,50,12,c.sub);
  const tabs=[['General','gear'],['Capture','area'],['Shortcuts','keys'],['Devices','monitor'],['About','info']];
  tabs.forEach(([name,id],i)=>{const y=64+i*38;
    if(i===tab){box(12,y,148,32,6,light?'#d7e5f6':'#4a90ff24');box(13,y+8,3,16,2,blue);}
    icon(id,32,y+16,17,i===tab?blue:c.sub);label(name,50,y+21,14,c.text,i===tab?620:450);
  });
  label('Version 1.5.0',22,430,12,c.sub);label(tabs[tab][0],190,43,25,c.text,650,DISPLAY);icon('close',609,29,16,c.sub);
  function toggle(x,y,on){box(x,y,34,18,9,on?blue:(light?'#9ba8b4':'#69727e'));dot(x+(on?25:9),y+9,6.6,'#fff');}
  box(188,64,432,tab?168:174,10,c.card,c.edge);
  const rows=tab?['Guide lines while choosing an area','Capture the cursor in screenshots','Keep the selected area position','Ask where to save each file']:
    ['Start with Windows','Theme','Show a note after copying and saving','Check for updates'];
  rows.forEach((s,i)=>{const y=64+i*42;if(i)path([[200,y],[608,y]],c.edge);
    label(s,200,y+26,14,c.text);if(!tab && i===1){
      box(426,y+7,182,28,7,light?'#dce0e6':'#ffffff0c');
      ['Dark','Light','OLED'].forEach((name,j)=>chip(428+j*60,y+8,58,26,name,j===theme,light));
    }else{toggle(573,y+12,tab?i<2:true);if(!tab && i===3)chip(475,y+10,84,23,'Check now',false,light);}
  });
  if(tab){
    box(188,244,432,100,10,c.card,c.edge);
    ['Screenshots folder','Recordings folder'].forEach((name,i)=>{const y=244+i*50;
      if(i)path([[200,y],[608,y]],c.edge);icon(i?'video':'folder',215,y+25,20,c.sub);label(name,238,y+21,14,c.text);
      label(i?'Recordings':'Pictures',238,y+38,12,c.sub);chip(536,y+12,72,26,'Change',false,light);
    });
  }
}
function polish(sc,e){
  const t=sc.beat,open=ramp(t,e.settings,.75);
  fade(1-open,()=>move(219-open*56,48,1.13,()=>{tray();pointer(...point([[0,304,258],[e.settings,170,365]],t),{hit:t-e.settings});}));
  if(open>0)move(53+(1-open)*44,27,1.08,()=>{
    const tab=ramp(t,e.general,.52),light=ramp(t,e.light,.58),oled=ramp(t,e.oled,.58);
    fade(open,()=>{
      // Incoming surfaces wipe across the preceding theme, preserving labels and layout.
      settings(tab<.5?1:0,0);
      if(light>0)crop(0,0,Math.max(.1,640*light),452,0,()=>settings(0,1));
      if(oled>0)crop(0,0,Math.max(.1,640*oled),452,0,()=>settings(0,2));
      const coords=point([[e.settings,200,270],[e.general,77,82],[e.light,518,126],[e.oled,574,126]],t);
      pointer(...coords,{hit:t-(t>=e.oled?e.oled:t>=e.light?e.light:e.general)});
    });
  });
}

const chapters=['Area capture','Markup','Scrolling capture','Recording','PDF & history','Devices','Personalization','Skyshot'];
const renderers=[hook,markup,scrollScene,recording,pdfHistory,deviceScene,polish];
function actionLine(sc,e){
  const t=sc.beat;
  switch(sc.id){
    case 'hook':return ['PrtSc','Capture area',e['print-screen']];
    case 'markup':{
      if(t>=e.copy-.4)return ['Ctrl+C','Copy',e.copy];
      const entries=[['arrow','Arrow'],['rectangle','Rectangle'],['step','Numbered step'],['blur','Blur']];
      let k=entries.filter(([id])=>t>=e[id]-.6).at(-1) || entries[0];
      return [k[0]==='rectangle'?'rect':k[0],k[1],e[k[0]]];
    }
    case 'scroll':return ['Ctrl+L','Scrolling capture',e['scroll-start']];
    case 'record':return ['Ctrl+PrtSc','Record video',e['record-start']];
    case 'pdf-history':return t<e['history-open']?['Ctrl+P','Save as PDF',e.pdf]:['Win+Alt+V','Clipboard history',e['history-open']];
    case 'devices':{
      if(t>=e['copy-image']-1.65 && t<e['paste-image'])return ['Ctrl+C','Copy screenshot in Skyshot',e['copy-image']];
      const mac=t>=e['paste-image'] || (t>=e['paste-text'] && t<e['copy-image']);
      if(t<e['copy-text'])return ['monitor','Pair computers',e.paired];
      return [mac?'⌘V':'Ctrl+C',mac?'Paste on Mac':'Copy on Windows',mac?(t>=e['paste-image']?e['paste-image']:e['paste-text']):(t>=e['copy-image']?e['copy-image']:e['copy-text'])];
    }
    case 'polish':return ['gear',t<e.settings?'Tray panel':t<e.general?'Capture settings':t<e.light?'Dark':t<e.oled?'Light':'OLED',e.settings];
  }
}
function wrapWords(str,max,size,weight,face){
  g.font=weight+' '+size+'px '+face;
  const lines=[];let line='';
  for(const w of str.split(' ')){const n=line?line+' '+w:w;if(line && g.measureText(n).width>max){lines.push(line);line=w;}else line=n;}
  if(line)lines.push(line);return lines;
}
function actionCaption(sc,e,x,y){
  const [key,name,at]=actionLine(sc,e),pressed=Math.max(0,1-Math.abs(sc.beat-at)/.46);
  let w;
  if(icons[key]){w=39;box(x,y,w,37,8,'#1c313a','#738c94');icon(key,x+w/2,y+18,22,sea);}
  else w=keycap(key,x,y,pressed);
  label(name,x+w+13,y+25,format==='tall'?20:16,'#c8d8d8',500);
}
function footer(sc){
  const x=format==='tall'?47:62,end=W-x,y=H-(format==='tall'?79:44);
  const span=end-x;
  cut.starts.forEach((st,i)=>{
    const next=cut.starts[i+1]??cut.frames,left=x+st/cut.frames*span,width=(next-st)/cut.frames*span-5;
    box(left,y,width,2.5,1,'#91b0b64a');
    const p=clamp((sc.frame-st)/(next-st));if(p>0)box(left,y,width*p,2.5,1,'#83e4d4');
  });
  label(chapters[sc.index],x,y-13,format==='tall'?16:12,'#9cb5b9',500,MONO);
  label('00:'+String(Math.floor(sc.frame/FPS)).padStart(2,'0')+' / 00:'+duration(),end,y-13,format==='tall'?16:12,'#9cb5b9',500,MONO,'right');
}
function stage(sc,e){
  const tall=format==='tall',framed=['hook','markup','record','pdf-history'].includes(sc.id);
  let x=tall?22:426,y=tall?421:95,sz=tall?.845:1.015;
  if(tall && sc.id==='pdf-history' && sc.beat>e['history-open']){
    const z=ramp(sc.beat,e['history-open'],.8)*(1-ramp(sc.beat,e['history-pick'],.5));sz+=.16*z;x-=64*z;y-=34*z;
  }
  if(tall && sc.id==='devices'){x=3;sz=.894;y=387;}
  if(tall && sc.id==='polish'){x=-4;sz=.91;y=406;}
  const intro=sc.id==='markup'?1:ramp(sc.local,0,.32);
  const closing=sc.id==='hook'?1:1-.16*ramp(sc.local,sc.length-.22,.22);
  move(x,y+(1-intro)*14,sz,()=>fade(closing,()=>{
    if(framed){
      const a=sc.id==='pdf-history'?1-ramp(sc.beat,e['history-open'],.7):1;
      fade(a,()=>shadowBox(0,0,800,540,14,'#243941'));
      crop(0,0,800,540,14,()=>renderers[sc.index](sc,e));
      fade(a,()=>box(.5,.5,799,539,14,null,'#a3ccce55',1.1));
    }else renderers[sc.index](sc,e);
  }));
}
function heading(sc,e){
  const tall=format==='tall',x=tall?46:62,slide=ease(sc.local/.42),a=1-slide;
  let fs=tall?69:66;
  if(sc.id==='hook')fs=tall?110:91;
  const lines=tall && sc.id!=='devices'?wrapWords(sc.title.join(' '),W-2*x,fs,680,DISPLAY):sc.title;
  const base=tall?243:sc.title.length===1?323:280;
  const leading=tall?72:66;
  fade(.35+.65*slide,()=>{
    lines.forEach((str,i)=>label(str,x,base+i*leading+a*11,fs,ink,680,DISPLAY));
    const sub=wrapWords(sc.sub,tall?620:330,tall?26:21,450,TEXT);
    const sy=base+(lines.length-1)*leading+(tall?49:49);
    sub.forEach((str,i)=>label(str,x,sy+i*(tall?34:29)+a*8,tall?26:21,'#b9cccc',450));
  });
  actionCaption(sc,e,x,tall?1001:484);
  if(tall && sc.id==='markup' && sc.beat<e.copy){
    const [tool]=actionLine(sc,e);
    // Isolate the five marking tools at reading size under the phone's full-width shot.
    move(x,919,1.5,()=>{
      box(0,0,165,40,9,glass,line);
      ['arrow','rect','text','step','blur'].forEach((id,i)=>{
        if(id===tool)box(5+i*31,4,30,32,6,'#4a90ff38','#97c0ff66');
        icon(id,20+i*31,20,21,id===tool?'#cfe2ff':muted);
      });
    });
  }
}
function masthead(){
  const tall=format==='tall',x=tall?43:58,y=tall?66:44;
  logo(x,y-20,39);label('Skyshot',x+45,y+9,23,'#e4efed',620,DISPLAY);
}
function ending(sc,e){
  const tall=format==='tall',cx=W/2,cy=tall?498:262,t=sc.local;
  const z=.82+.18*ease(sc.beat/e.feather),enter=ramp(t,0,.36);
  const glow=g.createRadialGradient(cx,cy,5,cx,cy,tall?340:288);
  glow.addColorStop(0,'#2e7c8847');glow.addColorStop(1,'#1c4a6200');
  box(0,0,W,H,0,glow);
  // Expand four selection corners around the feather before settling the wordmark.
  const p=ease(t/.72),ext=70+p*49,arm=15,alpha=.42*(1-ramp(t,.6,1.1));
  fade(alpha,()=>{for(const sx of [-1,1])for(const sy of [-1,1]){
    const x=cx+sx*ext,y=cy+sy*ext;path([[x-sx*arm,y],[x,y],[x,y-sy*arm]],'#9bd8e4',1.5);
  }});
  around(cx,cy,z,()=>fade(enter,()=>logo(cx-94,cy-95,188)));
  const name=ramp(t,.08,.52);fade(name,()=>label('Skyshot',cx,cy+158+(1-name)*13,tall?99:88,ink,680,DISPLAY,'center'));
  fade(ramp(t,.4,.51),()=>label('Free and open source · Windows and macOS',cx,cy+(tall?225:216),tall?26:26,'#cbdad9',480,TEXT,'center'));
  fade(ramp(t,.77,.43),()=>label('github.com/zoranmod/skyshot',cx,cy+(tall?322:290),tall?28:24,sea,500,MONO,'center'));
}
export function draw(seconds){
  const sc=atFrame(cut,seconds*FPS),e=cueBeats(sc.id,format);
  g.setTransform(cut.width/W,0,0,cut.height/H,0,0);
  backdrop();
  if(sc.id==='end')ending(sc,e);
  else{masthead();heading(sc,e);stage(sc,e);footer(sc);}
}
window.draw=draw;
window.fontsOk=()=>{
  function installed(name){g.font='600 41px '+name+', serif';const actual=g.measureText('Field 07 WWW iii').width;
    g.font='600 41px serif';return Math.abs(actual-g.measureText('Field 07 WWW iii').width)>1;}
  return {display:installed(DISPLAY),text:installed(TEXT),mono:installed(MONO)};
};
document.fonts.ready.then(()=>{draw(0);window.promoReady=true;window.dispatchEvent(new Event('promo-ready'));});
