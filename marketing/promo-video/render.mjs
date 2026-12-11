import {spawnSync} from 'node:child_process';
import {copyFileSync,createReadStream,statSync} from 'node:fs';
import {createServer} from 'node:http';
import {dirname,join,resolve} from 'node:path';
import {fileURLToPath} from 'node:url';

const root=dirname(fileURLToPath(import.meta.url));
const repo=resolve(root,'../..');
const python=process.env.PROMO_PYTHON || 'python';
function run(app,args){
  const result=spawnSync(app,args,{cwd:root,stdio:'inherit',windowsHide:true});
  if(result.error)throw result.error;
  if(result.status!==0)process.exit(result.status??1);
}

function preview(){
  const files=new Map([['/',['index.html','text/html; charset=utf-8']]]);
  for(const [format,ratio] of [['wide','16x9'],['tall','9x16']]){
    files.set('/out/skyshot-'+ratio+'.mp4',['out/skyshot-'+ratio+'.mp4','video/mp4']);
    files.set('/posters/video-'+format+'.webp',['posters/video-'+format+'.webp','image/webp']);
  }
  const server=createServer((req,res)=>{
    const entry=files.get(req.url);
    if(!entry){res.writeHead(404).end();return;}
    const file=join(root,entry[0]),size=statSync(file).size;
    const range=/^bytes=(\d+)-(\d*)$/.exec(req.headers.range??'');
    const start=range?Number(range[1]):0, end=range&&range[2]?Math.min(size-1,Number(range[2])):size-1;
    if(start>end||start>=size){res.writeHead(416,{'Content-Range':'bytes */'+size}).end();return;}
    const headers={'Content-Type':entry[1],'Accept-Ranges':'bytes','Content-Length':end-start+1};
    if(range)headers['Content-Range']='bytes '+start+'-'+end+'/'+size;
    res.writeHead(range?206:200,headers);
    createReadStream(file,{start,end}).pipe(res);
  });
  server.listen(0,'127.0.0.1',()=>console.log('Preview at http://127.0.0.1:'+server.address().port));
}

if(process.argv.includes('--preview')){
  preview();
}else{
  run(python,['takes.py']);
  if(!process.argv.includes('--frames')){
    run(python,['film.py']);
    run(python,['pictures.py']);
    run(process.execPath,['music.mjs','--mix']);
    run(process.execPath,['check.mjs']);
    run(process.execPath,['proof/delivery.mjs']);
    run(process.execPath,['proof/music.mjs']);
    run(process.execPath,['--test','timeline.test.mjs']);
    for(const [format,ratio] of [['wide','16x9'],['tall','9x16']]){
      copyFileSync(join(root,'out','skyshot-'+ratio+'.mp4'),join(repo,'site/video','skyshot-'+ratio+'.mp4'));
      copyFileSync(join(root,'posters','video-'+format+'.webp'),join(repo,'site/assets','video-'+format+'.webp'));
    }
    run(python,[join(repo,'packaging/msix/store-pictures.py'),repo,join(repo,'packaging/msix/store-pictures')]);
  }
}
