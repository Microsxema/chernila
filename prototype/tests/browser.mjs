import {readFileSync,writeFileSync,mkdtempSync,mkdirSync} from 'node:fs'
import {execFileSync} from 'node:child_process'
import path from 'node:path'
mkdirSync('tmp',{recursive:true})
const profile=mkdtempSync(path.resolve('tmp/firefox-'))
function check(){
 const get=s=>document.querySelector(s)
 const expect=v=>{if(!v)throw Error('Проверка не прошла')}
 try{
 if(location.hash==='#reload'){
  expect(db.spaces[1].data.tasks.at(-1).done && db.spaces[0].data.tasks.at(-1).title==='Получить посылку')
  switchTab('Календарь')
  return
 }
 get('#desk-nav button').click()
 expect(get('#desk-hits').innerText.includes('Обсудить интеграцию'))
 get('#desk-nav button:nth-of-type(2)').click()
 expect(document.querySelectorAll('.date-cell').length===42)
 get('.agenda-side button:nth-of-type(2)').click()
 $('rec-title').value='Получить посылку'
 $('ag-space').value='0';$('ag-space').onchange()
 $('ag-time').value='18:00'
 get('#record-editor .primary').click()
 expect(get('.agenda-side').innerText.includes('Получить посылку'))
 expect(get('.dense .kanban-check').offsetWidth>0 && get('.dense .kanban-check + div').offsetWidth>150)
 get('.agenda-side button:nth-of-type(3)').click()
 $('rec-title').value='Обсудить макеты'
 $('ag-space').value='1';$('ag-space').onchange()
 $('ag-project').selectedIndex=1;$('ag-column').selectedIndex=2
 $('ag-time').value='19:00'
 get('#record-editor .primary').click()
 expect(get('.agenda-side').innerText.includes('Обсудить макеты'))
 switchSpace(1);switchTab('Задачи')
 const find=()=>[...document.querySelectorAll('.kanban-card')].find(e=>e.innerText.includes('Обсудить макеты'))
 find().querySelector('.kanban-check').click()
 expect(find().closest('.kanban-column').innerText.includes('Созвоны')&&find().querySelector('[aria-pressed=true]'))
 expect(JSON.parse(localStorage.getItem('chernila-demo-browser-v1')).spaces[1].data.tasks.at(-1).done)
 if(location.hash==='#calendar')switchTab('Календарь')
 if(location.hash==='#views')showView('сегодня #работа')
 expect(document.body.scrollWidth<=innerWidth)
 }catch(e){document.body.innerText='FAIL '+e+' '+e.stack}
}
const html=readFileSync('public/index.html','utf8').replace('</body>',()=>'<script>('+check.toString()+')()</script></body>')
for(const name of ['calendar','reload','board','views']){
 const file=path.resolve('tmp/desktop-'+(name==='reload'?'calendar':name)+'.html')
 writeFileSync(file,html)
 execFileSync('firefox',['--headless','--no-remote','--profile',profile,'--window-size','1600,1000','--screenshot',path.resolve('tmp/desktop-'+name+'.png'),'file://'+file+'#'+name],{timeout:20000})
}
