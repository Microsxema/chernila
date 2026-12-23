'use strict';
// Проекты
// --- проекты
let onlySpace = false;
const editingTags = new Set();   // проекты, у которых сейчас правятся теги
const saveTags = p => async () => {
  const done = await run('project_tags', {path: p.path, tags: draft['pt' + p.path] || ''});
  if (done) { editingTags.delete(p.path); clear('pt' + p.path); desk.renderPage(); }
};
const APP = {webstorm: 'WebStorm', goland: 'GoLand', claude: 'claude', 'claude-resume': 'claude resume',
  codex: 'codex', 'codex-resume': 'codex resume', terminal: 'терминал', files: 'файлы'};

function projectsView(data) {
  const spaces = desk.data.spaces;
  const shown = data.items.filter(p => !onlySpace || p.space === desk.data.space);
  const add = async () => {
    const done = await run('project_add', {path: draft.path || '', name: draft.pname || '', space: desk.data.space});
    if (done) { clear('path', 'pname'); desk.renderPage(); }
  };
  return h('div', null,
    h('div.block', null,
      h('div.form', null, input('path', 'папка: ~/work/project', add), input('pname', 'название #клиент', add),
        button('выбрать папку…', async () => {
          try {
            const path = await call('choose_folder');
            if (path) { draft.path = path; document.activeElement?.blur(); desk.renderPage(); }
          } catch (error) { fail(error); }
        }, 'soft'),
        button('добавить', add, 'main')),
      h('div.row', null,
        button('все проекты', () => { onlySpace = false; desk.renderPage(); }, onlySpace ? '' : 'main'),
        button('только этого пространства', () => { onlySpace = true; desk.renderPage(); }, onlySpace ? 'main' : ''))),
    h('h4', null, `проектов: ${shown.length}`),
    h('div.two', null, shown.map(p => {
      const where = h('select', null, h('option', {value: ''}, 'без пространства'),
        spaces.map(s => h('option', {value: s.id}, s.name)));
      where.value = p.space || '';
      where.onchange = () => { where.blur(); run('project_space', {path: p.path, space: where.value}); };
      return h('div.line.project', {'data-path': p.path},
        h('div.row', null, h('b', null, p.name), ...tagChips(p.tags),
          h('span.grow.muted', null, p.short), where,
          button('теги', () => {
            if (editingTags.has(p.path)) { editingTags.delete(p.path); clear('pt' + p.path); }
            else { editingTags.add(p.path); draft['pt' + p.path] = tagText(p.tags); }
            desk.renderPage();
          }, editingTags.has(p.path) ? 'on' : 'soft'),
          sure('×', 'убрать?', () => run('project_remove', {path: p.path}))),
        editingTags.has(p.path) ? h('div.form', null, tagInput('pt' + p.path, saveTags(p)),
          button('сохранить', saveTags(p), 'main')) : null,
        p.exists ? h('div.row', null, data.apps.map(a => button(APP[a],
          () => run('project_open', {path: p.path, what: a}, 'Открываю ' + APP[a]), a === 'webstorm' ? 'main' : '')))
          : h('span.error-state', null, 'папки больше нет'));
    })),
    shown.length ? null : h('p.muted', null, 'Проектов нет: укажите папку сверху или выберите её.'));
}
