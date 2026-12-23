'use strict';
// Поиск по всему и по тегам
// --- поиск по всему: обычная страница стола, а не окно поверх него
const ICONS = {'задача': '▢', 'заметка': '≡', 'вишлист': '★', 'долг': '₽', 'стикер': '▤', 'зона': '▭', 'проект': '▸', 'сервер': '⇄', 'туннель': '⇄', 'клиент': '◷', 'раздел': '→'};
const KIND_ORDER = ['задача', 'заметка', 'стикер', 'зона', 'вишлист', 'долг', 'проект', 'сервер', 'туннель', 'клиент'];
let query = '', picked = 0, back = 'overview', index = [];
function search() {
  if (!data) return;
  if (page !== 'search') { back = page; query = ''; index = []; }
  closeModal();
  picked = 0;
  show('search');
  $('#find')?.focus();
  collect().catch(fail);
}
async function collect() {
  const all = [];
  const withTags = (tags, text) => text + ' ' + tagText(tags);
  // всё читается одновременно: пространства и системные разделы
  const [states, {items}, ssh, work] = await Promise.all([
    Promise.all(data.spaces.map(space => call('state', {space: space.id}).then(state => [space, state]))),
    call('projects'), call('servers'), call('work')]);
  for (const [space, state] of states) {
    state.tasks.forEach(t => all.push({space: space.id, kind: 'задача', title: t.title, where: space.name,
      tags: t.tags, text: withTags(t.tags, t.title), open: () => { show('tasks'); editTask(t); }}));
    state.notes.forEach(n => all.push({space: space.id, kind: 'заметка', title: n.title, where: space.name,
      tags: inlineTags(n.text), text: n.text, open: () => openNote(n.name)}));
    state.stickers.forEach(t => all.push({space: space.id, kind: 'стикер', title: t.text.split('\n')[0].slice(0, 60) || 'без текста',
      where: space.name, tags: inlineTags(t.text), text: t.text, open: () => show('overview')}));
    state.zones.forEach(z => all.push({space: space.id, kind: 'зона', title: z.title, where: space.name, tags: z.tags,
      text: withTags(z.tags, z.title), open: () => show('overview')}));
  }
  data.wishes.forEach(w => all.push({kind: 'вишлист', title: w.title, where: STATE[w.state], tags: w.tags,
    text: withTags(w.tags, w.title + ' ' + w.note), open: () => { show('wish'); editWish(w); }}));
  data.debts.forEach(d => all.push({kind: 'долг', title: d.who, where: `${money(d.left, d.currency)}${d.direction === 'out' ? ' · я должен' : ' · мне должны'}`,
    tags: d.tags, text: withTags(d.tags, d.who + ' ' + d.note), open: () => show('debts')}));
  items.forEach(p => all.push({kind: 'проект', title: p.name, where: p.short, tags: p.tags,
    text: withTags(p.tags, p.name + ' ' + p.path), open: () => show('projects')}));
  ssh.servers.forEach(s => all.push({kind: 'сервер', title: s.name, where: s.server, tags: s.tags || [],
    text: withTags(s.tags, s.name + ' ' + s.note + ' ' + s.server), open: () => show('servers')}));
  ssh.tunnels.forEach(t => all.push({kind: 'туннель', title: t.name, where: t.note, tags: t.tags || [],
    text: withTags(t.tags, t.name + ' ' + t.note), open: () => show('servers')}));
  work.clients.forEach(c => all.push({kind: 'клиент', title: c.name, where: 'часы и счета', tags: [c.tag],
    text: c.name + ' #' + c.tag, open: () => show('work')}));
  tagPool = {};
  for (const item of all) {
    item.hay = (item.title + ' ' + item.text).toLowerCase();   // готовится один раз, а не на каждое нажатие
    for (const t of item.tags || []) tagPool[t] = (tagPool[t] || 0) + 1;
  }
  index = all;
  if (page === 'search') found();
  if (page === 'settings' && section === 'tags') renderPage();
}
// запрос из одного #тега — точное совпадение по тегу, а не поиск по подстроке
const tagQuery = () => query.trim().match(/^#([\p{L}\d_-]+)$/u)?.[1].toLowerCase() || null;
function hits() {
  const words = query.trim().toLowerCase();
  const tag = tagQuery();
  if (tag) return index.filter(i => (i.tags || []).includes(tag)).sort((a, b) => KIND_ORDER.indexOf(a.kind) - KIND_ORDER.indexOf(b.kind));
  if (words) return index.filter(i => i.hay.includes(words)).slice(0, 30);
  const sections = [...TABS, ['wish', 'Вишлист'], ['system', 'Система'], ['settings', 'Настройки']];
  return sections.map(([key, name]) => ({kind: 'раздел', title: name, where: '', open: () => show(key)}));
}
async function openHit(item) {
  if (!item) return;
  if (item.space && item.space !== data.space) await load(item.space);
  if (item.kind !== 'раздел') show(back);
  item.open();
}
// перерисовываются только результаты: поле ввода остаётся на месте
function found() {
  const box = $('#found');
  if (!box) return;
  const list = hits();
  picked = Math.max(0, Math.min(picked, list.length - 1));
  const tags = Object.keys(tagPool).sort((a, b) => tagPool[b] - tagPool[a]).slice(0, 20);
  const tag = tagQuery();
  const rows = [];
  const perKind = {};
  for (const item of list) perKind[item.kind] = (perKind[item.kind] || 0) + 1;
  list.forEach((item, i) => {
    if (tag && (i === 0 || list[i - 1].kind !== item.kind)) rows.push(h('h4', null, `${item.kind} · ${perKind[item.kind]}`));
    rows.push(h('button.hit' + (i === picked ? '.on' : ''), {onclick: () => openHit(item).catch(fail)},
      h('span.icon', null, ICONS[item.kind]), h('span.name', null, item.title), h('span.muted.where', null, item.where),
      h('span.muted', null, item.kind)));
  });
  box.replaceChildren(
    !query.trim() && tags.length || tag ? h('div.row', null, h('h4', null, 'теги'), tags.map(t =>
      h('button.chip.tag' + (t === tag ? '.on' : ''), {onclick: () => { query = '#' + t; picked = 0; $('#find').value = query; found(); }}, '#' + t))) : '',
    h('h4', null, tag ? `#${tag}: найдено ${list.length}` : query.trim() ? `найдено: ${list.length}` : 'перейти'),
    ...rows,
    list.length ? '' : h('p.muted', null, tag ? 'С этим тегом пока ничего нет.' : 'Ничего не найдено. Enter создаст из этого задачу.'));
  box.querySelector('.hit.on')?.scrollIntoView({block: 'nearest'});
}
function searchPage() {
  const input = h('input', {id: 'find', value: query, spellcheck: false, placeholder: 'что найти: слово или #тег'});
  input.oninput = () => { query = input.value; picked = 0; found(); };
  input.onkeydown = e => {
    if (e.key === 'ArrowDown' || e.key === 'ArrowUp') {
      e.preventDefault();
      picked += e.key === 'ArrowDown' ? 1 : -1;
      found();
    } else if (e.key === 'Enter') {
      e.preventDefault();
      const list = hits();
      if (list.length) openHit(list[picked]).catch(fail);
      else if (query.trim()) act('add_task', inSpace({text: query})).then(made => made && show('tasks'));
    }
  };
  setTimeout(() => { input.focus(); found(); });
  return h('div.search', null, input, h('div', {id: 'found'}),
    h('p.muted.hint', null, '↑ ↓ выбрать · Enter открыть · Esc назад'));
}
