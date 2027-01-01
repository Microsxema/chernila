import {projectBranches} from './project-git.mjs';
import http from 'node:http';
import {readFile,writeFile,rename,mkdir,stat,access,statfs} from 'node:fs/promises';
import {constants} from 'node:fs';
import {randomBytes,timingSafeEqual} from 'node:crypto';
import {homedir,totalmem,freemem,loadavg,cpus} from 'node:os';
import path from 'node:path';
import {fileURLToPath} from 'node:url';
import {spawn,execFile} from 'node:child_process';

const root=path.dirname(fileURLToPath(import.meta.url));
const port=Number(process.env.PORT||4177);
const store=path.resolve(process.env.CHERNILA_DATA_DIR||path.join(process.env.XDG_DATA_HOME||path.join(homedir(),'.local','share'),'chernila-refined'));
const file=path.join(store,'workspace.json');
const native=process.env.CHERNILA_NATIVE==='1';
const token=randomBytes(32).toString('hex');
const template=await readFile(path.join(root,'public','index.html'),'utf8');
await mkdir(store,{recursive:true,mode:0o700});
let state=null,revision=0;
try {const saved=JSON.parse(await readFile(file,'utf8')); if(!validState(saved.state)||!Number.isSafeInteger(saved.revision))throw Error('Invalid saved data');state=saved.state;revision=saved.revision;} catch(e){if(e.code!=='ENOENT'){console.error('Не удалось прочитать данные, файл не изменён:',file,e.message);process.exit(1);}}
let saving=Promise.resolve();
function validState(s){return !!s&&typeof s==='object'&&Array.isArray(s.spaces)&&s.spaces.length>0&&s.spaces.every(x=>x&&typeof x.name==='string'&&Array.isArray(x.projects)&&x.projects.every(p=>p&&typeof p.name==='string'&&typeof p.path==='string'&&Array.isArray(p.launchers)))&&s.settings&&typeof s.settings==='object';}
function json(res,code,obj){res.writeHead(code,{'Content-Type':'application/json; charset=utf-8','Cache-Control':'no-store','X-Content-Type-Options':'nosniff'});res.end(JSON.stringify(obj));}
async function body(req){let bufs=[],size=0;for await(const b of req){size+=b.length;if(size>32*1024*1024)throw Error('Слишком большой запрос');bufs.push(b);}return JSON.parse(Buffer.concat(bufs).toString('utf8'));}
function auth(req){let t=req.headers['x-chernila-token'];return typeof t==='string'&&/^[a-f0-9]{64}$/.test(t)&&timingSafeEqual(Buffer.from(t),Buffer.from(token));}
const allowedHost=h=>h==='127.0.0.1:'+server.address().port||h==='localhost:'+server.address().port;
async function executable(name){for(const dir of (process.env.PATH||'').split(path.delimiter).filter(Boolean)){const p=path.join(dir,name);try{await access(p,constants.X_OK);if((await stat(p)).isFile())return p;}catch{}}throw Error('Программа не найдена: '+name);}
async function terminal(command,args,cwd){for(const [name,prefix] of [['foot',[]],['kitty',[]],['alacritty',['-e']],['wezterm',['start','--']],['gnome-terminal',['--']],['konsole',['-e']],['xterm',['-e']]]){let bin;try{bin=await executable(name);}catch{continue;}return run(bin,[...prefix,command,...args],cwd);}throw Error('Не найден поддерживаемый терминал (foot, kitty, alacritty, wezterm, gnome-terminal, konsole, xterm).');}
async function run(bin,args,cwd){return new Promise((resolve,reject)=>{const child=spawn(bin,args,{cwd,detached:true,stdio:'ignore',shell:false});child.once('error',reject);child.once('spawn',()=>{child.unref();resolve();});});}
async function launch(x){if(!native)throw Error('Локальные программы отключены. Включите CHERNILA_NATIVE=1.');if(process.platform!=='linux')throw Error('Запуск приложений поддерживается только в Linux.');if(typeof x.path!=='string'||x.path.includes('\0'))throw Error('Некорректная директория.');let cwd=x.path==='~'?homedir():x.path.startsWith('~/')?path.join(homedir(),x.path.slice(2)):x.path;if(!path.isAbsolute(cwd)||!(await stat(cwd)).isDirectory())throw Error('Директория не найдена.');
if(x.id==='ssh'||x.id==='tunnel'){const login=String(x.login||'');if(!/^[A-Za-z0-9_][A-Za-z0-9_.-]*@[A-Za-z0-9][A-Za-z0-9.-]*$/.test(login))throw Error('Ожидается пользователь@хост (IPv4 или DNS).');let args=[];if(x.id==='tunnel'){const local=Number(x.local),remote=Number(x.remote),target=String(x.target||'');if(!Number.isInteger(local)||local<1||local>65535||!Number.isInteger(remote)||remote<1||remote>65535||!(/^[A-Za-z0-9][A-Za-z0-9.-]*$/.test(target)))throw Error('Проверьте адрес и порты туннеля.');args=['-N','-L','127.0.0.1:'+local+':'+target+':'+remote];}return terminal(await executable('ssh'),[...args,'--',login],cwd);}
const valid={webstorm:{'webstorm .':['webstorm','.']},files:{'xdg-open .':['xdg-open','.']},claude:{'claude':['claude'],'claude --resume':['claude','--resume'],'claude --continue':['claude','--continue']},codex:{'codex':['codex'],'codex resume':['codex','resume'],'codex resume --last':['codex','resume','--last']},terminal:{'$SHELL':['$SHELL']}};
const map=Object.hasOwn(valid,x.id)?valid[x.id]:null;const cmd=map&&Object.hasOwn(map,x.command)?map[x.command]:null;if(!cmd)throw Error('Произвольная команда не разрешена. Скопируйте её и запустите вручную.');
if(x.id==='terminal'){const shell=process.env.SHELL||'/bin/sh';return terminal(shell,[],cwd);}
const prog=await executable(cmd[0]);if(x.id==='codex'||x.id==='claude')return terminal(prog,cmd.slice(1),cwd);return run(prog,cmd.slice(1),cwd);}
const safeJson=obj=>JSON.stringify(obj).replace(/</g,'\\u003c').replace(/\u2028/g,'\\u2028').replace(/\u2029/g,'\\u2029');
const server=http.createServer(async(req,res)=>{try{
if(!allowedHost(req.headers.host))return json(res,403,{error:'Invalid host'});
const url=new URL(req.url,'http://127.0.0.1');
if(req.method==='GET'&&url.pathname==='/'){const boot='<script>window.CHERNILA_BOOT='+safeJson({state,revision,token,native,store})+';</script>';res.writeHead(200,{'Content-Type':'text/html; charset=utf-8','Cache-Control':'no-store','X-Content-Type-Options':'nosniff','X-Frame-Options':'DENY','Referrer-Policy':'no-referrer','Content-Security-Policy':"default-src 'self'; script-src 'self' 'unsafe-inline'; style-src 'self' 'unsafe-inline'; connect-src 'self'; img-src 'self' data: blob:; object-src 'none'; base-uri 'none'; frame-ancestors 'none'"});return res.end(template.replace('<script>',()=>boot+'<script>'));}
if(!url.pathname.startsWith('/api/'))return json(res,404,{error:'Not found'});
if(req.method!=='POST'||!auth(req)||req.headers.origin!=='http://'+req.headers.host||!String(req.headers['content-type']).startsWith('application/json'))return json(res,403,{error:'Forbidden'});
const x=await body(req);if(!x||typeof x!=='object')return json(res,400,{error:'Invalid request'});
if(url.pathname==='/api/save'){let result;const job=saving.then(async()=>{if(x.revision!==revision){result=[409,{error:'Данные изменены в другом окне. Перезагрузите страницу перед сохранением.',revision}];return;}if(!validState(x.state)){result=[400,{error:'Некорректные данные'}];return;}const next=revision+1;const tmp=file+'.'+randomBytes(6).toString('hex')+'.tmp';await writeFile(tmp,JSON.stringify({revision:next,state:x.state},null,2),{mode:0o600});await rename(tmp,file);state=x.state;revision=next;result=[200,{revision}];});saving=job.catch(()=>{});await job;return json(res,...result);}
if(url.pathname==='/api/project-branches'){
 const space=Number.isInteger(x.spaceIndex)&&state?.spaces[x.spaceIndex]
 if(!space||x.revision!==revision)return json(res,409,{error:'Обновите данные'})
 return json(res,200,await projectBranches(space.projects))
}
if(url.pathname==='/api/system'){const d=await statfs(store);let processes=[];try{const out=await new Promise((resolve,reject)=>execFile('ps',['-eo','comm=,pcpu=,rss=','--sort=-pcpu'],{timeout:3000,maxBuffer:1024*1024},(err,stdout)=>err?reject(err):resolve(stdout)));processes=out.trim().split('\n').slice(0,25).map(line=>{const m=line.trim().match(/^(.*?)\s+([\d.]+)\s+(\d+)$/);return m?[m[1],Number(m[2]),Number(m[3])*1024]:null}).filter(Boolean)}catch{}return json(res,200,{load:Math.round(loadavg()[0]/Math.max(1,cpus().length)*100),memTotal:totalmem(),memUsed:totalmem()-freemem(),diskTotal:d.blocks*d.bsize,diskUsed:(d.blocks-d.bavail)*d.bsize,processes});}
if(url.pathname==='/api/launch'){await launch(x);return json(res,200,{ok:true});}
return json(res,404,{error:'Not found'});
}catch(e){json(res,400,{error:String(e.message||'Ошибка')});}});
server.listen(port,'127.0.0.1',()=>{console.log('Chernila: http://127.0.0.1:'+server.address().port);console.log('Файл данных: '+file);console.log('Запуск программ: '+(native?'включён':'выключен'));});
