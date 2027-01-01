// Model-level smoke test (uses a lightweight DOM stub; not a browser rendering test).
const fs=require('fs'),vm=require('vm'),assert=require('node:assert/strict');
const html=fs.readFileSync(__dirname+'/../public/index.html','utf8');
const script=html.match(/<script>([\s\S]*)<\/script>/)[1];
const nodes=new Map();
const make=()=>({innerHTML:'',textContent:'',style:{setProperty(){}},focus(){},scrollIntoView(){},querySelector(){return make()}});
const context=vm.createContext({console,document:{getElementById(id){if(!nodes.has(id))nodes.set(id,make());return nodes.get(id)},documentElement:make(),addEventListener(){}},localStorage:{getItem(key){assert.equal(key,'chernila-demo-browser-v1');return null},setItem(key){assert.equal(key,'chernila-demo-browser-v1')}},setInterval(){},window:{},confirm:()=>true});
vm.runInContext(script,context);
const run=(s)=>vm.runInContext(s,context);run("switchTab('Проекты')");
assert.equal(run('space().projects.length'),5);
assert.equal(run('db.spaces.map(s=>s.name).join("|")'),'Личное|Студия|Учёба');
assert.equal(run('db.spaces.flatMap(s=>s.projects.map(p=>p.name)).join("|")'),'AtlasCatalog|AtlasInbox|AtlasWeb|Atlas|AtlasDesk|Orbit Basics|Orbit Web|Orbit Lab');
assert.ok(run('db.spaces.every(s=>s.projects.every(p=>p.path.startsWith("~/Demo/")))'));
run("editProject(-1);draft.path='~/Projects/test';toggleTool('codex',true);setCommand('codex','codex resume --last');saveProject({preventDefault(){}})");
assert.equal(run('space().projects.length'),6);
assert.equal(run('space().projects[5].name'),'test');
assert.equal(run('space().projects[5].launchers[0].command'),'codex resume --last');
run("launch(5,'codex')");
assert.ok(nodes.get('modal').innerHTML.includes('codex resume --last'));
run("closeModal();query='test';renderList()");
assert.ok(nodes.get('list').innerHTML.includes('~/Projects/test'));
assert.ok(!nodes.get('list').innerHTML.includes('AtlasCatalog'));
run("editProject(5);deleteProject();switchSpace(2)");
assert.equal(run('space().projects.length'),3);
run('switchSpace(1);switchTab("Проекты");designOpen=true;renderDesign();setSize("button",40);setDesign("layout","separate")');
assert.equal(run('db.settings.button'),40);
assert.ok(nodes.get('list').innerHTML.includes('group separate'));
console.log('Smoke tests passed: initialization, create, launcher mode, command preview, search, delete, space switching, size and layout settings.');
assert.ok(!nodes.get('spaces').innerHTML.includes('<svg'));
assert.ok(nodes.get('tabs').innerHTML.includes('<svg'));
assert.ok(!nodes.get('list').innerHTML.includes('project-symbol'));
run("openSpaceEditor(-1);$('space-name').value='Новая работа';saveSpace({preventDefault(){}},-1)");
assert.equal(run('space().name'),'Новая работа');
assert.equal(run('space().projects.length'),0);
run("openSpaceEditor(active);$('space-name').value='Разработка';saveSpace({preventDefault(){}},active)");
assert.equal(run('space().name'),'Разработка');
run("deleteSpace(active)");
assert.equal(run('db.spaces.length'),3);
console.log('Space creation, rename, deletion and text-only spaces and icon navigation tests passed.');

run('switchSpace(0)');
assert.equal(run('space().projects.length'),0);
for(const k of ['tasks','notes','servers','hours','bills','debts'])assert.equal(run("records('"+k+"').length"),0);
run('switchSpace(1)');
for(const tab of ['Обзор','Задачи','Заметки','Сервера','Часы и счета','Долги']){
 run('switchTab('+JSON.stringify(tab)+')');
 assert.ok(nodes.get('content').innerHTML.includes('section-head'),tab);
 assert.ok(!nodes.get('content').innerHTML.includes('за пределами прототипа'),tab);
}
run("switchTab('Задачи');toggleTask(0)");
assert.equal(run("records('tasks')[0].done"),true);
run("toggleTask(0)");
assert.equal(run("records('tasks')[0].done"),false);
run("editRecord('notes',-1)");
for(const [id,value] of Object.entries({title:'Тестовая заметка',tags:'test',updated:'2026-12-29',body:'text'}))run("$('rec-"+id+"').value="+JSON.stringify(value));
run("saveRecord({preventDefault(){}},'notes',-1)");
assert.equal(run("records('notes').at(-1).title"),'Тестовая заметка');
run("deleteRecord('notes',3);switchSpace(2)");
for(const k of ['tasks','notes','hours','bills','debts'])assert.ok(run("records('"+k+"').length")>0,k);
assert.equal(run("records('servers').length"),0);
run("switchTab('Сервера')");
assert.ok(nodes.get('content').innerHTML.includes('class="editor connection-editor"'));
assert.ok(nodes.get('content').innerHTML.includes('В этом пространстве пока нет записей'));
assert.ok(!nodes.get('content').innerHTML.includes('aria-label="Добавить сервер"'));
run('closeConnectionEditor()');
for(const name of ['сервер','туннель']){
 assert.ok(nodes.get('content').innerHTML.includes('class="section-add" title="Добавить '+name+'" aria-label="Добавить '+name+'"'));
}
console.log('Populated sections, manual server setup, empty state, note CRUD and task toggling passed.');
run("closeModal();switchSpace(1);switchTab('Сервера');editRecord('servers',-1)");
assert.ok(nodes.get('content').innerHTML.includes('class="editor connection-editor"'));
assert.ok(!nodes.get('content').innerHTML.includes('dialog-overlay'));
for(const [id,value] of Object.entries({title:'Workspace SSH',host:'192.0.2.44',user:'tester',role:'Рабочий узел',state:'Работает'}))run("$('rec-"+id+"').value="+JSON.stringify(value));
run("saveRecord({preventDefault(){}},'servers',-1)");
assert.equal(run("records('servers').at(-1).title"),'Workspace SSH');
assert.ok(!nodes.get('content').innerHTML.includes('connection-editor'));
run('serverPreview(records("servers").length-1)');
assert.ok(nodes.get('modal').innerHTML.includes('ssh tester@192.0.2.44'));
run("switchTab('Сервера');editRecord('servers',records('servers').length-1)");
assert.ok(nodes.get('content').innerHTML.includes('value=\"192.0.2.44\"'));
run("closeConnectionEditor();openConnectionEditor('tunnels',-1)");
assert.ok(nodes.get('content').innerHTML.includes('class="editor connection-editor"'));
for(const [id,value] of Object.entries({title:'Workspace tunnel',login:'tester@192.0.2.44',local:'15432',target:'127.0.0.1',remote:'5432'}))run("$('rec-"+id+"').value="+JSON.stringify(value));
run("saveRecord({preventDefault(){}},'tunnels',-1)");
assert.equal(run("records('tunnels').at(-1).local"),15432);
run("switchSpace(2);switchTab('Сервера')");
assert.ok(!nodes.get('content').innerHTML.includes('Workspace SSH'));
assert.ok(!nodes.get('content').innerHTML.includes('Workspace tunnel'));
console.log('Inline server and tunnel editors, editing, saving, and workspace isolation passed.');
run("switchSpace(1);switchTab('Проекты')");
assert.ok(!nodes.get('list').innerHTML.includes('Запустить всё'));
assert.ok(!nodes.get('list').innerHTML.includes('run-all'));
run("switchTab('Задачи')");
assert.ok(nodes.get('content').innerHTML.includes('kanban-column'));
assert.ok(nodes.get('content').innerHTML.includes('Разработка'));
run("moveTask(0,'Разработка',2)");
assert.equal(run("taskState(records('tasks').find(r=>r.title==='Проверить маршрутизацию событий'))"),'Разработка');
run("switchTab('Обзор')");
assert.ok(nodes.get('content').innerHTML.includes('dashboard-canvas'));
assert.ok(nodes.get('content').innerHTML.includes('dashboard-zone'));
assert.ok(nodes.get('content').innerHTML.includes('kanban compact'));
assert.ok(nodes.get('content').innerHTML.includes('markdown'));
const wid=run("widgets().find(w=>w.type==='wishlist').id");
const zid=run("widgets().find(w=>w.type==='zone').id");
run('moveWidget('+JSON.stringify(wid)+','+JSON.stringify(zid)+')');
assert.equal(run('widgets().find(w=>w.id==='+JSON.stringify(wid)+').parent'),zid);
run('toggleZone('+JSON.stringify(zid)+')');
assert.equal(run('widgets().find(w=>w.id==='+JSON.stringify(zid)+').collapsed'),true);
run('moveWidget('+JSON.stringify(wid)+',null)');
assert.equal(run('widgets().find(w=>w.id==='+JSON.stringify(wid)+').parent'),null);
run("switchSpace(0);switchTab('Обзор')");
assert.equal(run('widgets().length'),0);
run('newNoteWidget()');
for(const [id,value] of Object.entries({title:'Markdown test',tags:'test',updated:'2026-12-29',body:'# Test\n\n**bold**\n<script>bad</script>\n'}))run("$('rec-"+id+"').value="+JSON.stringify(value));
run("saveRecord({preventDefault(){}},'notes',-1)");
assert.equal(run('widgets().length'),1);
assert.ok(nodes.get('content').innerHTML.includes('<strong>bold</strong>'));
assert.ok(nodes.get('content').innerHTML.includes('&lt;script&gt;bad&lt;/script&gt;'));
assert.ok(!nodes.get('content').innerHTML.includes('<script>bad'));
assert.ok(run("records('notes')[0].body.endsWith('\\n')"));
run("general('moon');general('stream')");
assert.equal(run('db.modes.quiet'),true);assert.equal(run('db.modes.stream'),true);
assert.ok(nodes.get('general').innerHTML.includes('Режим стримера'));
run("general('bell');readAllNotifications()");
assert.equal(run('notifications().filter(n=>!n.read).length'),0);
run("general('search');globalSearch('AtlasCatalog')");
assert.ok(nodes.get('global-results').innerHTML.includes('AtlasCatalog'));
console.log('Kanban, individual launch buttons, configurable dashboard zones, Markdown raw storage and rendering, and general menu tests passed.');
run("switchSpace(1);switchTab('Задачи');toggleColumns();$('column-name').value='На проверке';newColumn({preventDefault(){}})");
assert.equal(run("boardColumns().find(c=>c[0]==='На проверке')[0]"),'На проверке');
run("moveTask(0,'На проверке');renameColumn(boardColumns().findIndex(c=>c[0]==='На проверке'),'Ревью')");
assert.ok(run("records('tasks').some(t=>taskState(t)==='Ревью')"));
run("deleteColumn(boardColumns().findIndex(c=>c[0]==='Ревью'))");
assert.ok(!run("records('tasks').some(t=>taskState(t)==='Ревью')"));
run("toggleColumns();editRecord('tasks',0);$('rec-title').value='Проверить API';$('rec-project').value='AtlasCatalog';$('rec-description').value='Тест задачи';$('rec-tags').value='#test';$('rec-due').value='2026-12-31T18:00';taskHandoff('codex')");
assert.ok(nodes.get('task-handoff').innerHTML.includes('codex resume'));
assert.ok(nodes.get('task-handoff').innerHTML.includes('Проверить API'));
run("closeModal();switchTab('Заметки');chooseNote(0);noteMode='edit';render();$('note-source').value='# Новый текст';saveNoteBody()");
assert.equal(run("records('notes')[0].body"),'# Новый текст');
assert.ok(nodes.get('content').innerHTML.includes('Новый текст'));
console.log('Custom columns, migration without task loss, task agent handoff, Markdown workspace and source editing passed.');
run("general('star')");
assert.ok(nodes.get('content').innerHTML.includes('wish-gallery'));
assert.ok(nodes.get('content').innerHTML.includes('Ridge Racer 2'));
run("wishFilter='Nintendo';render()");
assert.ok(nodes.get('content').innerHTML.includes('nintendo'));
run("general('bell')");assert.ok(nodes.get('modal').innerHTML.includes('notification-dialog'));
run("closeModal();general('settings');settingsPage='Пространства';render();changeSpaceColor(1,4)");
assert.equal(run('db.spaces[1].color'),'#CE5D97');
run("settingsPage='Поведение';themeMode('light')");assert.equal(run('db.settings.theme'),'dark');
run("general('system')");assert.ok(nodes.get('content').innerHTML.includes('system-grid'));
run("switchSpace(1);switchTab('Сервера');tunnelPreview(0)");assert.ok(nodes.get('modal').innerHTML.includes('15432'));
run("closeModal();switchTab('Часы и счета');$('timer-title').value='Тест';$('timer-client').value='0';startTimer();space().timer.start-=3600000;stopTimer()");
assert.equal(run("records('hours').at(-1).hours"),1);
run("createInvoice(records('hours').length-1)");assert.equal(run("records('bills').at(-1).amount"),2000);
run("switchTab('Долги');debtPayment(0,false);$('debt-pay').value='1000';saveDebtPayment({preventDefault(){}},0,false)");
assert.equal(run("records('debts')[0].amount"),11000);
console.log('Wishlist gallery, notifications, settings, system screen, tunnels, timer, invoices and partial repayment tests passed.');
run("switchSpace(1);switchTab('Задачи')");
assert.ok(nodes.get('content').innerHTML.includes('class="kanban-check"'));
assert.ok(nodes.get('content').innerHTML.includes('aria-pressed="false"'));
assert.ok(nodes.get('content').innerHTML.includes('aria-pressed="true"'));
assert.match(html,/\.kanban-card-head \.kanban-check\{[^}]*min-height:15px;[^}]*max-height:15px/);
console.log('Kanban checkbox semantics and fixed-size style checks passed.');
run("switchSpace(1);switchTab('Долги')");
for(const label of ['Занять ещё','Дать ещё','Погасить часть','Вернули часть','Редактировать','Удалить'])assert.ok(nodes.get('content').innerHTML.includes(label),label);
run("debtPayment(1,true);$('debt-pay').value='500.25';$('debt-note').value='Дополнительная сумма';previewDebtPayment(1,true)");
assert.ok(nodes.get('debt-next').textContent.includes('2'));
run("saveDebtPayment({preventDefault(){}},1,true)");
assert.equal(run("records('debts')[1].amount"),2000.25);
assert.equal(run("records('debts')[1].history.at(-1).note"),'Дополнительная сумма');
run("debtPayment(1,false);$('debt-pay').value='2001';saveDebtPayment({preventDefault(){}},1,false)");
assert.equal(run("records('debts')[1].amount"),2000.25);
assert.ok(nodes.get('debt-error').textContent);
run("fillDebtPayment(1);saveDebtPayment({preventDefault(){}},1,false)");
assert.equal(run("records('debts')[1].amount"),0);
assert.equal(run("records('debts')[1].state"),'Закрыт');
run("debtPayment(1,true);$('debt-pay').value='99.01';saveDebtPayment({preventDefault(){}},1,true)");
assert.equal(run("records('debts')[1].state"),'Открыт');
assert.equal(run("records('debts')[1].amount"),99.01);
run("editRecord('debts',1);$('rec-title').value='Обновлённый долг';$('rec-direction').value='Я должен';$('rec-amount').value='120.02';$('rec-due').value='2027-01-30';saveRecord({preventDefault(){}},'debts',1)");
assert.equal(run("records('debts')[1].title"),'Обновлённый долг');
assert.equal(run("records('debts')[1].history.at(-1).kind"),'edit');
assert.equal(run("records('debts')[1].amount"),120.02);
run("debtHistory(1)");assert.ok(nodes.get('modal').innerHTML.includes('Дополнительная сумма'));
assert.equal(run("normalizeDebtHistory(records('debts')[1].history).at(-1).balance"),120.02);
run("deleteRecord('debts',1)");assert.equal(run("records('debts').length"),1);
console.log('Debt actions, exact cents, history, overpayment prevention, reopening, editing, confirmed deletion and history normalization passed.');
run("switchSpace(1);switchTab('Долги')");
const grouped=nodes.get('content').innerHTML;
assert.ok(grouped.includes('data-direction="Я должен"'));
assert.ok(grouped.includes('data-direction="Мне должны"'));
assert.ok(grouped.indexOf('data-direction="Я должен"')<grouped.indexOf('data-direction="Мне должны"'));
assert.ok(!grouped.includes('record-head grid-debts'));
assert.ok(grouped.includes('Нет записей.'));
assert.ok(grouped.includes('debtPayment(0,true)'));
console.log('Separated debt groups, empty state and stable action indices passed.');

run("switchSpace(1);switchTab('Сервера')");
const tables=nodes.get('content').innerHTML;
assert.equal(tables.match(/class="record-list data-table"/g).length,2);
assert.equal(tables.match(/>Адрес SSH</g).length,2);
assert.ok(tables.indexOf('Адрес SSH')<tables.indexOf('Назначение'));
assert.ok(tables.lastIndexOf('Адрес SSH')<tables.indexOf('Проброс'));
for(const [tab,count] of Object.entries({'Задачи':1,'Заметки':1,'Проекты':1,'Сервера':2,'Часы и счета':3,'Долги':1})){
 run('switchTab('+JSON.stringify(tab)+')');
 assert.equal(nodes.get('content').innerHTML.match(/class="section-add"/g)?.length,count,tab);
}
for(const [tab,k] of [['Задачи','tasks'],['Заметки','notes'],['Долги','debts'],['Часы и счета','clients'],['Часы и счета','hours'],['Часы и счета','bills'],['Вишлист','wishlist']]){
 run('closeModal();switchTab('+JSON.stringify(tab)+')');
 run(k==='wishlist'?'editWish(-1)':"editRecord('"+k+"',-1)");
 assert.match(nodes.get('record-editor').innerHTML,/form class="editor"/,tab);
 assert.equal(nodes.get('modal').innerHTML,'');
 run('cancelRecordEditor()');
 assert.equal(nodes.get('record-editor').innerHTML,'');
}
run("openSearchResult(1,'projects',0)");
assert.equal(run('tab'),'Проекты');
assert.ok(nodes.get('editor').innerHTML.includes('project-path'));
console.log('Shared inline editor, cancellation and project search passed.');

run("db=clone(defaults);active=1;tab='Задачи';initDesk()")
assert.equal(run("new Set(queryDesk('сегодня #работа открытые').map(x=>x.si)).size"),2)
assert.equal(run("queryDesk('сегодня тип:созвон #работа').length"),1)
run(`
const hit=queryDesk('сегодня тип:созвон #работа')[0], task=hit.r,owner=hit.s,origin=task.columnId
owner.defaults.space='#общее';owner.defaults.tasks='#день';projectOf(owner,task).defaults='#заказ'
task.exclude='#день'
`)
assert.equal(run("queryDesk('#общее #работа #созвон #заказ -#день').length"),1)
run("db.views.push({name:'План',q:'сегодня #работа'});renameTag('работа','Дела');ensureDesk()")
assert.equal(run("queryDesk(db.views[0].q).length"),2)
run("toggleTask(hit.i,hit.si)")
assert.ok(run("task.done && task.columnId===origin && queryDesk('открытые сегодня #дела').length===1"))
run("finish(owner,task);columnOf(owner,task).target=owner.columns[0][2].id;columnOf(owner,task).reopen=true;finish(owner,task)")
assert.ok(run("task.columnId!==origin && task.done"))
run("finish(owner,task)")
assert.ok(run("task.columnId===origin && !task.done"))
run("switchSpace(0);switchTab('Календарь');agendaEdit(-1,0,1)")
for(const [id,value] of Object.entries({'ag-kind':'Напоминание','ag-date':run('localDay()'),'ag-time':'','ag-project':'','ag-column':'','ag-space':'0','ag-exclude':'','rec-title':'Купить бумагу','rec-description':'','rec-tags':'#дом','rec-priority':'Обычный'}))run('$('+JSON.stringify(id)+').value='+JSON.stringify(value))
run("$('ag-done').checked=false;saveAgenda({preventDefault(){}},0,-1)")
assert.ok(run("queryDesk('сегодня тип:напоминание #дом').length===1 && !kanbanBoard().includes('Купить бумагу')"))
run("switchTab('Задачи');$('column-name').value='Свободная';newColumn({preventDefault(){}});deleteColumn(0);ensureDesk()")
assert.equal(run("boardColumns().length"),0)
run("space().columns=clone(defaultTaskColumns);records('tasks').push({title:'Старая',done:'Готово'});ensureDesk();ensureDesk()")
assert.ok(run("records('tasks').at(-1).done===true && taskState(records('tasks').at(-1))==='Готово'"))
console.log('Global tags, inherited exclusions, saved filters, per-column rules, reminders, empty boards and migration passed.')

assert.doesNotMatch(html,/экспорт|импорт JSON|exportConfig|downloadMarkdown|exportContext/iu)
run("general('settings');settingsPage='Данные и Git';render()")
assert.match(nodes.get('content').innerHTML,/Подключение репозитория/)
run("$('git-repo').value='git@example.test:demo/private.git';savePreference({preventDefault(){}},'remote')")
assert.match(nodes.get('content').innerHTML,/Получить/)
assert.doesNotMatch(nodes.get('content').innerHTML,/Подключение репозитория/)
run("$('git-name').value='<test>';$('git-email').value='example@example.test';savePreference({preventDefault(){}},'author')")
assert.match(nodes.get('content').innerHTML,/&lt;test&gt;/)
run("$('git-repo').value='';savePreference({preventDefault(){}},'remote')")
assert.match(nodes.get('content').innerHTML,/Только на этом компьютере/)
console.log('Storage settings and escaped author fields passed.')
run("switchSpace(0);switchTab('Обзор')")
assert.match(nodes.get('global-push').innerHTML,/commit &amp; push · 53/)
run("switchSpace(1);switchTab('Календарь');previewPush()")
assert.match(nodes.get('modal').innerHTML,/Все пространства/)
run("openGitSettings()")
assert.equal(run('settingsPage'),'Данные и Git')
assert.match(nodes.get('content').innerHTML,/Изменённые файлы <b>53/)
run("switchSpace(1);switchTab('Проекты');query='feature/messages';renderList()")
assert.match(nodes.get('list').innerHTML,/AtlasInbox/)
assert.doesNotMatch(nodes.get('list').innerHTML,/AtlasCatalog/)
assert.equal(run("branchLabel({path:'/absent'})"),'')
assert.equal(run("JSON.stringify(db).includes('feature/messages')"),false)
assert.doesNotMatch(html,/list="tag-options"/)
run("db.registry=['rust','rustlang','работа','frontend','backend','api','server','ssh'].map(name=>({name}))")
assert.equal(run("tagMatches('',0,false).names.length"),6)
assert.equal(run("tagMatches('#rust #ru',9,false).names.join()"),'rustlang')
assert.equal(run("tagMatches('сегодня -#раб',13,true).prefix"),'-#')
assert.equal(run("tagMatches('сегодня',7,true)"),null)
