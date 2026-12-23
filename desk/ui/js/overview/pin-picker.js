'use strict';
// Выбор закрепляемой карточки
const PIN_ICON = {server: '▣', tunnel: '⇄', project: '▸', client: '◷', servers: '▣', tunnels: '⇄', projects: '▸', system: '▤', controls: '◐'};
async function pinPicker() {
  const space = data.space, have = new Set(data.pins.map(p => p.kind + '\n' + p.ref));
  const groups = await desk.pinChoices();
  const find = h('input', {placeholder: 'найти: сервер, туннель, проект…', spellcheck: false});
  const tiles = [];
  const sections = groups.map(([name, items]) => {
    const nodes = items.map(item => {
      const taken = have.has(item.kind + '\n' + item.ref);
      const tile = h('button.tile', {disabled: taken, onclick: async () => {
        closeModal();
        await act('add_pin', {space, kind: item.kind, ref: item.ref, title: item.title});
      }}, h('span.icon', null, PIN_ICON[item.kind]),
        h('span.text', null, h('b', null, item.title), h('span.muted', null, taken ? 'уже на холсте' : item.note || '')));
      tiles.push([tile, (item.title + ' ' + (item.note || '') + ' ' + name).toLowerCase()]);
      return tile;
    });
    return h('section', null, h('h4', null, name), h('div.tiles', null, nodes));
  });
  find.oninput = () => {
    const words = find.value.trim().toLowerCase();
    for (const [tile, text] of tiles) tile.hidden = !!words && !text.includes(words);
    sections.forEach(node => { node.hidden = ![...node.querySelectorAll('.tile')].some(t => !t.hidden); });
  };
  const box = modal(h('div.row.picker-head', null, h('h3', null, 'Добавить на холст'),
      h('button.soft', {title: 'закрыть · Esc', onclick: closeModal}, '×')),
    find, h('div.picker', null, sections.length ? sections : h('p.muted', null, 'Нет данных.')));
  box.classList.add('picking');
  find.focus();
}
// новая зона встаёт на свободное место ниже всего, что уже лежит на холсте
