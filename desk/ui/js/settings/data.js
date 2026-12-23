'use strict';
// Настройки: данные и git, синхронизация
function dataSettings() {
  const url = h('input', {value: gitState.remote, placeholder: 'git@github.com:логин/закрытый-репозиторий.git'});
  const save = async () => {
    try {
      await call('set_remote', {url: url.value});
      toast('Адрес сохранён');
      url.blur();
      refreshGit();
    } catch (error) { fail(error); }
  };
  url.onkeydown = e => { if (e.key === 'Enter') save(); };
  const changes = changeList(gitState.changes);
  const folder = h('input', {value: gitState.folder || '', spellcheck: false});
  const move = () => modal(h('p', null, `Перейти на папку ${folder.value}?`),
    h('p.muted', null, 'В пустую папку данные скопируются, старая останется. Стол перезапустится.'),
    h('div.row', null, h('button', {onclick: closeModal}, 'отмена'), h('button.main', {onclick: async () => {
      closeModal();
      try { await flush(); await call('set_folder', {path: folder.value}); toast('Перезапуск…'); }
      catch (error) { fail(error); }
    }}, 'перейти')));
  const author = gitState.author || {name: '', email: ''};
  const who = h('input', {value: author.name, placeholder: 'имя для коммитов'});
  const mail = h('input', {value: author.email, placeholder: 'почта для коммитов'});
  return h('div.scroll', null, h('div.two', null,
    h('div.block.sync', null,
      h('h4', null, 'копия данных в закрытом репозитории'),
      gitState.remote ? h('p.on-state', null, '● репозиторий подключён')
        : [h('p.wait-state', null, '● данные хранятся только на этом компьютере'),
          h('ol', null,
            h('li', null, 'создайте на GitHub пустой репозиторий, обязательно Private ',
              h('button.soft', {onclick: () => act('open', {url: 'https://github.com/new'})}, 'открыть github.com/new')),
            h('li', null, 'скопируйте его SSH-адрес и вставьте ниже'),
            h('li', null, 'нажмите «commit & push»'))],
      h('div.row', null, url, h('button.main', {onclick: save}, 'сохранить адрес')),
      h('p.muted', null, 'Открытый репозиторий стол не примет. Паролей он не хранит, но всё из заметок уйдёт туда.'),
      h('div.row', null, h('button.main', {onclick: push}, '⇡ commit & push'),
        gitState.remote ? h('button.soft', {onclick: pull}, '⇣ забрать') : null),
      h('h4', null, changes.length || gitState.ahead ? 'ждёт отправки' : 'всё сохранено'),
      h('div.row', null, changes, gitState.ahead ? h('span.muted', null, `коммитов: ${gitState.ahead}`) : null)),
    h('div', null,
      h('div.block.data', null, h('h4', null, 'папка с данными'),
        h('div.row', null, folder,
          h('button.soft', {onclick: async () => {
            try {
              const path = await call('choose_folder');
              if (path) { folder.value = path; move(); }
            } catch (error) { fail(error); }
          }}, 'выбрать…'),
          h('button.soft', {onclick: move}, 'перейти')),
        h('h4', null, 'кем подписаны коммиты'),
        h('div.row', null, who, mail, h('button.soft', {onclick: async () => {
          try {
            await call('set_author', {name: who.value, email: mail.value});
            toast('Подпись сохранена');
            document.activeElement.blur();
            refreshGit();
          } catch (error) { fail(error); }
        }}, 'сохранить'))))));
}
let syncing = false;
async function sync(method) {
  if (syncing) return;
  syncing = true;
  toast(method === 'push' ? 'Отправка…' : 'Загрузка…');
  try {
    await flush();
    const text = await call(method);
    toast(text);
    await load();
  } catch (error) { fail(error); refreshGit(); }
  syncing = false;
}
const push = () => sync('push');
const pull = () => sync('pull');
