'use strict';
// Раскладка карточек холста: исходные места, разведение, зоны
// --- холст
// раскладка по умолчанию — под размер экрана: дела и заметки слева, остальное колонками справа
const PIN_HEIGHT = {server: 170, tunnel: 150, project: 150, client: 190, servers: 300, tunnels: 260, projects: 320, system: 320, controls: 360};
function layout(list) {
  const page = $('#page');
  const width = Math.max(720, page.clientWidth || 1540), height = Math.max(500, (page.clientHeight || 960) - TOOLS);
  const gap = 16, side = 300;
  const wanted = data.wishes.filter(w => w.state === 'want').length;
  const rightHand = list.filter(c => c.id === 'wish' || c.sticker || c.pin).map(c => ({c, h: c.sticker
    ? (c.sticker.image ? 260 : 180) : c.pin ? PIN_HEIGHT[c.pin.kind] || 200 : Math.min(320, Math.max(140, 100 + wanted * 21))}));
  // справа столько колонок по 300, сколько нужно, чтобы всё влезло по высоте (но не больше трёх)
  let across = 1;
  while (across < 3 && (rightHand.reduce((s, r) => s + r.h + gap, gap) > height * across)) across++;
  const left = width - across * (side + gap) - gap * 2;
  const boxes = new Map();
  const most = Math.max(0, ...data.columns.map(c => data.tasks.filter(t => t.column === c.id).length));
  let top = gap;
  if (list.some(c => c.id === 'tasks')) {
    const tall = Math.min(440, Math.max(220, 120 + most * 68));
    boxes.set('tasks', [gap, top, left, tall]);
    top += tall + gap;
  }
  const notes = list.filter(c => c.id.startsWith('note:'));
  const per = Math.max(1, Math.min(notes.length, Math.floor((left + gap) / 340)));
  const down = Math.ceil(notes.length / per);
  const wide = Math.floor((left + gap) / per) - gap;
  const tall = Math.min(440, Math.max(230, Math.floor((height - top) / down) - gap));
  notes.forEach((c, i) => boxes.set(c.id, [gap + (i % per) * (wide + gap), top + Math.floor(i / per) * (tall + gap), wide, tall]));
  let column = 0, y = gap;
  for (const {c, h} of rightHand) {
    if (y + h > height && column < across - 1 && y > gap) { column++; y = gap; }
    boxes.set(c.id, [left + gap * 2 + column * (side + gap), y, side, h]);
    y += h + gap;
  }
  return boxes;
}
const TOOLS = 56;
function cards() {
  const list = [
    {id: 'tasks', title: 'задачи', color: '#da702c', body: board},
  ];
  data.notes.forEach((note, i) => list.push({
    id: 'note:' + note.name, title: note.title, color: ['#4385be', '#d0a215', '#879a39', '#8b7ec8'][i % 4],
    body: () => markdown(note.text, noteBase()), open: () => openNote(note.name),
    remove: () => modal(h('p', null, `Удалить заметку «${note.title}»?`), h('div.row', null,
      h('button', {onclick: closeModal}, 'отмена'),
      h('button.main', {onclick: () => { closeModal(); act('delete_note', {space: data.space, name: note.name}); }}, 'удалить'))),
  }));
  data.stickers.forEach((sticker, i) => list.push({
    id: 'sticker:' + sticker.id, title: '', color: STICKER[sticker.color], sticker,
    body: () => stickerBody(sticker),
    remove: () => modal(h('p', null, 'Удалить стикер?'), h('div.row', null,
      h('button', {onclick: closeModal}, 'отмена'),
      h('button.main', {onclick: () => { closeModal(); act('delete_sticker', inSpace({sticker: sticker.id})); }}, 'удалить'))),
  }));
  data.pins.forEach(pin => list.push({id: 'pin:' + pin.id, title: pin.title, pin, color: PIN_COLOR[pin.kind] || '#878580',
    body: () => desk.pinBody(pin),
    remove: () => act('remove_pin', {space: data.space, pin: pin.id})}));
  list.push({id: 'wish', title: '★ вишлист', color: '#d14d41', body: wishSmall, open: () => show('wish')});
  const boxes = layout(list.filter(c => data.canvas[c.id] !== null));
  for (const c of list) c.box = boxes.get(c.id) || [16, 16, 300, 220];
  spread(list);
  settle(list);
  return list;
}
// карточки вне зон не налезают друг на друга и не уходят за край: большие остаются, меньшие сдвигаются
function settle(list) {
  for (const c of list) if (Array.isArray(data.canvas[c.id])) c.box = data.canvas[c.id].slice(0, 4);
  const width = Math.max(720, $('#page').clientWidth || 1540);
  const inZone = box => data.zones.some(z => !z.folded && inZoneBox(z, box));
  const free = list.filter(c => data.canvas[c.id] !== null && !inZone(c.box)).sort((a, b) => b.box[2] * b.box[3] - a.box[2] * a.box[3]);
  const kept = [];
  for (const c of free) {
    let [x, y, w, tall] = c.box;
    w = Math.min(w, width - 32);
    x = Math.max(0, Math.min(x, width - 16 - w));
    let box = [x, y, w, tall];
    if (kept.some(k => near(box, k))) {
      let found = null;
      for (let top = 16; !found && top < 6000; top += 16) {
        for (let left = 16; left + w <= width - 16; left += 16) {
          if (!kept.some(k => near([left, top, w, tall], k))) { found = [left, top, w, tall]; break; }
        }
      }
      box = found || box;
    }
    if (box.some((v, i) => v !== c.box[i])) {
      c.box = box;
      if (Array.isArray(data.canvas[c.id])) {
        data.canvas[c.id] = box;
        call('place', {space: data.space, card: c.id, box}).catch(() => {});
      }
    }
    kept.push(c.box);
  }
  // зона (с карточками внутри) уезжает вниз, если на неё налезли карточки или другая зона
  const zoneRects = [];
  for (const z of [...data.zones].filter(z => !z.folded).sort((p, q) => p.box[1] - q.box[1])) {
    const [zx, zy, zw, zh] = z.box;
    const members = list.filter(c => Array.isArray(data.canvas[c.id]) && inZoneBox(z, c.box));
    let shift = 0;
    for (let n = 0; n < 30; n++) {
      const rect = [zx, zy + shift, zw, zh];
      const blockers = [...kept.filter(k => !members.some(m => m.box === k)), ...zoneRects].filter(k => near(rect, k));
      if (!blockers.length) break;
      shift = Math.max(...blockers.map(k => k[1] + k[3])) + GAP - zy;
    }
    if (shift) {
      z.box = [zx, zy + shift, zw, zh];
      call('update_zone', {space: data.space, zone: z.id, box: z.box}).catch(() => {});
      for (const m of members) {
        m.box = [m.box[0], m.box[1] + shift, m.box[2], m.box[3]];
        data.canvas[m.id] = m.box;
        call('place', {space: data.space, card: m.id, box: m.box}).catch(() => {});
      }
    }
    zoneRects.push([zx, z.box[1], zw, zh]);
  }
}
const inZoneBox = (z, box) => box[0] + box[2] / 2 > z.box[0] && box[0] + box[2] / 2 < z.box[0] + z.box[2]
  && box[1] + box[3] / 2 > z.box[1] && box[1] + box[3] / 2 < z.box[1] + z.box[3];
// новые и нерасставленные карточки не ложатся поверх тех, что человек уже поставил сам
function spread(list) {
  const width = Math.max(720, $('#page').clientWidth || 1540);
  const taken = list.map(c => data.canvas[c.id]).filter(Array.isArray);
  for (const c of list) {
    const saved = data.canvas[c.id];
    if (Array.isArray(saved) || saved === null) continue;
    const [x, y, w, tall] = c.box;
    if (taken.some(t => near(c.box, t))) {
      let found = null;
      for (let top = 16; !found && top < 4000; top += 16) {
        for (let left = 16; left + w <= width - 16; left += 16) {
          if (!taken.some(t => near([left, top, w, tall], t))) { found = [left, top]; break; }
        }
      }
      if (found) c.box = [found[0], found[1], w, tall];
    }
    taken.push(c.box);
  }
}
