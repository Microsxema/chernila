import {execFile} from 'node:child_process'
import {promisify} from 'node:util'
import {homedir} from 'node:os'
import path from 'node:path'

const run=promisify(execFile)
export async function projectBranch(folder){
 const cwd=folder.startsWith('~/')?path.join(homedir(),folder.slice(2)):folder
 if(!path.isAbsolute(cwd))return null
 const git=async args=>(await run('git',args,{
  cwd,timeout:1800,maxBuffer:8192,
  env:{PATH:process.env.PATH,HOME:homedir(),GIT_OPTIONAL_LOCKS:'0',GIT_TERMINAL_PROMPT:'0'}
 })).stdout.trim()
 try{
  const ref=await git(['symbolic-ref','-q','HEAD'])
  return ref.startsWith('refs/heads/')?ref.slice(11):null
 }catch(e){
  if(e.code!==1)return null
  try{return 'HEAD · '+await git(['rev-parse','--short','HEAD'])}catch{return null}
 }
}

export async function projectBranches(projects){
 const paths=[...new Set(projects.map(p=>p.path))]
 const branches=new Map()
 let i=0
 async function worker(){
  while(i<paths.length){
   const folder=paths[i++]
   branches.set(folder,await projectBranch(folder))
  }
 }
 await Promise.all([worker(),worker()])
 return projects.map(p=>({id:p.id,branch:branches.get(p.path)}))
}
