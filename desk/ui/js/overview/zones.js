'use strict';
// Зоны на холсте
async function addZone(area) {
  const bottom = Math.max(0, ...[...area.children].map(n => n.offsetTop + n.offsetHeight));
  await act('add_zone', inSpace({title: 'зона', box: [20, bottom + 20, 520, 320]}));
  const canvasNode = $('#canvas');
  if (canvasNode) canvasNode.scrollTop = canvasNode.scrollHeight;
}
// зона под перетаскиваемой карточкой подсвечивается: так видно, что карточка в неё попадёт
function markZone(area, card) {
  for (const zone of area.querySelectorAll(':scope > .zone:not(.folded)')) {
    const x = card ? card.offsetLeft + card.offsetWidth / 2 : -1, y = card ? card.offsetTop + card.offsetHeight / 2 : -1;
    zone.classList.toggle('target', x > zone.offsetLeft && x < zone.offsetLeft + zone.offsetWidth
      && y > zone.offsetTop && y < zone.offsetTop + zone.offsetHeight);
  }
}
function countZones(area) {
  for (const zone of area.querySelectorAll(':scope > .zone:not(.folded)')) {
    const chip = zone.querySelector('.chip');
    if (chip) { chip.textContent = String(inside(zone).length); chip.hidden = false; }
  }
}
// карточки, чья середина внутри зоны, — её содержимое
function inside(node) {
  return [...node.parentElement.querySelectorAll(':scope > .card')].filter(card => {
    const x = card.offsetLeft + card.offsetWidth / 2, y = card.offsetTop + card.offsetHeight / 2;
    return x > node.offsetLeft && x < node.offsetLeft + node.offsetWidth && y > node.offsetTop && y < node.offsetTop + node.offsetHeight;
  });
}
const boxOf = n => [n.offsetLeft, n.offsetTop, n.offsetWidth, n.offsetHeight];
// зона — папка на холсте: таскается вместе с содержимым и сворачивается в полоску
function zoneNode(zone) {
  const space = data.space;
  const [x, y, w, height] = zone.box;
  const title = h('input', {value: [zone.title, tagText(zone.tags)].join(' '), spellcheck: false, placeholder: 'название зоны #тег'});
  const fit = () => { title.style.width = Math.max(6, title.value.length + 1) + 'ch'; };
  fit();
  title.oninput = fit;
  title.onchange = () => act('update_zone', {space, zone: zone.id, title: title.value});
  const count = h('span.chip', {title: 'карточек в зоне'}, String((zone.members || []).length));
  const fold = h('button', {title: zone.folded ? 'развернуть' : 'свернуть', onclick: () => act('update_zone',
    {space, zone: zone.id, folded: !zone.folded, members: zone.folded ? [] : inside(node).map(c => c.dataset.card)})},
    zone.folded ? '▸' : '▾');
  const head = h('div.head', {title: 'потяните за эту строку, чтобы переместить зону вместе с карточками'}, h('span.handle', null, '⠿'), fold, title, count,
    h('button.drop-zone', {title: 'удалить зону (карточки останутся)', onclick: () => act('delete_zone', {space, zone: zone.id})}, '×'));
  const grip = zone.folded ? null : h('div.grip');
  const node = h('div.zone' + (zone.folded ? '.folded' : ''), {'data-zone': zone.id}, head, grip);
  Object.assign(node.style, {left: x + 'px', top: y + 'px', width: zone.folded ? '' : w + 'px', height: zone.folded ? '' : height + 'px'});
  const save = () => {
    // у свёрнутой запоминается место, а высота остаётся прежней
    zone.box = zone.folded ? [node.offsetLeft, node.offsetTop, zone.box[2], zone.box[3]] : boxOf(node);
    return call('update_zone', {space, zone: zone.id, box: zone.box});
  };
  head.onpointerdown = event => {
    if (event.target === title && document.activeElement === title) return;
    const left = node.offsetLeft, top = node.offsetTop;
    const carried = zone.folded ? [] : inside(node).map(card => [card, card.offsetLeft, card.offsetTop]);
    drag(head, event, (dx, dy) => {
      // общий сдвиг ограничен, чтобы у края холста карточки не разъезжались с зоной
      const mx = Math.max(dx, -Math.min(left, ...carried.map(c => c[1])));
      const my = Math.max(dy, -Math.min(top, ...carried.map(c => c[2])));
      node.style.left = left + mx + 'px';
      node.style.top = top + my + 'px';
      for (const [card, cx, cy] of carried) Object.assign(card.style, {left: cx + mx + 'px', top: cy + my + 'px'});
    }, async moved => {
      if (!moved) return;
      const mx = node.offsetLeft - left, my = node.offsetTop - top;
      try {
        await save();
        for (const [card] of carried) await call('place', {space, card: card.dataset.card, box: boxOf(card)});
        // спрятанное внутри переезжает вместе со свёрнутой зоной
        if (zone.folded) for (const id of zone.members || []) {
          const at = data.canvas[id] || cards().find(c => c.id === id)?.box;
          if (at) await call('place', {space, card: id, box: [at[0] + mx, at[1] + my, at[2], at[3]]});
        }
        await load();
      } catch (error) { fail(error); }
    });
  };
  if (grip) grip.onpointerdown = event => {
    const width = node.offsetWidth, tall = node.offsetHeight;
    drag(grip, event, (dx, dy) => {
      node.style.width = Math.max(200, width + dx) + 'px';
      node.style.height = Math.max(120, tall + dy) + 'px';
    }, moved => moved && save().then(refreshGit).catch(fail));
  };
  return node;
}
