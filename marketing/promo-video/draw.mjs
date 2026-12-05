// Picture master. Coordinates are design pixels; all movement is a function of the requested frame.
import { FPS, atFrame, clamp, cuts, cueBeats, ease, mix, ramp, smooth } from './timeline.mjs';

import {glyphs,surfaces} from './surfaces.mjs';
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

function dimArea(x,y,w,h,alpha){
  fade(alpha,()=>{g.fillStyle='rgba(0,0,0,.453125)';g.beginPath();g.rect(0,0,800,540);if(w>0 && h>0)g.rect(x,y,w,h);g.fill('evenodd');});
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
// The release fixtures supply vector geometry. All pixels (including picture slots) are drawn here.
const nativePaths=glyphs.map(d=>new Path2D(d));
const rgb=(n,a=255)=>'#'+Math.round(n).toString(16).padStart(6,'0')+Math.round(a).toString(16).padStart(2,'0');
const overlayStates=['surveyBefore','surveyAfter','arrow','shape','pen','callout','step','pixel','spot','lens','menu'];
function paintCommand(c,overlay) {
  const [op,x,y,a,b,d,f,h,j]=c;
  switch(op){
    case 'fill_rect':box(x,y,a,b,0,rgb(d,f));break;
    case 'fill_rrect':box(x,y,a,b,d,rgb(f,h));break;
    case 'stroke_rrect':box(x,y,a,b,d,null,rgb(h,j),f);break;
    case 'fill_circle':dot(x,y,a,rgb(b,d));break;
    case 'stroke_circle':dot(x,y,a,null,rgb(d,f),b);break;
    case 'draw_logo':logo(x,y,a);break;
    case 'glass':
      box(x,y,a,b,d,'#2e343a');
      if(overlay)crop(x,y,a,b,d,()=>g.drawImage(cache('soft-desk',800,540,()=>{
        saved(()=>{g.filter='blur(12px)';desktop();});box(0,0,800,540,0,'#0007');
      },1),0,0,800,540));
      box(x,y,a,b,d,rgb(f,h===255?255:h+12));break;
    case 'text':label(a,x,y+b*1.05,b,rgb(f,h),d,'"Segoe UI Variable Text", '+TEXT);break;
    case 'path':move(x-10*a,y-10*a,a,()=>{
      g.lineJoin='round';g.lineCap='round';
      if(d){g.strokeStyle=rgb(b);g.lineWidth=d;g.stroke(nativePaths[f]);}
      else {g.fillStyle=rgb(b);g.fill(nativePaths[f]);}
    });break;
    case 'draw_color_wheel':{
      const hues=['#2f6bff','#e23bd0','#ff3b30','#ffd60a','#34c759','#32d6e6'];
      for(const [i,color] of hues.entries()){
        const angle=(i-1)*Math.PI/3;
        g.beginPath();g.moveTo(x,y);g.lineTo(x+a*Math.cos(angle),y+a*Math.sin(angle));
        g.lineTo(x+a*Math.cos(angle+Math.PI/3),y+a*Math.sin(angle+Math.PI/3));g.closePath();g.fillStyle=color;g.fill();
      }
    }break;
  }
}
function surfaceImage(key) {
  const overlay=overlayStates.includes(key), [w,h]=overlay?[800,540]:surfaces[key].size;
  return cache('ui-'+key,w,h,()=>{
    for(const cmd of surfaces[key].commands){
      if(key==='join' && cmd[0]==='text' && /^\d$/.test(cmd[3]))continue;
      if((key==='history'||key==='pinned') && cmd[0]==='stroke_rrect' && cmd[3]===46 && cmd[4]===30)
        captured(cmd[1],cmd[2]+3.5,46,23,false);
      if(['film','filmTrim','pdf','pdfDrag'].includes(key) && cmd[0]==='stroke_rrect' && cmd[1]===37.5)captured(38,49,220,110,false);
      if(cmd[0]==='paperPic'){
        const [,x,y,w,h,cx,cy,cw,ch,color]=cmd;
        const chart=cache('sheet-file',SW,SH,()=>surveySheet(1),1);
        saved(()=>{if(!color)g.filter='grayscale(1)';g.drawImage(chart,cx,cy,cw,ch,x,y,w,h);});
      }else if(cmd[0]==='filmPic'){
        const [,x,y,w,h,ms]=cmd;captured(x,y,w,h,false);
        dot(x+(118+8*Math.floor(ms/100))*w/SW,y+136*h/SH,6*w/SW,'#ffc759','#123944',1.6);
      }else paintCommand(cmd,overlay);
    }
  });
}
function ui(key,x=0,y=0){
  const dims=overlayStates.includes(key)?[800,540]:surfaces[key].size;
  g.drawImage(surfaceImage(key),x,y,...dims);
}
function nativeOverlay(key,p=1){
  // Reveal the two bars from the selection edge without moving the dimension badge.
  const im=surfaceImage(key),k=im.width/800;
  g.drawImage(im,0,0,800*k,400*k,0,0,800,400);
  if(p===1){g.drawImage(im,0,400*k,800*k,140*k,0,400,800,140);return;}
  // The lower selection edge is stationary while the detached controls settle.
  crop(0,400,800,24,0,()=>g.drawImage(im,0,0,800,540));
  fade(p,()=>crop(0,424,800,116,0,()=>g.drawImage(im,0,-(1-p)*11,800,540)));
}
function thumbnail(x,y,over,picture){
  const key=over?'thumbHot':'thumb';
  move(x-30,y-30,1,()=>{
    const [width,height]=pictureSize(picture),k=Math.min(220/width,132/height,1);
    const w=Math.round(width*k),h=Math.round(height*k),px=148-w/2,py=104-h/2;
    for(const c of surfaces[key].commands){
      if(c[0]==='stroke_rrect' && c[1]===37.5){paintPicture(picture,px,py,w,h);box(px-.5,py-.5,w+1,h+1,1,null,'#ffffff28');}
      else if(c[0]==='fill_rrect' && c[1]===38 && c[3]===220){box(px,py,w,h,1,'#00000046');}
      else paintCommand(c,false);
    }
  });
}
function pinnedPicture(x,y,w,picture,hover=true,copyHot=false){
  const [pw,ph]=pictureSize(picture),h=w*ph/pw;
  move(x,y,1,()=>{
    shadowBox(0,0,w,h,5,'#141a20');crop(0,0,w,h,5,()=>paintPicture(picture,0,0,w,h));
    box(0,0,w,h,5,null,hover?'#ffffff46':'#ffffff24');
    if(!hover)return;
    for(const n of [8,12])for(const [c,sw] of [['#0007',2.6],['#fffd',1.2]])path([[w-n,h-3],[w-3,h-n]],c,sw);
    move(w-588,-34,1,()=>{
      for(const c of surfaces.pin.commands.filter(c=>c[1]>=430)){
        if(!copyHot && c[1]===496 && c[0]==='fill_rrect'){box(c[1],c[2],26,26,7,'#10131abe');}
        else paintCommand(c,false);
      }
    });
  });
}
function pictureSize(type){return type==='front'?[625,385]:[SW,SH];}
function liveDesk(update=0) {
  desktop();
  if(update>0)fade(update,()=>{
    // An updated sounding in the very same capture rectangle.
    box(176,318,178,60,7,'#173d44e8','#c3d4bd8a');
    label('EAST BANK',189,339,11,'#accdc8',550,MONO);
    label('Tide  +1.8 m',189,363,21,'#fff0cc',630);
    path([[354,344],[376,344],[399,314]],'#e9ca8f',2);dot(399,314,5,coral,'#163f41',1.5);
  });
}
function paintPicture(type,x,y,w,h){
  if(type==='front' || type==='updated'){
    const [pw,ph]=pictureSize(type),front=type==='front';
    const img=cache('photo-'+type,pw,ph,()=>move(front?-102:-SX,front?-61:-SY,1,()=>liveDesk(1)));
    g.drawImage(img,x,y,w,h);
  }else captured(x,y,w,h,type==='marked');
}
function cornerThumb(at,t,picture,over=false){
  const p=ease((t-at)/.43);
  fade(p,()=>thumbnail(546,290+12*(1-p),over,picture));
}

const menuCommands=surfaces.menu.commands.slice(surfaces.lens.commands.length);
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
  const t=sc.beat,start=e['drag-start'],release=e['drag-copy'],key=e['print-screen'];
  desktop();
  const pos=point([[0,435,267],[key,SX+65,SY+22],[start,SX,SY],[release,SX+SW,SY+SH],[release+2,620,362]],t);
  if(t>=key && t<release){
    const w=Math.max(0,pos[0]-SX),h=Math.max(0,pos[1]-SY);
    dimArea(SX,SY,t>=start?w:0,t>=start?h:0,1);
    guides(...pos);if(t>=start)selection(SX,SY,w,h,false);
  }
  if(t>=release)cornerThumb(release-.06,t,'clean');
  pointer(...pos,{cross:t>=key && t<release,hit:t-release});
}
function quick(sc,e){
  const t=sc.beat,repeat=e['repeat-area'],front=e['front-window'];
  liveDesk(ramp(t,e['tide-update'],.65));
  if(t>=repeat){
    const last=t>=front?front:repeat;
    cornerThumb(last-.07,t,t>=front?'front':'updated');
  }
  pointer(...point([[0,600,402],[repeat,583,337],[front,566,318]],t));
}
function pinScene(sc,e){
  const t=sc.beat,click=e['thumb-pin'],grab=e['corner-grab'],end=e['pin-resized'];
  liveDesk(1);
  const page=ramp(t,click+.3,1);
  fade(page,()=>move(95,50+(1-page)*31,1,()=>{
    shadowBox(0,0,585,360,10,'#233640');label('Tide Atlas',19,27,15,ink,580);
    reportPart(1,10,41,565,310);
  }));
  if(t<click)thumbnail(546,290,t>=e['thumb-hover'],'front');
  const scale=ease((t-click)/.52),shrink=ramp(t,grab,end-grab);
  const w=mix(230,625,scale)-215*shrink,h=w*385/625;
  const x=782-w,y=478-h;
  if(t>=click)pinnedPicture(x,y,w,'front',t>=grab-.45);
  const pos=t>=grab?[x,y]:point([[0,404,275],[e['thumb-hover'],670,360],[click,665,364],[click+.65,514,321],[grab,157,93]],t);
  pointer(...pos,{hit:t>=grab?t-grab:t-click});
}
const familyActions=[
  ['bent-arrow','arrow','Bent arrow',[250,332],[413,234]],
  ['shape','shape','Ellipse',[460,211],[530,251]],
  ['highlighter','pen','Highlighter',[236,359],[337,344]],
  ['callout','callout','Callout',[499,223],[499,223]],
  ['step','step','Numbered step',[231,324],[231,324]],
  ['pixelate','pixel','Pixelate an area',[409,203],[482,225]],
  ['spotlight','spot','Spotlight',[205,172],[623,387]],
  ['lens','lens','Magnifier',[492,258],[604,370]],
];
function drawAnnotations(t,e){
  const progress=id=>ramp(t,e[id]-.02,.66);
  const pa=progress('bent-arrow'),curve=ramp(t,e['bent-arrow']+.52,.83);
  if(pa>0){
    const a=[251,332],b=[322,283+55*curve],c=[413,234];
    const bez=u=>[(1-u)**2*a[0]+2*(1-u)*u*b[0]+u*u*c[0],(1-u)**2*a[1]+2*(1-u)*u*b[1]+u*u*c[1]];
    const pts=Array.from({length:28},(_,i)=>bez(i/27*pa));
    path(pts,GOLD,4);const [x,y]=pts.at(-1),prev=pts.at(-2),angle=Math.atan2(y-prev[1],x-prev[0]);
    saved(()=>{g.translate(x,y);g.rotate(angle);g.fillStyle=GOLD;g.fill(new Path2D('M2 0L-15 -7L-10 0L-15 7Z'));});
  }
  const oval=progress('shape');
  if(oval>0){g.beginPath();g.ellipse(460+35*oval,211+20*oval,35*oval,20*oval,0,0,TAU);g.strokeStyle=GOLD;g.lineWidth=3;g.stroke();}
  const marker=progress('highlighter');if(marker>0)path([[236,359],[265,355],[mix(265,337,marker),mix(355,344,marker)]],'#ffcc0069',13);
  const call=progress('callout');fade(call,()=>move(499,223,1,()=>{
    g.fillStyle=GOLD;g.fill(new Path2D('M0 0L17 -27H34Z'));box(9,-48,108,30,6,GOLD);
    label('East bank',18,-27,17,'#171a1d',600);
  }));
  const step=progress('step');if(step>0){dot(231,324,14*step,GOLD);fade(step,()=>label('1',231,330,17,'#1a1c1d',650,TEXT,'center'));}
  const pixels=progress('pixelate');
  if(pixels>0){
    const tiles=cache('pixels',11,4,()=>{g.drawImage(cache('desktop',800,540,deskPaint),409*1.5,203*1.5,73*1.5,22*1.5,0,0,11,4);},1);
    crop(409,203,73*pixels,22,0,()=>saved(()=>{g.imageSmoothingEnabled=false;g.drawImage(tiles,409,203,73,22);}));
  }
  const spot=progress('spotlight');fade(spot,()=>{
    g.fillStyle='#060c1796';g.beginPath();g.rect(SX,SY,SW,SH);g.rect(205,172,418,215);g.fill('evenodd');
  });
  const lens=progress('lens');if(lens>0){
    const x=548,y=314,r=56*lens;
    saved(()=>{g.beginPath();g.arc(x,y,r,0,TAU);g.clip();
      g.translate(x,y);g.scale(2,2);g.translate(-421,-237);desktop();});
    dot(x,y,r,null,'#0a0e1688',5);dot(x,y,r,null,'#fff',2.6);
  }
}
function currentFamily(t,e){return familyActions.filter(([id])=>t>=e[id]-.53).at(-1)??familyActions[0];}
function markup(sc,e){
  const t=sc.beat,menu=e['capture-menu'],[id,key]=currentFamily(t,e);
  desktop();dimArea(SX,SY,SW,SH,1);drawAnnotations(t,e);
  const open=ease((t-e['tool-open']+.06)/.5);
  if(open>0){
    const index=familyActions.findIndex(([event])=>event===id);
    const change=ease((t-e[id]+.53)/.32);
    if(index>0 && change<1) {
      nativeOverlay(familyActions[index-1][1]);
      fade(change,()=>move(0,(1-change)*3,1,()=>nativeOverlay(key)));
    } else nativeOverlay(key,open);
  } else selection(SX,SY,SW,SH);
  const keys=[[0,681,396]];
  for(const [i,[event,, ,from,to]] of familyActions.entries()){
    const at=e[event],prev=keys.at(-1)[0];
    if(at-.55>prev)keys.push([at-.55,154+i*32-(i===7?32:0),447]);
    keys.push([at,...from],[at+.48,...to]);
  }
  keys.push([menu,160,141]);
  if(t>=menu){
    // Only the menu layer glides in. The frame, toolbar and selected family stay still.
    const p=ease((t-menu+.05)/.36);
    fade(p,()=>move(0,(1-p)*9,1,()=>menuOnly()));
  }
  pointer(...point(keys,t),{hit:t>=menu?t-menu:t-e[id]});
}
function menuOnly(){
  // Native pop-up, extracted separately so the underlying marks remain visible.
  for(const c of menuCommands)paintCommand(c,true);
}
function historyScene(sc,e){
  const t=sc.beat,open=e['history-open'],pin=e['entry-pin'],trayIn=ease((t-e['tray-open']+.05)/.6),h=ease((t-open+.06)/.6);
  if(h<1)fade(trayIn*(1-h),()=>move(182,26+(1-trayIn)*27-h*12,1.08,()=>{
    ui('tray');pointer(...point([[e['tray-open'],306,372],[open,164,276]],t),{hit:t-open});
  }));
  if(h>0)fade(h,()=>move(163,2+(1-h)*28,.99,()=>{
    ui(t>=pin?'pinned':'history');pointer(...point([[open,196,315],[pin,403,141],[pin+1.7,410,178]],t),{hit:t-pin});
  }));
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
  fade(ramp(t,done-.04,.32),()=>{icon('check',px+pw/2,py+ph+53,19,'#7fd9a4');});
  const at=[x+w-36,y+viewH+12];
  pointer(...point([[0,396,385],[start,...at],[seam1,x+233,y+165],[seam2,x+243,y+156]],t),{hit:t-start});
}

const pairing='482631', transferText='East bank at low tide';
function deviceWindow(isMac,t,e){
  ui(isMac?'join':'code',-24,-24);
  if(isMac){
    const n=t<e.code?0:Math.min(6,1+Math.floor(5*clamp((t-e.code)/Math.max(.5,e.paired-e.code-.25))));
    for(let i=0;i<n;i++)label(pairing[i],84+i*48+(i>=3?12:0),155,28,ink,600,'"Segoe UI Variable Text", '+TEXT,'center');
  }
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
      fade(ramp(t,copy-.8,.22),()=>keycap('Ctrl+C',395,434,1-ramp(t,copy,.32)));
      pointer(SX+w,SY+h,{cross:true});
    });
  });
  if(t>=copy)move(0,pcScreenTop,pcScreenScale,()=>cornerThumb(copy,t,'marked'));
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
const fieldRows=[
 ['E-mail','survey@example.org'],
 ['Phone','+1 202 555 0147'],
 ['Test card','4111 1111 1111 1111'],
 ['Sample IBAN','DE89 3704 0044 0532 0130 00']
];
function surveySheet(hidden,mark=1){
  box(0,0,SW,SH,0,paper);
  label('LOWWATER SOUND    /    TEST DATA',18,25,12,'#476456',650,MONO);
  label('Survey handoff',17,57,29,'#223c34',650,DISPLAY);
  chart(16,76,180,181);
  const end=mix(44,138,mark);
  if(mark>0){path([[44,212],[end,mix(212,153,mark)]],GOLD,3);if(mark>.9)path([[126,156],[139,152],[135,165]],GOLD,3);}
  fieldRows.forEach(([name,value],i)=>{
    const y=86+46*i;label(name,210,y,12,'#4d685c',550);
    const strip=cache('field-'+i,340,27,()=>label(value,2,21,17,'#203d36',540,MONO));
    g.drawImage(strip,208,y+1,340,27);
    if(hidden>0)fade(hidden,()=>crop(208,y+1,340,27,0,()=>{
      box(208,y+1,340,27,0,paper);
      saved(()=>{g.filter='blur(5px)';g.drawImage(strip,208,y+1,340,27);});
    }));
  });
}
function privateScene(sc,e){
  const t=sc.beat,hidden=ramp(t,e['hide-details']-.04,.52);
  desktop();move(SX,SY,1,()=>surveySheet(hidden,ramp(t,e['mark-survey'],.8)));
  dimArea(SX,SY,SW,SH,1);nativeOverlay(t>=e['hide-details']?'surveyAfter':'surveyBefore',ease(t/e['select-survey']));
  const mouse=point([[0,630,332],[e['mark-survey'],184,351],[e['mark-survey']+.8,279,291],
    [e['hide-details']-.3,356,447],[e['hide-details']+.9,356,447],[e['hide-details']+2,576,331]],t);
  pointer(...mouse,{hit:t-e['hide-details']});
}
function showSurface(key,x,y,scale,fn){
  move(x,y,scale,()=>{ui(key);if(fn)fn();});
}
function printScene(sc,e){
  const t=sc.beat,open=e['open-print'],p=ease((t-open+.05)/.55);
  if(p<1){privateScene({...sc,beat:15},{'hide-details':6,'select-survey':1,'mark-survey':3});}
  const state=t>=e['print-sheet']?'printing':t>=e.monochrome?'printBW':t>=e.portrait?'printPortrait':'printAuto';
  fade(p,()=>move(8,6+(1-p)*18,1,()=>{
    ui(state);
    pointer(...point([[open,483,411],[e.portrait,603,241],[e.monochrome,650,332],[e['print-sheet'],682,450]],t),{hit:t-[open,e.portrait,e.monochrome,e['print-sheet']].filter(a=>a<=t).at(-1)});
  }));
}
function pdfScene(sc,e){
  const t=sc.beat,start=e['pdf-drag'],drop=e['pdf-drop'],p=ramp(t,start,drop-start);
  desktop();shadowBox(62,46,473,382,12,'#e9ecdF');
  box(62,46,473,40,10,'#32484a');label('Field notes',81,73,17,ink,560);
  label('Field report',86,139,33,'#293e37',650,DISPLAY);
  label('Lowwater Sound  /  Survey 07',88,167,14,'#526c61');
  box(87,200,418,173,7,'#dbe2d6',p>0?sea:'#a9b9ad');
  if(p<1)label('Attachments',106,233,17,'#4a6559',550);
  if(p===1){captured(108,224,170,85,false);label('Lowwater.pdf',108,338,20,'#2d483c',580);}
  fade(ease((t-e['pdf-saved']+.04)/.4)*(1-ramp(t,start+.2,.6)),()=>ui(t>=start-.45?'pdfDrag':'pdf',516,260));
  const [x,y]=point([[0,342,303],[start,656,356],[drop,267,280]],t);
  if(p>0 && p<1){shadowBox(x-65,y-37,130,74,5,'#fff');captured(x-61,y-33,122,61,false);}
  pointer(x,y,{hit:t-drop});
}
function trimScene(sc,e){
  const t=sc.beat,open=e['open-trim'];
  const a=ramp(t,e['trim-start'],1.35),b=ramp(t,e['trim-end'],1.25);
  let key=a===0?'trimWhole':'trim'+Math.max(1,Math.round(4*a+4*b));
  if(t>=e['play-trim'])key='play'+Math.min(7,Math.floor((t-e['play-trim'])*2.5));
  if(t>=e['save-trim'])key='trimSave';
  const p=ease((t-open+.08)/.52);
  if(p<1){desktop();fade(ease((t-e['film-saved']+.1)/.35),()=>ui(t>=open-.55?'filmTrim':'film',516,260));pointer(...point([[0,523,311],[open,700,459]],t));}
  fade(p,()=>move(84,12+(1-p)*22,1,()=>{
    ui(key);const x=54+128*a,X=574-128*b;
    const loc=point([[open,460,343],[e['trim-start'],54,374],[e['trim-start']+1.35,182,374],[e['trim-end'],574,374],[e['trim-end']+1.25,446,374],[e['play-trim'],65,424],[e['save-trim'],521,424]],t);
    pointer(...(t>=e['trim-start']&&a<1?[x,374]:t>=e['trim-end']&&b<1?[X,374]:loc),{hit:t-e['save-trim']});
  }));
}
function remoteScene(sc,e){
  const t=sc.beat,pin=e['pin-picture'],menu=e['pin-menu'],send=e['select-mac'],arrive=e['pin-arrives'];
  const sendP=ramp(t,send,arrive-send);
  const machines=[[21,106,false],[437,106,true]];
  for(const [x,y,mac] of machines){
    label(mac?'Atlas Mac':'Windows PC',x+166,y-18,22,ink,600,DISPLAY,'center');
    monitorShell(x,y,332,240,mac);
    crop(x+8,y+8,316,218,5,()=>move(x+8,y+8,.395,()=>{
      if(mac){reportPart(1,0,0,800,550);if(t>=arrive)pinnedPicture(146,147,514,'clean',false);}
      else{desktop();if(t<pin)thumbnail(546,290,t>=pin-.6,'clean');else pinnedPicture(120,119,554,'clean',true);}
    }));
  }
  if(t>=menu && t<send+.55)fade(ease((t-menu+.05)/.3)*(1-ramp(t,send,.5)),()=>move(220,231,1,()=>{
    ui('pick');pointer(...point([[menu,124,58],[send,105,117]],t),{hit:t-send});
  }));
  if(t>=send && t<arrive){const x=mix(190,600,sendP),y=206-62*Math.sin(sendP*Math.PI);shadowBox(x-65,y-32,130,65,3,'#26343a');captured(x-65,y-32,130,65,false);}
  if(t>=arrive)label('Pinned on Atlas Mac',400,439,27,ink,590,DISPLAY,'center');
  if(t<menu){const x=t<pin?289:237,y=t<pin?254:169;pointer(x,y,{hit:t-pin});}
}

const chapters={hook:'Drag and copy',quick:'Quick capture',private:'Hide private details',print:'Print',pdf:'PDF',trim:'Trim recording',history:'Clipboard history',scroll:'Scrolling capture',devices:'Pin on another computer'};
const renderers={hook,quick,private:privateScene,print:printScene,pdf:pdfScene,trim:trimScene,history:historyScene,scroll:scrollScene,devices:remoteScene};
function actionLine(sc,e){
  const t=sc.beat;
  switch(sc.id){
    case 'hook':return t<e['drag-start']?['PrtSc','Capture area',e['print-screen']]:['Ctrl + drag','Release to copy',e['drag-copy']];
    case 'quick':return t<e['front-window']?['Alt+Shift+PrtSc','Last area',e['repeat-area']]:['Alt+PrtSc','Front window',e['front-window']];
    case 'private':return ['Ctrl+H','Hide private details',e['hide-details']];
    case 'print':return ['Ctrl+P',t<e.monochrome?'Print preview':'Black and white',e['open-print']];
    case 'pdf':return ['move','Drag the saved file',e['pdf-drag']];
    case 'trim':return ['video',t<e['play-trim']?'Choose the part to keep':t<e['save-trim']?'Play':'Save trimmed',e['save-trim']];
    case 'pin':return t<e['thumb-pin']?['area','Click to pin',e['thumb-hover']]:['move','Drag a corner',e['corner-grab']];
    case 'markup':{
      if(t>=e['capture-menu'])return ['keys','Capture menu',e['capture-menu']];
      const [id,,text]=currentFamily(t,e);return ['area',text,e[id]];
    }
    case 'history':return t<e['history-open']?['Alt+Win+V','Clipboard history',e['history-open']]:['copy',t<e['entry-pin']?'Pin an entry':'Pinned',e['entry-pin']];
    case 'scroll':return ['Ctrl+L','Scrolling capture',e['scroll-start']];
    case 'devices':return ['monitor',t<e['pin-menu']?'Pin the screenshot':t<e['pin-arrives']?'Pin on':'Pinned on Atlas Mac',e['select-mac']];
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
  label(chapters[sc.id],x,y-13,format==='tall'?16:12,'#9cb5b9',500,MONO);
  label('00:'+String(Math.floor(sc.frame/FPS)).padStart(2,'0')+' / 00:'+duration(),end,y-13,format==='tall'?16:12,'#9cb5b9',500,MONO,'right');
}
function stage(sc,e){
  const tall=format==='tall',framed=['hook','quick','private','print','pdf','trim'].includes(sc.id);
  let x=tall?22:426,y=tall?421:95,k=tall?.845:1.015;
  if(tall && sc.id==='devices'){x=3;y=387;k=.894;}
  const enter=ease(sc.local/.32);
  move(x,y+(1-enter)*12,k,()=>{
    if(framed){
      shadowBox(0,0,800,540,14,'#243941');
      crop(0,0,800,540,14,()=>renderers[sc.id](sc,e));
      box(.5,.5,799,539,14,null,'#a3ccce55',1.1);
    }else renderers[sc.id](sc,e);
  });
}

function heading(sc,e){
  const tall=format==='tall',x=tall?46:62,slide=ease(sc.local/.42),a=1-slide;
  let fs=tall?69:66;
  if(sc.id==='hook')fs=tall?90:79;
  const lines=tall && sc.id!=='devices'?wrapWords(sc.title.join(' '),W-2*x,fs,680,DISPLAY):sc.title;
  const base=tall?243:sc.title.length===1?323:280;
  const leading=sc.id==='hook' && !tall?80:tall?72:66;
  fade(.35+.65*slide,()=>{
    lines.forEach((str,i)=>label(str,x,base+i*leading+a*11,fs,ink,680,DISPLAY));
    const sub=wrapWords(sc.sub,tall?620:330,tall?26:21,450,TEXT);
    const sy=base+(lines.length-1)*leading+(tall?49:49);
    sub.forEach((str,i)=>label(str,x,sy+i*(tall?34:29)+a*8,tall?26:21,'#b9cccc',450));
  });
  actionCaption(sc,e,x,tall?1040:490);
  if(tall && sc.id==='private'){
    label('Survey handoff',x,922,16,muted,500);
    const p=ramp(sc.beat,e['hide-details']-.04,.52);
    crop(x,939,614,76,9,()=>move(x-210*1.65,939-72*1.65,1.65,()=>surveySheet(p)));
  }
  if(tall && sc.id==='print' && sc.beat>=e['open-print']){
    const bw=sc.beat>=e.monochrome, state=bw?'printBW':sc.beat>=e.portrait?'printPortrait':'printAuto';
    const im=surfaceImage(state),k=im.width/surfaces[state].size[0], y=bw?307:220;
    label(bw?'Print in':'Orientation',x,922,16,muted,500);
    g.drawImage(im,453*k,y*k,285*k,44*k,x,940,480,74);
  }
  if(tall && sc.id==='markup' && sc.beat>=e['tool-open'] && sc.beat<e['capture-menu']){
    const [,active]=currentFamily(sc.beat,e);
    const row=surfaces[active].commands.filter(c=>c[0]==='glass').at(-1);
    const [,rx,ry,rw,rh]=row,im=surfaceImage(active),k=im.width/800;
    label('Tool options',x,927,16,muted,500);
    const z=Math.min(1.44,(W-2*x)/rw);
    g.drawImage(im,(rx-1)*k,(ry-1)*k,(rw+2)*k,(rh+2)*k,x,940,(rw+2)*z,(rh+2)*z);
  }
  if(tall && sc.id==='history' && sc.beat>=e['history-open']){
    const im=surfaceImage(sc.beat>=e['entry-pin']?'pinned':'history'),k=im.width/468;
    label('Clipboard entry',x,927,16,muted,500);
    g.drawImage(im,46*k,120*k,374*k,40*k,x,944,621,66);
  }
}

function masthead(){
  const tall=format==='tall',x=tall?43:58,y=tall?66:44;
  logo(x,y-20,39);label('Skyshot',x+45,y+9,23,'#e4efed',620,DISPLAY);
  label('2.1.0',x+134,y+8,14,'#95afaf',500,MONO);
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

window.fixture = key => {
  if(key==='surveyDesk')return cache('survey-desk',800,540,()=>{desktop();move(SX,SY,1,()=>surveySheet(0));},1).toDataURL('image/png').split(',')[1];
  if(key==='surveyPrint')return cache('sheet-file',SW,SH,()=>surveySheet(1),1).toDataURL('image/png').split(',')[1];
  const desk=key==='desk', w=desk?800:SW, h=desk?540:SH;
  return cache('reference-'+key,w,h,()=>desk?desktop():captured(0,0,w,h,false),1).toDataURL('image/png').split(',')[1];
};

window.proof=key=>{
  const [w,h]=surfaces[key].size;
  return cache('proof-'+key,w,h,()=>{
    box(0,0,w,h,0,'#2e343a');
    if(overlayStates.includes(key))move(-80,-69,1,()=>{desktop();if(key.startsWith('survey'))move(SX,SY,1,()=>surveySheet(key==='surveyAfter'?1:0));dimArea(SX,SY,SW,SH,1);ui(key);});
    else if(key==='thumb'||key==='thumbHot')thumbnail(30,30,key==='thumbHot','clean');
    else if(key==='pin')pinnedPicture(34,34,554,'clean',true,true);
    else if(key==='join')move(24,24,1,()=>deviceWindow(true,4.4,{code:1,paired:5}));
    else ui(key);
  },1).toDataURL('image/png').split(',')[1];
};
