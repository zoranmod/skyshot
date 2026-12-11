import {readFileSync} from 'node:fs';
export const edit=JSON.parse(readFileSync(new URL('./edit.json',import.meta.url),'utf8'));
export const FPS=edit.fps, BPM=edit.bpm, BEAT=FPS*60/BPM, BAR=4*BEAT;
export function makeCut(format){
  let frames=0;
  const scenes=edit.cuts[format].map(([chapter,take,first,last])=>{
    const start=frames;
    frames+=last-first;
    return {chapter,take,first,last,start,end:frames};
  });
  return {format,scenes,frames,starts:scenes.map(s=>s.start),width:format==='wide'?1920:1080,height:format==='wide'?1080:1920};
}
export const cuts={wide:makeCut('wide'),tall:makeCut('tall')};
export function atFrame(c,f){
  f=Math.min(c.frames-1,Math.max(0,Math.round(f)));
  const s=c.scenes.findLast(s=>s.start<=f);
  return {...s,source:s.first+f-s.start,frame:f};
}
export function eventsOf(take){
  const path=new URL('./recording-logs/'+take+'/events.csv',import.meta.url);
  return readFileSync(path,'utf8').trim().split(/\r?\n/).slice(1).map(row=>{
    const [frame,time,event]=row.split(',');
    return {frame:Number(frame),time:Number(time),event};
  });
}
export function eventFrames(cut){
  const events=[];
  for(const s of cut.scenes){
    const labels=edit.cues[s.take];
    if(!labels)continue;
    for(const log of eventsOf(s.take)){
      const label=labels.find(l=>l[0]===log.event);
      if(!label||log.frame<s.first||log.frame>=s.last)continue;
      const frame=s.start+log.frame-s.first, beat=Math.round(frame/BEAT);
      const repeat=s.take==='bar'&&log.event==='click 1000 978'&&log.frame>360;
      events.push({scene:s.take,id:repeat?'Reopen colours':label[1],kind:label[2],command:log.event,source:log.frame,frame,
        bar:Math.floor(beat/4)+1,beat:beat%4+1,offset:(frame-beat*BEAT)*1000/FPS});
    }
  }
  return events;
}
export function cueCsv(){
 const rows=['cut,take,event,source_frame,edit_frame,bar,beat,offset_ms,accent,logged_input'];
 for(const cut of Object.values(cuts))for(const e of eventFrames(cut)){
   rows.push([cut.format,e.scene,e.id,e.source,e.frame,e.bar,e.beat,e.offset.toFixed(3),e.kind,e.command].join(','));
 }
 return rows.join('\n')+'\n';
}
