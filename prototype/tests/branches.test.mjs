import {test} from 'node:test'
import assert from 'node:assert/strict'
import {mkdtemp,mkdir,writeFile,rm} from 'node:fs/promises'
import path from 'node:path'
import {tmpdir} from 'node:os'
import {projectBranches,projectBranch} from '../project-git.mjs'

test('Read branch from Git metadata without changing the working tree',async t=>{
 const base=await mkdtemp(path.join(tmpdir(),'desk-git-'))
 t.after(()=>rm(base,{recursive:true,force:true}))
 const folder=path.join(base,'demo project')
 const git=path.join(folder,'.git')
 await mkdir(path.join(git,'refs','heads'),{recursive:true})
 await mkdir(path.join(git,'objects'))
 await mkdir(path.join(folder,'sub'))
 const head=path.join(git,'HEAD')
 await writeFile(head,'ref: refs/heads/feature/widget\n')
 const rows=await projectBranches([folder,folder,base,path.join(folder,'sub')].map((path,id)=>({path,id})))
 assert.deepEqual(rows.map(x=>x.branch),['feature/widget','feature/widget',null,'feature/widget'])
 await writeFile(head,'ref: refs/heads/main\n')
 assert.equal(await projectBranch(folder),'main')
 await writeFile(head,'0123456789abcdef0123456789abcdef01234567\n')
 assert.match(await projectBranch(folder),/^HEAD · 0123456/)
 assert.equal(await projectBranch('relative'),null)
 assert.equal(await projectBranch(path.join(base,'missing')),null)
})
