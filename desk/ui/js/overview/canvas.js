'use strict';
// Холст: стикеры, карточки, сборка
const PIN_COLOR = {server: '#4385be', servers: '#4385be', tunnel: '#8b7ec8', tunnels: '#8b7ec8', project: '#879a39', projects: '#879a39',
  client: '#d0a215', system: '#3aa99f', controls: '#ce5d97'};
const STICKER = ['#d0a215', '#879a39', '#4385be', '#ce5d97'];
function stickerBody(sticker) {
  const space = data.space;
  const area = h('textarea', {value: sticker.text, spellcheck: false, placeholder: 'введите текст'});
  let timer = null;
  const save = () => {
    clearTimeout(timer);
    call('update_sticker', {space, sticker: sticker.id, text: sticker.text}).then(refreshGit).catch(fail);
  };
  area.oninput = () => { sticker.text = area.value; clearTimeout(timer); timer = setTimeout(save, 500); };
  area.onchange = save;
  const src = noteBase() + 'img/' + sticker.image;
  const zoom = () => modal(h('img', {src}), h('div.row', null, h('button', {onclick: closeModal}, 'закрыть')))
    .classList.add('wide');
  return h('div.sticker', null, sticker.image ? h('img', {src, title: 'открыть крупно', onclick: zoom}) : null, area);
}
async function addSticker(image) {
  await act('add_sticker', inSpace(image ? {image} : {}));
}
function wishSmall() {
  const wanted = data.wishes.filter(w => w.state === 'want');
  return h('div', null, wanted.slice(0, 8).map(w => h('div', null, w.title,
    w.price ? h('span.muted', null, '  ' + money(w.price, w.currency)) : null)),
    wanted.length ? h('p', null, h('b', null, moneyTotals(wanted)))
      : h('p.muted', null, 'пусто'));
}
function canvas() {
  const space = data.space;
  const area = h('div', {id: 'canvas'});
  const hidden = [];
  let z = 1;
  // что лежит в свёрнутых зонах, не рисуется
  const folded = new Set(data.zones.flatMap(zone => zone.folded ? zone.members || [] : []));
  for (const card of cards()) {
    if (folded.has(card.id)) continue;
    const saved = data.canvas[card.id];
    if (saved === null) { hidden.push(card); continue; }
    const [x, y, w, height] = saved || card.box;
    const head = h('div.head', null, h('span', null, card.title),
      card.sticker ? h('button', {title: 'другой цвет', onclick: () => act('update_sticker',
        {space, sticker: card.sticker.id, color: card.sticker.color + 1})}, '◐') : null,
      card.open ? h('button', {title: 'открыть', onclick: card.open}, '↗') : null,
      h('button', {title: 'скрыть с холста (вернуть: «скрытые»)',
        onclick: () => act('place', {space, card: card.id, box: null})}, '−'),
      card.remove ? h('button', {title: card.pin ? 'закрыть карточку' : 'удалить', onclick: card.remove}, '×') : null);
    const grip = h('div.grip');
    const node = h('div.card', {'data-card': card.id}, head, h('div.body', null, card.body()), grip);
    Object.assign(node.style, {left: x + 'px', top: y + 'px', width: w + 'px', height: height + 'px', borderTopColor: card.color});
    const box = () => [node.offsetLeft, node.offsetTop, node.offsetWidth, node.offsetHeight];
    const save = () => {
      data.canvas[card.id] = box();
      call('place', {space, card: card.id, box: box()}).then(refreshGit).catch(fail);
    };
    node.addEventListener('pointerdown', () => { node.style.zIndex = ++z; });
    head.onpointerdown = event => {
      const left = node.offsetLeft, top = node.offsetTop, others = othersOf(area, node);
      drag(head, event, (dx, dy) => {
        // нахлёст на другую карточку запрещён: идём до соседа, дальше только вдоль свободной оси
        const ok = ([x, y]) => !others.some(o => near([x, y, node.offsetWidth, node.offsetHeight], o));
        const [fx, fy] = slide(ok, [node.offsetLeft, node.offsetTop], [Math.max(0, left + dx), Math.max(0, top + dy)]);
        node.style.left = fx + 'px';
        node.style.top = fy + 'px';
        markZone(area, node);
      }, moved => { markZone(area, null); if (moved) save(); });
    };
    grip.onpointerdown = event => {
      const width = node.offsetWidth, tall = node.offsetHeight, others = othersOf(area, node);
      drag(grip, event, (dx, dy) => {
        const ok = ([w2, h2]) => !others.some(o => near([node.offsetLeft, node.offsetTop, w2, h2], o));
        const [fw, fh] = slide(ok, [node.offsetWidth, node.offsetHeight], [Math.max(180, width + dx), Math.max(100, tall + dy)]);
        node.style.width = fw + 'px';
        node.style.height = fh + 'px';
      }, moved => moved && save());
    };
    area.append(node);
  }
  for (const zone of data.zones) area.prepend(zoneNode(zone));
  const tools = h('div.tools', null,
    h('button', {type: 'button', onclick: newNote}, '+ заметка'),
    h('button', {type: 'button', onclick: () => addSticker(null)}, '+ стикер'),
    h('button', {type: 'button', onclick: () => pinPicker().catch(fail)}, '+ карточка'),
    h('button', {type: 'button', onclick: () => addZone(area)}, '+ зона'),
    h('button', {type: 'button', onclick: () => arrange(area).catch(fail)}, '⊞ выровнять'),
    hidden.length ? h('button', {type: 'button', onclick: () => modal(h('label', null, 'убранные с холста'),
      hidden.map(card => h('button', {type: 'button', onclick: () => {
        closeModal();
        act('place', {space, card: card.id, box: card.box});
      }}, card.title)))}, `скрытые · ${hidden.length}`) : null);
  // обрезанный текст затухает снизу, а не рубится посреди строки
  requestAnimationFrame(() => countZones(area));
  requestAnimationFrame(() => area.querySelectorAll('.card > .body').forEach(body =>
    body.classList.toggle('more', body.scrollHeight > body.clientHeight + 4)));
  // кнопки живут в строке записи: низ холста совпадает с низом боковой панели
  $('#quick .tools')?.remove();
  $('#quick').append(tools);
  return area;
}
// карточки раскладываются заново, зоны с содержимым встают под ними
