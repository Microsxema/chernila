'use strict';
// Настройки: пространства
function spacesSettings() {
  if (!prefs) call('settings').then(found => { prefs = found; if (page === 'settings') renderPage(); }).catch(fail);
  return h('div.scroll', null, h('div.block.narrow', null, h('h4', null, 'пространства'),
    data.spaces.map(space => {
      const name = h('input', {value: space.name});
      const save = () => act('rename_space', {space: space.id, name: name.value});
      name.onkeydown = e => { if (e.key === 'Enter') { name.blur(); save(); } };
      return h('div.line', {'data-space': space.id},
        h('div.row', null, name, h('button.soft', {onclick: save}, 'переименовать'),
          h('span.muted', null, `открытых задач: ${space.open}`)),
        h('div.row', null, (prefs?.colors || []).map(color => {
          const dot = h('button.swatch' + (color === space.color ? '.on' : ''), {title: color,
            onclick: () => act('color_space', {space: space.id, color})});
          dot.style.background = color;
          return dot;
        })));
    }),
    h('div.row', null, h('button.soft', {'data-act': 'new-space'}, '+ пространство'))));
}
