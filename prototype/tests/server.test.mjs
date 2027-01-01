import {test} from 'node:test';
import assert from 'node:assert/strict';
import {mkdtemp,rm,readFile,writeFile} from 'node:fs/promises';
import {tmpdir} from 'node:os';
import path from 'node:path';
import {spawn} from 'node:child_process';
import {once} from 'node:events';
import {fileURLToPath} from 'node:url';
const script=fileURLToPath(new URL('../server.mjs',import.meta.url));
async function start(dir,env={}){const child=spawn(process.execPath,[script],{env:{...process.env,PORT:'0',CHERNILA_NATIVE:'0',CHERNILA_DATA_DIR:dir,...env},stdio:['ignore','pipe','pipe']});let out='';try{const url=await new Promise((resolve,reject)=>{const t=setTimeout(()=>reject(new Error('startup timeout')),5000);child.stdout.on('data',b=>{out+=b;const m=out.match(/http:\/\/127\.0\.0\.1:\d+/);if(m){clearTimeout(t);resolve(m[0]);}});child.once('exit',c=>{clearTimeout(t);reject(new Error('server exited '+c));});});const html=await (await fetch(url)).text();const boot=JSON.parse(html.match(/window.CHERNILA_BOOT=(.*?);<\/script>/s)[1]);return {child,url,boot,html,post:(route,v,extra={})=>fetch(url+route,{method:'POST',headers:{'Content-Type':'application/json','X-Chernila-Token':boot.token,Origin:url,...extra},body:JSON.stringify(v)})};}catch(e){child.kill();throw e}}
async function stop(s){if(s&&s.child.exitCode===null){s.child.kill();await once(s.child,'exit')}}
test('local API: durable state, revision, request protection, real metrics and disabled launch',async()=>{const dir=await mkdtemp(path.join(tmpdir(),'chernila-test-'));let s;try{
s=await start(dir);assert.equal(s.boot.revision,0);assert.equal(s.boot.state,null);
const state={spaces:[{name:'Тест </script> $&',projects:[],data:{tasks:[{title:'Sample'}]}}],settings:{font:100}};
let r=await s.post('/api/save',{revision:0,state},{Origin:'https://example.test'});assert.equal(r.status,403);
r=await s.post('/api/save',{revision:0,state},{'X-Chernila-Token':'wrong'});assert.equal(r.status,403);
r=await s.post('/api/save',{revision:0,state});assert.equal(r.status,200);assert.equal((await r.json()).revision,1);
r=await s.post('/api/save',{revision:0,state});assert.equal(r.status,409);
const onDisk=JSON.parse(await readFile(path.join(dir,'workspace.json'),'utf8'));assert.deepEqual(onDisk.state,state);
assert.equal((await s.post('/api/project-branches',{revision:0,spaceIndex:0})).status,409);
assert.deepEqual(await (await s.post('/api/project-branches',{revision:1,spaceIndex:0})).json(),[]);
const metrics=await s.post('/api/system',{});assert.equal(metrics.status,200);assert.ok((await metrics.json()).memTotal>0);
assert.equal((await s.post('/api/launch',{id:'files',path:'~',command:'xdg-open .'})).status,400);
await stop(s);s=await start(dir);assert.deepEqual(s.boot.state,state);assert.equal(s.boot.revision,1);assert.ok(!s.html.includes('Тест </script>')); 
}finally{await stop(s);await rm(dir,{recursive:true,force:true})}});
test('opt-in launcher rejects arbitrary commands before any execution',async()=>{const dir=await mkdtemp(path.join(tmpdir(),'chernila-native-test-'));let s;try{s=await start(dir,{CHERNILA_NATIVE:'1'});const r=await s.post('/api/launch',{id:'terminal',path:dir,command:'sh -c arbitrary'});assert.equal(r.status,400);assert.match((await r.json()).error,/не разрешена/);}finally{await stop(s);await rm(dir,{recursive:true,force:true})}});
