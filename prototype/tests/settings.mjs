import {readFileSync,writeFileSync,mkdtempSync,mkdirSync} from 'node:fs'
import {execFileSync} from 'node:child_process'
import path from 'node:path'
mkdirSync('tmp',{recursive:true})
const profile=mkdtempSync(path.resolve('tmp/firefox-settings-'))
function check(){
 const get=s=>document.querySelector(s)
 const click=s=>get(s).click()
 const expect=v=>{if(!v)throw Error('Проверка не прошла')}
 try{
 const push=get('#global-push')
 expect(push.innerText.includes('commit & push · 53'))
 push.click()
 expect(get('#modal').innerText.includes('Все пространства'))
 click('#modal .primary')
 expect(get('#global-push')===push && push.offsetHeight===36)
 if(location.hash==='#overview'){switchTab('Обзор');return}
 const pages=Array.from(document.querySelectorAll('.settings-nav button'),b=>b.textContent)
 expect(pages.length===6&&!pages.includes('Теги'))
 Array.from(document.querySelectorAll('#desk-nav button')).find(b=>b.textContent==='Теги').click()
 expect(get('#content h2').textContent==='Теги')
 expect(get('.main-head [onclick="defaultsEditor()"]'))
 general('settings')
 if(location.hash==='#projects'){
  switchSpace(1);switchTab('Проекты')
  expect(document.querySelectorAll('.project-branch').length===4)
  expect(get('#global-push').innerText.includes('53'))
  return
 }
 if(location.hash!=='#local'){
 $('git-repo').value='git@example.test:demo/desk.git'
 click('.storage .connect .primary')
 expect(get('.storage').innerText.includes('Получить'))
 click('[aria-label="Изменить папку с данными"]')
 $('desk-folder').value='~/Example'
 $('desk-folder').dispatchEvent(new KeyboardEvent('keydown',{key:'Escape',bubbles:true}))
 expect(!db.settings.deskFolder&&!get('.storage .editor'))
 click('[aria-label="Изменить автора коммитов"]')
 $('git-name').value='Пример'
 $('git-email').value='desk@example.test'
 click('.storage .editor-foot .primary')
 expect(db.settings.gitName==='Пример')
 if(location.hash==='#edit')click('[aria-label="Изменить автора коммитов"]')
 }
 expect(document.body.scrollWidth<=innerWidth)
 expect(get('.storage .primary').offsetHeight===get('.storage .ghost').offsetHeight)
 document.title='PASS'
 }catch(e){document.body.innerText='FAIL '+e+' '+e.stack}
}
const html=readFileSync('public/index.html','utf8').replace('</body>',()=>'<script>('+check.toString()+')()</script></body>')
for(const name of ['local','connected','edit','overview','projects']){
 const file=path.resolve('tmp/settings-'+name+'.html')
 writeFileSync(file,html)
 execFileSync('firefox',['--headless','--no-remote','--profile',profile,'--window-size',name==='edit'?'1120,900':'1600,1000','--screenshot',file.replace('.html','.png'),'file://'+file+'#'+name],{timeout:20000})
}
