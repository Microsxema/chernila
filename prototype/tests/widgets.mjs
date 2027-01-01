import {readFileSync,writeFileSync,mkdtempSync} from 'node:fs'
import {execFileSync} from 'node:child_process'
import path from 'node:path'
const profile=mkdtempSync(path.resolve('tmp/firefox-widgets-'))
function check(){
 const get=s=>document.querySelector(s)
 const expect=x=>{if(!x)throw Error('assertion')}
 try{
 switchSpace(1)
 if(location.hash==='#test-clock'){ get("#bar-time").click(); expect(get('.clock-panel').getBoundingClientRect().top===46); return }
 const w=widgets().find(w=>w.type==='tasks')
 get('.widget-head .widget-icon').click()
 const boxes=document.querySelectorAll('.column-picks input')
 expect(boxes.length===3)
 boxes[0].click()
 for(const id of ['widget-color','widget-parent','widget-span']){
  const style=getComputedStyle($(id))
  expect(style.backgroundImage!=='none' && style.paddingRight==='38px')
 }
 expect(getComputedStyle($('widget-type')).backgroundImage==='none')
 if(location.hash==='#test-narrow')$('widget-parent').selectedOptions[0].textContent='Рабочая зона с очень длинным названием для проверки отступа'
 const rect=id=>$(id).getBoundingClientRect()
 expect(rect('widget-name').width===rect('widget-tags').width)
 expect(get('.widget-editor').scrollWidth<=get('.widget-editor').clientWidth)
 if(location.hash==='#test-narrow')return
 expect(rect('widget-color').x===rect('widget-parent').x)
 get('.column-pick-head button').click()
 expect(boxes[0].checked)
 boxes[0].click()
 if(location.hash==='#test-columns')return
 get('#record-editor .primary').click()
 expect(w.hiddenColumns[0]===boardColumns()[0][2].id)
 expect(document.querySelectorAll('.compact .kanban-column').length===2)
 expect(get('.compact .kanban-add').getAttribute('onclick').includes('-1,1'))
 expect(JSON.parse(localStorage.getItem('chernila-demo-browser-v1')).spaces[1].widgets[0].hiddenColumns.length===1)
 if(location.hash==='#test-widget')return
 switchTab('Задачи')
 expect(document.querySelectorAll('.kanban-column').length===3)
 switchTab('Обзор')
 get('.clock').click()
 expect(document.querySelectorAll('.mini-month button').length===42)
 get('.clock-add button:nth-child(2)').click()
 expect($('ag-kind').value==='Напоминание'&&$('ag-date').value===localDay())
 switchTab('Обзор')
 window.scrollTo(0,0);$('bar-time').click()
 expect(get('.clock-panel').getBoundingClientRect().right<=innerWidth)
 }catch(e){document.body.innerText='FAIL '+e+' '+e.stack}
}
const html=readFileSync('public/index.html','utf8').replace('</body>',()=>'<script>('+check.toString()+')()</script></body>')
for(const name of ['columns','narrow','widget','clock','quickadd']){
 const file=path.resolve('tmp/preview-'+name+'.html')
 writeFileSync(file,html)
 execFileSync('firefox',['--headless','--no-remote','--profile',profile,'--window-size',name==='narrow'?'960,960':'1600,1000','--screenshot',file.replace('.html','.png'),'file://'+file+'#test-'+name],{timeout:20000})
}
