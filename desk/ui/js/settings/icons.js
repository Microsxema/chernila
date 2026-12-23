'use strict';
// Настройки: значки в панели
function iconSettings() {
  const reload = () => call('tray_icons').then(found => { barIcons = found; if (page === 'settings' && section === 'icons') renderPage(); }).catch(fail);
  if (!barIcons) { reload(); return h('p.muted', null, 'Чтение…'); }
  const lib = h('datalist', {id: 'icon-library'}, barIcons.library.map(file => h('option', {value: file})));
  const apply = async (id, value) => {
    try { await call('tray_icon_set', {id, icon: value}); toast('Значок заменён'); reload(); }
    catch (error) { fail(error); }
  };
  const line = item => {
    const field = h('input', {value: item.icon, placeholder: 'файл .png/.svg или имя иконки из темы', spellcheck: false});
    field.setAttribute('list', 'icon-library');
    field.onkeydown = e => { if (e.key === 'Enter') apply(item.id, field.value); };
    return h('div.line', {'data-icon': item.id},
      h('div.row', null, h('b.grow', null, item.title), h('span.muted', null, item.id + (item.running ? '' : ' · не запущено'))),
      h('span.muted', null, item.icon ? 'своя иконка' : `родная иконка${item.native ? ': ' + item.native : ''}`),
      h('div.row', null, field, h('button.main', {onclick: () => apply(item.id, field.value)}, 'применить'),
        item.icon ? h('button.soft', {onclick: () => call('tray_icon_reset', {id: item.id}).then(() => { toast('Родная иконка вернулась'); return reload(); }).catch(fail)}, 'сбросить') : null));
  };
  const newId = h('input', {placeholder: 'код приложения: Happ', spellcheck: false});
  const newIcon = h('input', {placeholder: 'файл или имя иконки', spellcheck: false});
  newIcon.setAttribute('list', 'icon-library');
  const addOne = async () => {
    await apply(newId.value.trim(), newIcon.value);
    newId.value = newIcon.value = '';
  };
  newIcon.onkeydown = e => { if (e.key === 'Enter') addOne(); };
  return h('div.scroll', null, h('div.block.narrow', null, h('h4', null, 'значки в панели'),
    barIcons.included ? null : h('p.wait-state', null, '● waybar пока не читает файл замен: добавьте "include": ["' + barIcons.file + '"] в config.jsonc'),
    h('p.muted', null, 'Здесь можно заменить иконку любого приложения из трея. Правки применяются сразу, файл: ' + barIcons.file),
    lib, barIcons.items.map(line),
    barIcons.items.length ? null : h('p.muted', null, 'В трее пока ничего нет.'),
    h('h4', null, 'приложение, которого сейчас нет в трее'),
    h('div.row', null, newId, newIcon, h('button.soft', {onclick: addOne}, 'добавить'))));
}
// теги: где что встречается, переименование и слияние (по всем разделам сразу)
