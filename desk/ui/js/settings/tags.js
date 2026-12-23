'use strict';
// Настройки: теги
function tagSettings() {
  if (!index.length) { collect().catch(fail); return h('p.muted', null, 'Чтение…'); }
  const names = Object.keys(tagPool).sort((a, b) => tagPool[b] - tagPool[a] || a.localeCompare(b));
  const kindsByTag = {};   // тег -> {раздел: сколько}
  for (const item of index) for (const t of item.tags || []) {
    kindsByTag[t] = kindsByTag[t] || {};
    kindsByTag[t][item.kind] = (kindsByTag[t][item.kind] || 0) + 1;
  }
  const rename = async (tag, to) => {
    to = to.trim().replace(/^#/, '');
    if (!to || to === tag) return;
    try {
      await call('tag_rename', {old: tag, new: to});
      await call('tag_rename_system', {old: tag, new: to});
      toast(`#${tag} → #${to}`);
      index = [];
      await load();
    } catch (error) { fail(error); }
  };
  const line = tag => {
    const kinds = kindsByTag[tag] || {};
    const field = h('input', {value: tag, spellcheck: false});
    field.onkeydown = e => { if (e.key === 'Enter') rename(tag, field.value); };
    return h('div.line', {'data-tag': tag},
      h('div.row', null, ...tagChips([tag]), h('span.muted.grow', null, Object.entries(kinds).map(([k, n]) => `${k}: ${n}`).join(' · ')),
        field, h('button.soft', {onclick: () => rename(tag, field.value)}, 'переименовать')));
  };
  return h('div.scroll', null, h('div.block.narrow', null, h('h4', null, `теги · ${names.length}`),
    h('p.muted', null, 'Тег связывает объекты из разных разделов. Нажмите на него, чтобы увидеть всё помеченное. Если новое имя уже есть, теги объединятся.'),
    names.map(line), names.length ? null : h('p.muted', null, 'Тегов пока нет: добавьте #тег к задаче, заметке, желанию, долгу, серверу или проекту.')));
}
