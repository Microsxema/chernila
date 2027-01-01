import {readFileSync,writeFileSync,mkdtempSync} from 'node:fs'
import {execFileSync} from 'node:child_process'
import path from 'node:path'
const profile=mkdtempSync(path.resolve('tmp/firefox-edit-'))
function check(){
 const get=s=>document.querySelector(s)
 const expect=x=>{if(!x)throw Error('assertion')}
 try{
 switchSpace(1)
 if(location.hash==='#tags'){
 get('.widget-head .widget-icon').click()
 const field=$('widget-tags')
 const key=k=>field.dispatchEvent(new KeyboardEvent('keydown',{key:k,bubbles:true,cancelable:true}))
 field.focus();field.click()
 expect(!field.list&&get('#tag-suggestions').children.length===6)
 key('Escape')
 expect(!get('#tag-suggestions')&&get('#record-editor form'))
 field.value='#backend #ru'
 field.dispatchEvent(new Event('input',{bubbles:true}))
 key('ArrowDown');key('Enter')
 expect(field.value==='#backend #rust ')
 field.click()
 get('#tag-choice-0').click()
 expect(tagsOf(field.value).length===3)
 field.value='#backend '
 field.dispatchEvent(new Event('input',{bubbles:true}))
 field.dispatchEvent(new Event('input',{bubbles:true}))
 return
 }
 switchTab('Задачи')
 const checkReadMode=()=>{
  expect(!get('.kanban-head .widget-icon, .column-tools, .kanban-head [onclick^="setupColumn"]'))
  expect(document.querySelectorAll('.kanban-head .kanban-add').length===boardColumns().length)
  expect(get('.task-menu'))
 }
 checkReadMode()
 const toggle=()=>get('button[onclick="toggleColumns()"]').click()
 toggle()
 if(location.hash==='#normal'){
  expect(get('.column-tools'))
  toggle()
  checkReadMode()
  return
 }
 const old=boardColumns()[0][2].id
 const first=get('.column-tools')
 expect(first.firstElementChild.disabled)
 first.children[1].click()
 expect(boardColumns()[1][2].id===old)
 get('.column-tools').lastElementChild.click()
 expect($('column-title'))
 cancelRecordEditor()
 if(location.hash==='#small')renameColumn(0,'Согласование с заказчиком')
 expect(!get('.kanban-head .kanban-add'))
 }catch(e){document.body.innerText='FAIL '+e+' '+e.stack}
}
const html=readFileSync('public/index.html','utf8').replace('</body>',()=>'<script>('+check.toString()+')()</script></body>')
for(const name of ['tags','normal','cols','small']){
 const file=path.resolve('tmp/edit-'+name+'.html')
 writeFileSync(file,html)
 execFileSync('firefox',['--headless','--no-remote','--profile',profile,'--window-size',name==='small'?'1040,850':'1600,1000','--screenshot',file.replace('.html','.png'),'file://'+file+'#'+name],{timeout:20000})
}
