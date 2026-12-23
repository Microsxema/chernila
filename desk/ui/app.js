'use strict';
(function () {
const $ = (selector, root = document) => root.querySelector(selector);
const waiting = new Map();
let nextId = 0;

// --- мостик в Python
function call(method, args) {
  return new Promise((resolve, reject) => {
    const id = ++nextId;
    waiting.set(id, {resolve, reject});
    window.webkit.messageHandlers.desk.postMessage(JSON.stringify({id, method, args}));
  });
}
window.deskReply = (id, reply) => {
  const waiter = waiting.get(id);
  waiting.delete(id);
  if (!waiter) return;
  if ('error' in reply) waiter.reject(new Error(reply.error));
  else waiter.resolve(reply.ok);
};

let data = null;
let page = 'overview';
let noteName = null;
let editing = false;
let wishFilter = 'all';
let gitState = {remote: '', changes: [], ahead: 0};
let dragging = false;

function toast(text, bad) {
  const box = $('#toast');
  box.textContent = text;
  box.className = bad ? 'bad' : '';
  box.hidden = false;
  clearTimeout(box.timer);
  box.timer = setTimeout(() => { box.hidden = true; }, bad ? 7000 : 3000);
}
const fail = error => toast(error.message, true);

// h('div.cls', {onclick}, ребёнок, ...) — текст всегда вставляется как текст, не как разметка
function h(tag, props, ...children) {
  const [name, ...classes] = tag.split('.');
  const node = document.createElement(name || 'div');
  if (classes.length) node.className = classes.join(' ');
  for (const [key, value] of Object.entries(props || {})) {
    if (key in node) node[key] = value;
    else node.setAttribute(key, value);
  }
  node.append(...children.flat().filter(c => c !== null && c !== undefined && c !== false));
  return node;
}

async function load(space) {
  data = await call('state', {space: space || (data && data.space)});
  render();
  refreshGit();
}
async function act(method, args) {
  try {
    const result = await call(method, args);
    await load();
    return result;
  } catch (error) {
    fail(error);
    return undefined;
  }
}
const inSpace = args => Object.assign({space: data.space}, args);

async function refreshGit() {
  try { gitState = await call('status'); } catch (error) { return fail(error); }
  const count = gitState.changes.length || gitState.ahead;
  $('#push').textContent = '⇡ commit & push' + (count ? ' · ' + count : '');
  if (page === 'settings' && !document.activeElement.matches('input')) renderPage();
}

// --- сроки и часы
const pad = n => String(n).padStart(2, '0');
const dayKey = d => `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}`;
function dueText(due) {
  if (!due) return ['', false];
  const [day, time] = due.split('T');
  const now = new Date();
  const tomorrow = new Date(now.getTime() + 86400000);
  let text = day === dayKey(now) ? 'сегодня' : day === dayKey(tomorrow) ? 'завтра'
    : day.slice(8, 10) + '.' + day.slice(5, 7);
  if (time) text += ' ' + time;
  return [text, day <= dayKey(now)];
}
function tick() {
  const now = new Date();
  const time = `${pad(now.getHours())}:${pad(now.getMinutes())}`;
  const date = now.toLocaleDateString('ru-RU', {weekday: 'long', day: 'numeric', month: 'long'});
  $('#time').textContent = $('#quiet-time').textContent = time;
  $('#date').textContent = $('#quiet-date').textContent = date;
  if (data) renderUrgent();
}
let alerts = [];
const snoozed = new Map();
async function refreshAlerts() {
  try { alerts = await call('signals'); } catch (error) { return fail(error); }
  if (data) renderUrgent();
}
const ALERT_PAGE = {task: 'tasks', tunnel: 'servers', timer: 'work', bill: 'work', unit: 'system', temp: 'system',
  battery: 'system', disk: 'system'};
function renderUrgent() {
  const shown = alerts.filter(a => (snoozed.get(a.key) || 0) < Date.now());
  $('#urgent').replaceChildren(...shown.slice(0, 2).map(a => {
    const node = document.createElement('button');
    node.className = a.level === 2 ? 'late' : '';
    node.textContent = a.kind === 'task' ? `${a.why}: ${a.title}` : a.title;
    node.title = a.why;
    node.onclick = () => openAlert(a);
    return node;
  }), ...(shown.length > 2 ? [h('button', {onclick: () => modal(h('label', null, 'сигналы'),
    h('div.found', null, shown.map(a => h('button', {onclick: () => openAlert(a)},
      h('span', null, a.title), h('span.muted', null, a.why)))))}, `ещё ${shown.length - 2}`)] : []));
  $('#quiet-urgent').textContent = shown.length ? shown[0].title : '';
}
function openAlert(a) {
  modal(h('p', null, h('b', null, a.title)), h('p.muted', null, a.why), h('div.row', null,
    h('button', {onclick: () => { snoozed.set(a.key, Date.now() + 3600000); closeModal(); renderUrgent(); }}, 'отложить на час'),
    a.kind === 'task' ? h('button', {onclick: async () => {
      closeModal();
      try { await call('update_task', {space: a.data.space, task: a.data.id, column: 'done'}); await load(); }
      catch (error) { fail(error); }
      refreshAlerts();
    }}, 'выполнено') : null,
    h('button.main', {onclick: async () => {
      closeModal();
      if (a.kind === 'task') await load(a.data.space);
      show(ALERT_PAGE[a.kind] || 'system');
    }}, 'открыть')));
}

// --- трей уведомлений
let tray = [], trayOpen = false, readUntil = Number(localStorage.getItem('tray-read') || 0);
async function refreshTray() {
  try { tray = (await call('notifications')).items; } catch (error) { return; }
  const unread = tray.filter(i => i.n > readUntil).length;
  $('#bell').textContent = unread ? `уведомления · ${unread}` : 'уведомления';
  $('#bell').classList.toggle('new', unread > 0);
  if (trayOpen) drawTray();
}
const when = iso => {
  if (!iso) return 'раньше';
  const d = new Date(iso), today = dayKey(new Date()) === dayKey(d);
  return (today ? '' : d.toLocaleDateString('ru-RU', {day: 'numeric', month: 'short'}) + ', ') + d.toLocaleTimeString('ru-RU', {hour: '2-digit', minute: '2-digit'});
};
function drawTray() {
  const panel = $('#tray');
  if (!panel) return;
  panel.replaceChildren(
    h('div.row.tray-head', null, h('h3', null, 'Уведомления'),
      h('button.soft', {disabled: !tray.length, onclick: () => call('notifications_clear').then(refreshTray).catch(fail)}, 'очистить всё'),
      h('button.soft', {title: 'закрыть · Esc', onclick: closeTray}, '×')),
    h('div.tray-list', null, tray.length ? tray.map(item => h('div.note' + (item.n > traySeen ? '.new' : ''), null,
      h('div.row', null, h('span.muted.grow', null, item.app || 'система'), h('span.muted', null, when(item.time)),
        h('button', {title: 'убрать', onclick: () => call('notification_remove', {n: item.n}).then(refreshTray).catch(fail)}, '×')),
      h('b', null, item.summary), item.body ? h('span.muted.body', null, item.body) : null))
      : h('p.muted', null, 'Нет уведомлений.')));
}
let traySeen = 0;
function closeTray() { trayOpen = false; document.body.classList.remove('tray-open'); $('#bell').classList.remove('open'); $('#tray')?.remove(); $('#tray-shade')?.remove(); }
function openTray() {
  if (trayOpen) return closeTray();
  trayOpen = true;
  document.body.classList.add('tray-open'); $('#bell').classList.add('open');
  traySeen = readUntil;
  const shade = h('div', {id: 'tray-shade', onclick: closeTray});
  document.body.append(shade, h('div', {id: 'tray'}));
  drawTray();
  readUntil = Math.max(0, ...tray.map(i => i.n));
  localStorage.setItem('tray-read', String(readUntil));
  refreshTray();
}

// --- календарь: щелчок по часам
function calendar(year, month, chosen) {
  const first = new Date(year, month, 1);
  const days = new Date(year, month + 1, 0).getDate();
  const due = data.tasks.filter(t => t.due && t.column !== 'done');
  const cells = ['пн', 'вт', 'ср', 'чт', 'пт', 'сб', 'вс'].map(d => h('span.muted', null, d));
  for (let i = 0; i < (first.getDay() + 6) % 7; i++) cells.push(h('span'));
  for (let day = 1; day <= days; day++) {
    const key = dayKey(new Date(year, month, day));
    cells.push(h('button' + (key === chosen ? '.main' : key === dayKey(new Date()) ? '.today' : ''),
      {onclick: () => calendar(year, month, key)}, String(day),
      due.some(t => t.due.startsWith(key)) ? h('i', null, '•') : null));
  }
  const step = by => () => { const d = new Date(year, month + by, 1); calendar(d.getFullYear(), d.getMonth(), chosen); };
  const input = h('input', {placeholder: 'Задача на выбранную дату (время необязательно, например 18:00)'});
  modal(h('div.month', null, h('button', {onclick: step(-1)}, '‹'),
      h('b', null, first.toLocaleDateString('ru-RU', {month: 'long', year: 'numeric'})),
      h('button', {onclick: step(1)}, '›')),
    h('div.grid', null, cells),
    h('div', null, due.filter(t => t.due.startsWith(chosen)).map(t => h('p', null, `${t.title} `,
      h('span.muted', null, t.due.split('T')[1] || '')))),
    input, h('div.row', null, h('button', {onclick: closeModal}, 'закрыть'),
      h('button.main', {onclick: async () => {
        if (!input.value.trim()) return;
        try {
          const task = await call('add_task', inSpace({text: input.value}));
          await call('update_task', inSpace({task: task.id,
            due: chosen + (task.due.includes('T') ? 'T' + task.due.split('T')[1] : '')}));
          await load();
          calendar(year, month, chosen);
        } catch (error) { fail(error); }
      }}, 'записать')));
  input.focus();
}
// --- markdown: только то, что нужно заметкам; весь текст идёт через textContent
function inline(text, base) {
  const out = [];
  const re = /!\[([^\]]*)\]\((img\/[\w.-]+)\)|\[\[([^\]]+)\]\]|\[([^\]]+)\]\((https?:\/\/[^\s)]+)\)|`([^`]+)`|\*\*([^*]+)\*\*|(https?:\/\/[^\s<>()]+)/g;
  let last = 0, m;
  while ((m = re.exec(text))) {
    out.push(text.slice(last, m.index));
    if (m[2]) out.push(h('img', {src: base + m[2], alt: m[1]}));
    else if (m[3]) out.push(h('a', {onclick: () => openByTitle(m[3])}, m[3]));
    else if (m[5]) out.push(h('a', {onclick: () => act('open', {url: m[5]})}, m[4]));
    else if (m[6]) out.push(h('code', null, m[6]));
    else if (m[7]) out.push(h('b', null, m[7]));
    else out.push(h('a', {onclick: () => act('open', {url: m[8]})}, m[8]));
    last = re.lastIndex;
  }
  out.push(text.slice(last));
  return out;
}
// таблицы: строки «| a | b |» и простые <table> из старых заметок; из HTML берётся только текст ячеек
function table(rows) {
  return h('table', null, rows.map(cells => h('tr', null, cells.map(c => h('td' + (c.mark ? '.' + c.mark : ''), null, c.content)))));
}
const htmlRows = source => (source.match(/<tr[^>]*>[\s\S]*?<\/tr>/g) || []).map(row =>
  [...row.matchAll(/<(t[dh])(?: class="(seen|key)")?[^>]*>([\s\S]*?)<\/\1>/g)]
    .map(m => ({mark: m[2], content: m[3].replace(/<[^>]*>/g, '')})));
const pipeCells = line => line.trim().replace(/^\||\|$/g, '').split('|').map(c => c.trim());
function markdown(text, base, onCheck) {
  const root = h('div.md');
  const lines = text.split('\n');
  let list = null;
  for (let i = 0; i < lines.length; i++) {
    const line = lines[i];
    let m;
    if (line.trim().startsWith('<table')) {
      let source = line;
      while (!source.includes('</table>') && i + 1 < lines.length) source += lines[++i];
      root.append(table(htmlRows(source)));
      list = null;
    } else if (line.trim().startsWith('|')) {
      const rows = [line];
      while (lines[i + 1]?.trim().startsWith('|')) rows.push(lines[++i]);
      root.append(table(rows.filter(r => !/^[\s|:-]+$/.test(r))
        .map(r => pipeCells(r).map(c => ({content: inline(c, base)})))));
      list = null;
    } else if (line.startsWith('```')) {
      const code = [];
      while (++i < lines.length && !lines[i].startsWith('```')) code.push(lines[i]);
      root.append(h('pre', null, h('code', null, code.join('\n'))));
      list = null;
    } else if ((m = line.match(/^(\s*)[-*] (\[[ xX]\] )?(.*)$/))) {
      if (!list) root.append(list = h('ul'));
      const checked = m[2] && m[2][1] !== ' ';
      const item = h('li' + (m[2] ? '.check' : ''), null, m[2] ? (checked ? '☑ ' : '☐ ') : '', inline(m[3], base));
      item.style.marginLeft = m[1].length * 8 + 'px';
      if (m[2] && onCheck) item.onclick = () => onCheck(i);
      list.append(item);
    } else {
      list = null;
      if ((m = line.match(/^(#{1,3}) (.*)$/))) root.append(h('h' + m[1].length, null, inline(m[2], base)));
      else if (line.trim()) root.append(h('p', null, inline(line, base)));
    }
  }
  return root;
}
const noteBase = () => `desk://data/spaces/${data.space}/notes/`;
function openNote(name) { noteName = name; editing = false; page = 'notes'; render(); }
function openByTitle(title) {
  const note = data.notes.find(n => n.title.toLowerCase() === title.toLowerCase());
  if (note) openNote(note.name);
  else act('add_note', inSpace({title})).then(name => name && openNote(name));
}

// --- теги: общий слой для всех разделов
// нажатие на тег открывает всё, что им помечено, в любом разделе
function openTag(tag) {
  if (!data) return;
  if (page !== 'search') back = page;
  query = '#' + tag;
  index = [];
  picked = 0;
  closeModal();
  show('search');
  collect().catch(fail);
}
const tagChips = tags => (tags || []).map(t => h('button.chip.tag', {title: 'всё с этим тегом',
  onclick: e => { e.stopPropagation(); openTag(t); }}, '#' + t));
const inlineTags = text => [...new Set([...String(text).matchAll(/(?:^|\s)#([\p{L}\d_-]+)/gu)].map(m => m[1].toLowerCase()))];
let tagPool = {};   // тег -> сколько раз встретился (по последнему полному сбору из всех разделов)
// известные теги для подсказок: самые частые сверху
function knownTags() {
  const count = {...tagPool};
  if (data) {
    for (const group of [data.tasks, data.wishes, data.debts, data.zones])
      for (const item of group || []) for (const t of item.tags || []) count[t] = Math.max(count[t] || 0, 1);
  }
  return Object.entries(count).sort((a, b) => b[1] - a[1] || a[0].localeCompare(b[0])).map(e => e[0]);
}
const parseTags = text => [...new Set((String(text).match(/[\p{L}\d_-]+/gu) || []).map(t => t.toLowerCase()))];
const tagText = tags => (tags || []).map(t => '#' + t).join(' ');
// ряд подсказок под полем тегов: нажатие добавляет или убирает тег; read/write — как поле хранит строку
function tagSuggest(read, write, limit = 10) {
  const row = h('div.suggest');
  const draw = () => {
    const have = parseTags(read());
    row.replaceChildren(...knownTags().slice(0, limit).map(t => h('button.chip.tag' + (have.includes(t) ? '.on' : ''), {type: 'button',
      onclick: () => { write(tagText(have.includes(t) ? have.filter(x => x !== t) : [...have, t])); draw(); }}, '#' + t)));
  };
  draw();
  return {row, draw};
}
// поле «теги» для окон: значение берётся из поля при сохранении
function tagField(initial) {
  const input = h('input', {value: tagText(initial), placeholder: 'теги: #проект #клиент', spellcheck: false});
  const hints = tagSuggest(() => input.value, value => { input.value = value; });
  input.oninput = hints.draw;
  return {node: h('div.tagfield', null, input, hints.row), get: () => parseTags(input.value)};
}

// --- перетаскивание мышью
const GAP = 14;   // между карточками всегда остаётся зазор
// две рамки [x, y, w, h] слишком близко или налезают
const near = (a, b) => a[0] < b[0] + b[2] + GAP && b[0] < a[0] + a[2] + GAP && a[1] < b[1] + b[3] + GAP && b[1] < a[1] + a[3] + GAP;
// рамки остальных карточек холста (зоны не считаются); соседи при перетаскивании не двигаются, поэтому берём один раз
const othersOf = (area, node) => [...area.querySelectorAll(':scope > .card')].filter(o => o !== node)
  .map(o => [o.offsetLeft, o.offsetTop, o.offsetWidth, o.offsetHeight]);
// ближайшая допустимая точка по пути from → to (бисекция): карточка доходит до соседа, а не залипает раньше
function approach(ok, from, to) {
  if (ok(to)) return to;
  let lo = 0, hi = 1;
  for (let i = 0; i < 9; i++) {
    const mid = (lo + hi) / 2;
    if (ok(from.map((v, k) => v + (to[k] - v) * mid))) lo = mid; else hi = mid;
  }
  return from.map((v, k) => Math.round(v + (to[k] - v) * lo));
}
// куда реально можно сдвинуться: сразу к цели, либо вдоль одной из осей — что дальше
function slide(ok, cur, target) {
  const far = p => Math.hypot(p[0] - cur[0], p[1] - cur[1]);
  return [target, [target[0], cur[1]], [cur[0], target[1]]].map(t => approach(ok, cur, t)).sort((p, q) => far(q) - far(p))[0];
}
function drag(handle, event, move, end) {
  if (event.button !== 0 || event.target.closest('button')) return;
  const start = {x: event.clientX, y: event.clientY};
  let moved = false;
  dragging = true;
  // пока тянем, браузер ничего не выделяет (ни текст, ни целые зоны)
  const noSelect = e => e.preventDefault();
  document.addEventListener('selectstart', noSelect);
  document.body.classList.add('moving');
  window.getSelection()?.removeAllRanges();
  const onMove = e => {
    const dx = e.clientX - start.x, dy = e.clientY - start.y;
    if (!moved && Math.hypot(dx, dy) < 5) return;
    moved = true;
    window.getSelection()?.removeAllRanges();
    move(dx, dy, e);
  };
  const onUp = e => {
    document.removeEventListener('selectstart', noSelect);
    document.body.classList.remove('moving');
    window.getSelection()?.removeAllRanges();
    window.removeEventListener('pointermove', onMove);
    window.removeEventListener('pointerup', onUp);
    window.removeEventListener('pointercancel', onUp);
    dragging = false;
    end(moved, e);
  };
  window.addEventListener('pointermove', onMove);
  window.addEventListener('pointerup', onUp);
  window.addEventListener('pointercancel', onUp);
}

// --- дела
// задачи таскаются всегда; сами колонки меняются только в режиме правки
let editingColumns = false;
function board(editing) {
  const edit = editing === true, space = data.space, columns = data.columns;
  const save = next => act('set_columns', {space, columns: next});
  const swap = (i, j) => { const next = [...columns]; [next[i], next[j]] = [next[j], next[i]]; save(next); };
  const header = (column, i, count) => {
    if (!edit) return h('h4', null, `${column.name} · ${count}`);
    const name = h('input', {value: column.name, spellcheck: false});
    name.onchange = () => save(columns.map(c => c.id === column.id ? {...c, name: name.value} : c));
    name.onkeydown = e => { if (e.key === 'Enter') name.blur(); };
    const drop = h('button.drop-column', {title: `удалить колонку, задачи перейдут в первую`}, '×');
    drop.onclick = () => {
      if (drop.textContent === 'убрать?') return save(columns.filter(c => c.id !== column.id));
      drop.textContent = 'убрать?';
      setTimeout(() => { drop.textContent = '×'; }, 3000);
    };
    return h('div.row.column-head', null, name,
      h('button', {title: 'левее', disabled: i === 0, onclick: () => swap(i, i - 1)}, '←'),
      h('button', {title: 'правее', disabled: i === columns.length - 1, onclick: () => swap(i, i + 1)}, '→'),
      column.id === 'done' ? h('span.muted', {title: 'колонка завершённых задач: удалить нельзя'}, '✓') : drop);
  };
  return h('div.board', null, columns.map((column, i) => {
    const items = data.tasks.filter(t => t.column === column.id)
      .sort((a, b) => (a.due || '9').localeCompare(b.due || '9'));
    return h('div.column.' + column.id, {'data-column': column.id}, header(column, i, items.length), items.map(taskCard));
  }));
}
function tasksPage() {
  return h('div.tasks-page', null,
    h('div.row.board-bar', null,
      h('span.grow.muted', null, editingColumns ? 'правка колонок: переименовать, переставить, добавить, убрать' : ''),
      editingColumns ? h('button.soft', {onclick: () => act('set_columns',
        {space: data.space, columns: [...data.columns, {name: 'новая'}]})}, '+ колонка') : null,
      h('button' + (editingColumns ? '.main' : '.soft'), {onclick: () => { editingColumns = !editingColumns; renderPage(); }},
        editingColumns ? '✓ закончить правку' : '✎ колонки')),
    board(editingColumns));
}
function taskCard(task) {
  const [due, hot] = dueText(task.due);
  const node = h('div.task', {'data-id': task.id}, h('b', null, task.title),
    h('small' + (hot && task.column !== 'done' ? '.hot' : ''), null, due, ...tagChips(task.tags)));
  node.onpointerdown = event => {
    let ghost = null, over = null;
    const rect = node.getBoundingClientRect();
    drag(node, event, (dx, dy, e) => {
      if (!ghost) {
        ghost = node.cloneNode(true);
        ghost.classList.add('ghost');
        ghost.style.width = rect.width + 'px';
        document.body.append(ghost);
      }
      ghost.style.left = rect.left + dx + 'px';
      ghost.style.top = rect.top + dy + 'px';
      if (over) over.classList.remove('over');
      over = document.elementFromPoint(e.clientX, e.clientY)?.closest('.column') || null;
      if (over) over.classList.add('over');
    }, moved => {
      if (ghost) ghost.remove();
      if (over) over.classList.remove('over');
      if (!moved) editTask(task);
      else if (over && over.dataset.column !== task.column) {
        act('update_task', inSpace({task: task.id, column: over.dataset.column}));
      }
    });
  };
  return node;
}

// --- окна
function modal(...content) {
  const box = h('div.box', null, ...content);
  $('#modal').replaceChildren(box);
  $('#modal').hidden = false;
  return box;
}
const closeModal = () => { $('#modal').hidden = true; $('#modal').replaceChildren(); };
const field = (label, node) => [h('label', null, label), node];

function editTask(task) {
  const title = h('input', {value: task.title});
  const due = h('input', {type: 'text', value: task.due.replace('T', ' '), placeholder: '2026-12-31 18:00'});
  const column = h('select', null, data.columns.map(c => h('option', {value: c.id}, c.name)));
  column.value = task.column;
  const space = data.space;
  const tags = tagField(task.tags);
  modal(field('задача', title), field('срок', due), field('где', column), field('теги', tags.node),
    h('div.row', null, ['claude', 'codex'].map(who => h('button', {onclick: () => {
      closeModal();
      act('ask', {who, space, task: task.id});
    }}, 'отдать ' + who))),
    h('div.row', null,
      h('button', {onclick: e => {
        // удаление только со второго нажатия
        const button = e.currentTarget;
        if (button.textContent === 'удалить?') { closeModal(); act('delete_task', {space, task: task.id}); return; }
        button.textContent = 'удалить?';
        setTimeout(() => { button.textContent = 'удалить'; }, 3000);
      }}, 'удалить'),
      h('button', {onclick: closeModal}, 'отмена'),
      h('button.main', {onclick: () => {
        closeModal();
        act('update_task', {space, task: task.id, title: title.value, column: column.value,
          due: due.value.trim().replace(' ', 'T'), tags: tags.get()});
      }}, 'сохранить')));
  title.focus();
}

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
async function arrange(area) {
  const space = data.space;
  const groups = data.zones.map(zone => {
    const node = area.querySelector(`[data-zone="${zone.id}"]`);
    const members = zone.folded
      ? (zone.members || []).map(id => [id, data.canvas[id] || cards().find(c => c.id === id)?.box]).filter(m => m[1])
      : inside(node).map(c => [c.dataset.card, boxOf(c)]);
    return {zone, members, tall: node.offsetHeight};
  });
  const taken = new Set(groups.flatMap(g => g.members.map(m => m[0])));
  // скрытое остаётся скрытым: выравнивание его не возвращает
  const hiddenIds = Object.keys(data.canvas).filter(id => data.canvas[id] === null);
  data.canvas = Object.fromEntries(hiddenIds.map(id => [id, null]));
  await call('arrange', {space});
  for (const id of hiddenIds) await call('place', {space, card: id, box: null});
  const list = cards().filter(c => !taken.has(c.id) && !hiddenIds.includes(c.id));
  const boxes = layout(list);
  for (const [id, box] of boxes) await call('place', {space, card: id, box});
  // зоны встают в первое свободное место сверху слева, а не под всем, что есть на холсте
  const canvasW = Math.max(720, $('#page').clientWidth || 1540);
  const placed = [...boxes.values()];
  for (const {zone, members, tall} of groups) {
    const [, , w, h0] = zone.box;
    // карточки зоны собираются слева сверху рядами, а сама зона подгоняется под содержимое
    const pad = 12, put = [];
    let cx = pad, cy = 44, rowH = 0, usedW = 0;
    for (const [id, [, , cw, ch]] of [...members].sort((p, q) => p[1][1] - q[1][1] || p[1][0] - q[1][0])) {
      if (cx > pad && cx + cw > w - pad) { cx = pad; cy += rowH + GAP; rowH = 0; }
      put.push([id, [cx, cy, cw, ch]]);
      cx += cw + GAP;
      rowH = Math.max(rowH, ch);
      usedW = Math.max(usedW, cx - GAP + pad);
    }
    const width = put.length ? Math.max(260, usedW) : w;
    const height = put.length ? Math.max(120, cy + rowH + pad) : Math.max(h0, tall);
    // кандидаты — край холста и края уже стоящих блоков плюс зазор: зона встаёт вплотную, без «лишних» 16 px сетки
    const lefts = [16, ...placed.map(r => r[0] + r[2] + GAP)].sort((a, b) => a - b);
    const tops = [16, ...placed.map(r => r[1] + r[3] + GAP)].sort((a, b) => a - b);
    let at = [16, (tops.at(-1) || 16)];
    search: for (const top of tops) {
      for (const left of lefts) {
        if (left + width <= canvasW - 16 && !placed.some(r => near([left, top, width, height], r))) { at = [left, top]; break search; }
      }
    }
    placed.push([at[0], at[1], width, height]);
    await call('update_zone', {space, zone: zone.id, box: [at[0], at[1], width, height]});
    for (const [id, [rx, ry, cw, ch]] of put) await call('place', {space, card: id, box: [at[0] + rx, at[1] + ry, cw, ch]});
  }
  await load();
  if ($('#canvas')) $('#canvas').scrollTop = 0;
}

// что можно положить на холст: панели целиком и каждая вещь отдельно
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

// --- заметки
async function newNote() {
  const name = await act('add_note', inSpace({title: 'Новая заметка'}));
  if (name) { noteName = name; editing = true; page = 'notes'; render(); }
}
let saveTimer = null, pending = null;
function flush() {
  clearTimeout(saveTimer);
  if (!pending) return Promise.resolve();
  const args = pending;
  pending = null;
  return call('save_note', args).then(refreshGit).catch(fail);
}
function notesPage() {
  const note = data.notes.find(n => n.name === noteName) || data.notes[0];
  noteName = note ? note.name : null;
  const space = data.space;
  const list = h('div.list', null, h('button', {onclick: newNote}, '+ заметка'),
    data.notes.map(n => h('button' + (n === note ? '.on' : ''), {onclick: () => openNote(n.name)}, n.title)));
  const view = h('div.view');
  if (!note) {
    view.append(h('p.muted', null, 'Заметок нет. Создайте через «+ заметка» или «!» в строке записи.'));
  } else {
    view.append(h('div.bar', null,
      h('button' + (editing ? '' : '.main'), {onclick: () => { editing = false; flush().then(() => load()); }}, 'читать'),
      h('button' + (editing ? '.main' : ''), {onclick: () => { editing = true; renderPage(); }}, 'править md'),
      h('button', {onclick: () => insertImage(null)}, 'картинка из буфера'),
      h('button', {onclick: () => modal(h('p', null, `Удалить заметку «${note.title}»?`), h('div.row', null,
        h('button', {onclick: closeModal}, 'отмена'),
        h('button.main', {onclick: () => { closeModal(); pending = null; act('delete_note', {space, name: note.name}); }}, 'удалить')))}, 'удалить')));
    if (editing) {
      const area = h('textarea', {value: note.text, spellcheck: false});
      area.oninput = () => {
        note.text = area.value;
        pending = {space, name: note.name, text: area.value};
        clearTimeout(saveTimer);
        saveTimer = setTimeout(flush, 500);
      };
      view.append(area);
    } else {
      view.append(markdown(note.text, noteBase(), index => {
        const lines = note.text.split('\n');
        lines[index] = lines[index].replace(/\[([ xX])\]/, (_, c) => (c === ' ' ? '[x]' : '[ ]'));
        act('save_note', {space, name: note.name, text: lines.join('\n')});
      }));
    }
  }
  return h('div.notes', null, list, view);
}
// base64 == null — взять картинку из буфера обмена
async function insertImage(base64) {
  try {
    const image = base64 || await call('clipboard');
    if (!image) return toast('В буфере нет картинки', true);
    const space = data.space, name = noteName;
    if (!name) return toast('Сначала откройте заметку', true);
    const path = await call('note_image', {space, data: image});
    await flush();
    const note = data.notes.find(n => n.name === name);
    const area = $('.notes textarea');
    const at = area ? area.selectionStart : note.text.length;
    const text = `${note.text.slice(0, at)}\n![снимок](${path})\n${note.text.slice(at)}`;
    await call('save_note', {space, name, text});
    await load();
  } catch (error) { fail(error); }
}

// --- вишлист
const money = (n, cur = '₽') => n.toLocaleString('ru-RU') + ' ' + cur;
const CUR = {'₽': '₽', 'р': '₽', 'руб': '₽', '$': '$', 'usd': '$', '€': '€', 'eur': '€'};
// итог по валютам отдельно: «30 000 ₽ · 60 $»
const moneyTotals = items => {
  const by = {};
  for (const w of items) by[w.currency || '₽'] = (by[w.currency || '₽'] || 0) + w.price;
  return Object.entries(by).map(([cur, sum]) => money(Math.round(sum * 100) / 100, cur)).join(' · ') || money(0);
};
const KIND = {nintendo: 'Nintendo', game: 'Игры', thing: 'Вещи'};
const STATE = {want: 'в планах', later: 'отложено', playing: 'в процессе', done: 'пройдено', bought: 'куплено'};
function wishPage() {
  const shown = data.wishes.filter(w => wishFilter === 'all' ? w.state !== 'bought'
    : wishFilter === 'bought' ? w.state === 'bought' : w.kind === wishFilter && w.state !== 'bought');
  const total = moneyTotals(shown.filter(w => w.state === 'want'));
  const filters = {all: 'Всё', ...KIND, bought: 'Куплено'};
  return h('div.wish', null,
    h('div.filters', null, Object.entries(filters).map(([key, name]) =>
      h('button' + (key === wishFilter ? '.on' : ''), {onclick: () => { wishFilter = key; renderPage(); }}, name)),
      h('span.sum', null, `в планах на ${total}`),
      h('button', {onclick: () => addWish(null)}, '+ без картинки')),
    h('div.drop', null, 'перетащите сюда снимок игры или нажмите Ctrl+V'),
    covers(shown.filter(w => !onShelf(w))),
    shown.some(onShelf) ? [h('h4', null, 'уже на полке'), covers(shown.filter(onShelf))] : null);
}
const onShelf = w => w.state === 'playing' || w.state === 'done';
function covers(items) {
  return h('div.covers', null, items.map(w => h('div.cover.' + w.kind, {onclick: () => editWish(w)},
    w.kind === 'nintendo' ? h('div.band', null, 'NINTENDO SWITCH') : null,
    h('div.pic', null, w.image ? [
      h('img.back', {src: 'desk://data/wishlist/img/' + w.image}),
      h('img', {src: 'desk://data/wishlist/img/' + w.image}),
    ] : w.title.slice(0, 1).toUpperCase()),
    h('b', null, w.title),
    w.price ? h('span.price', null, money(w.price, w.currency)) : null,
    w.tags.length ? h('div.tags', null, ...tagChips(w.tags)) : null,
    h('span.muted', null, STATE[w.state] + (w.note ? ' · ' + w.note : '')))));
}
async function addWish(image, title, price) {
  const kind = KIND[wishFilter] ? wishFilter : 'thing';
  const item = await act('add_wish', {title: title || '', price: price || 0, kind, image});
  if (item && !title) editWish(item);
}
function editWish(wish) {
  const title = h('input', {value: wish.title === 'Без названия' ? '' : wish.title, placeholder: 'название'});
  const price = h('input', {value: wish.price || '', placeholder: '0', inputMode: 'decimal'});
  const cur = h('select', null, ['₽', '$', '€'].map(c => h('option', {value: c}, c)));
  cur.value = wish.currency || '₽';
  const select = (map, value) => {
    const node = h('select', null, Object.entries(map).map(([v, n]) => h('option', {value: v}, n)));
    node.value = value;
    return node;
  };
  const kind = select(KIND, wish.kind), state = select(STATE, wish.state);
  const link = h('input', {value: wish.link, placeholder: 'https://…'});
  const note = h('input', {value: wish.note, placeholder: 'примечание: дата выхода, условия покупки…'});
  const tags = tagField(wish.tags);
  modal(field('название', title), field('цена', h('div.row', null, price, cur)), field('раздел', kind), field('статус', state), field('теги', tags.node),
    field('ссылка', link), field('заметка', note),
    h('div.row', null,
      h('button', {onclick: () => { closeModal(); act('delete_wish', {wish: wish.id}); }}, 'удалить'),
      link.value ? h('button', {onclick: () => act('open', {url: link.value})}, 'открыть ссылку') : null,
      h('button', {onclick: closeModal}, 'отмена'),
      h('button.main', {onclick: () => {
        closeModal();
        act('update_wish', {wish: wish.id, title: title.value || 'Без названия',
          price: parseFloat(price.value.replace(',', '.').replace(/[^\d.]/g, '')) || 0, currency: cur.value, kind: kind.value, state: state.value,
          link: link.value, note: note.value, tags: tags.get()});
      }}, 'сохранить')));
  title.focus();
}

// --- настройки и git
// что изменилось — словами, а не списком файлов
const CHANGES = [[/\/notes\/img\//, 'снимки'], [/\/notes\//, 'заметки'], [/tasks\.json$/, 'задачи'], [/stickers\.json$/, 'стикеры'],
  [/(canvas|zones)\.json$/, 'расстановка на холсте'], [/^wishlist\//, 'вишлист'], [/^projects/, 'проекты'],
  [/^(servers|tunnels)/, 'сервера и туннели'], [/^(work|invoices)/, 'часы и счета'], [/^spaces\.json$/, 'пространства']];
function changeList(files) {
  const counts = new Map();
  for (const file of files) {
    if (file.startsWith('.')) continue;
    const name = CHANGES.find(([re]) => re.test(file))?.[1] || 'прочее';
    counts.set(name, (counts.get(name) || 0) + 1);
  }
  return [...counts].map(([name, n]) => h('span.chip', null, n > 1 ? `${name} · ${n}` : name));
}
const KEYS = [['Super+I', 'поиск по всему поверх окон'], ['Super+ё', 'поднять и опустить стол'],
  ['Super+Print', 'снимок области в стикер'], ['Esc', 'опустить стол, закрыть окно'], ['Ctrl+K', 'поиск'],
  ['Ctrl+V', 'снимок из буфера: стикер, заметка, вишлист'], ['Ctrl+Shift+S', 'режим стримера: скрыть адреса, суммы и тексты']];
// режим стримера: адреса, суммы и тексты размыты, пока он включён
function setStream(on, save = true) {
  document.body.classList.toggle('stream', on);
  $('#stream').classList.toggle('on', on);
  $('#stream').textContent = on ? '◉ стример включён' : '◉ режим стримера';
  if (prefs) prefs.stream = on;
  if (save) call('set_setting', {key: 'stream', value: on}).catch(fail);
}
call('settings').then(found => { prefs = found; setStream(found.stream, false); }).catch(() => {});
const SECTIONS = [['data', 'Данные и git'], ['spaces', 'Пространства'], ['behavior', 'Поведение'], ['tags', 'Теги'], ['icons', 'Значки в панели'], ['keys', 'Клавиши']];
let section = 'data', prefs = null, switches = null, barIcons = null;
function settingsPage() {
  if (section === 'spaces') return spacesSettings();
  if (section === 'behavior') return behaviorSettings();
  if (section === 'icons') return iconSettings();
  if (section === 'tags') return tagSettings();
  if (section === 'keys') {
    return h('div.scroll', null, h('div.block.narrow', null, h('h4', null, 'клавиши'),
      KEYS.map(([key, what]) => h('div.row', null, h('span.chip', null, key), h('span.muted', null, what)))));
  }
  return dataSettings();
}
// значки в панели: замена иконки у каждого приложения из трея; waybar перечитывает файл сам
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
function behaviorSettings() {
  if (!prefs) call('settings').then(found => { prefs = found; if (page === 'settings') renderPage(); }).catch(fail);
  if (!switches) call('controls').then(found => { switches = found.toggles; if (page === 'settings') renderPage(); }).catch(fail);
  if (!prefs) return h('p.muted', null, 'Чтение…');
  const set = async (key, value) => {
    try { await call('set_setting', {key, value}); prefs[key] = value; renderPage(); }
    catch (error) { fail(error); }
  };
  const check = (on, change) => {
    const box = h('input', {type: 'checkbox', checked: on});
    box.onchange = () => change(box.checked);
    return box;
  };
  const line = (title, what, control) => h('div.line', null,
    h('div.row', null, h('b.grow', null, title), control), what ? h('span.muted', null, what) : null);
  const system = ['Авто-яркость', 'Не беспокоить', 'Не засыпать'].map(name => switches?.find(t => t.name === name)).filter(Boolean);
  return h('div.scroll', null, h('div.two', null,
    h('div.block.look', null, h('h4', null, 'стол'),
      line('Размер интерфейса', 'крупнее или мельче всё на столе', h('div.row', null, prefs.zooms.map(z =>
        h('button' + (z === prefs.zoom ? '.main' : '.soft'), {onclick: () => set('zoom', z)}, Math.round(z * 100) + '%')))),
      line('Всплывающие уведомления', 'просроченные задачи, батарея, диск', check(prefs.notify, on => set('notify', on)))),
    h('div.block', null, h('h4', null, 'система'),
      system.map(t => line(t.name, '', check(t.on, on => { t.on = on; call('control_toggle', {name: t.name, on}).catch(fail); }))),
      switches ? null : h('p.muted', null, 'Чтение…'))));
}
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

// --- страницы
const PAGES = {overview: canvas, tasks: tasksPage, notes: notesPage, wish: wishPage, settings: settingsPage, search: searchPage};
const TITLES = {wish: 'Вишлист', settings: 'Настройки', system: 'Система', search: 'Поиск'};
const TABS = [['overview', 'Обзор'], ['tasks', 'Задачи'], ['notes', 'Заметки'],
  ['projects', 'Проекты'], ['servers', 'Сервера'], ['work', 'Часы и счета'], ['debts', 'Долги']];
function show(name) { flush(); page = name; editing = false; render(); }
function renderPage() {
  const places = ['#canvas', '#page > .scroll'].map(s => [s, $(s)?.scrollLeft, $(s)?.scrollTop]);
  if (page !== 'tasks') editingColumns = false;
  if (page !== 'overview') $('#quick .tools')?.remove();
  document.body.dataset.view = page;
  $('#page').replaceChildren(PAGES[page]());
  for (const [selector, left, top] of places) if ($(selector)) [$(selector).scrollLeft, $(selector).scrollTop] = [left || 0, top || 0];
}
function render() {
  const current = data.spaces.find(s => s.id === data.space);
  $('#spaces').replaceChildren(...data.spaces.map(space => {
    const dot = h('span.dot');
    dot.style.background = space.color;
    return h('button' + (space.id === data.space ? '.on' : ''), {onclick: () => {
      flush();
      noteName = null;
      if (['wish', 'system', 'settings', 'search'].includes(page)) page = 'overview';
      load(space.id).catch(fail);
    }}, dot, space.name, h('span.count', null, space.open || ''));
  }));
  $('#title').textContent = TITLES[page] || current.name;
  // у настроек свои вкладки; у прочих общих разделов вкладок пространства нет
  const tabs = page === 'settings' ? SECTIONS : ['wish', 'system', 'search'].includes(page) ? [] : TABS;
  const open = page === 'settings' ? section : page;
  $('#tabs').hidden = !tabs.length;
  $('#tabs').replaceChildren(...tabs.map(([key, name]) => h('button' + (key === open ? '.on' : ''), {
    onclick: () => { if (page !== 'settings') return show(key); section = key; prefs = switches = null; render(); }}, name)));
  for (const node of document.querySelectorAll('aside .common button')) {
    node.classList.toggle('on', node.dataset.page === page || (page === 'search' && node.dataset.act === 'search'));
  }
  $('#quick').hidden = !['overview', 'tasks', 'wish'].includes(page);
  renderPage();
  renderUrgent();
}

// «!название» — заметка, «*монитор 30000» — вишлист, остальное — дело
$('#quick').onsubmit = event => {
  event.preventDefault();
  const input = $('#quick input');
  const text = input.value.trim();
  if (!text) return;
  let done;
  if (text.startsWith('!')) done = act('add_note', inSpace({title: text.slice(1)}));
  else if (text.startsWith('*')) {
    let title = text.slice(1).trim().replace(/^хочу\s+/i, '');
    const wishTags = inlineTags(title);
    title = title.replace(/(?:^|\s)#[\p{L}\d_-]+/gu, '').trim();
    const price = title.match(/\s(\d[\d ]*(?:[.,]\d{1,2})?)\s*(₽|р|руб|\$|€|usd|eur)?$/i);
    if (price) title = title.slice(0, price.index);
    done = act('add_wish', {title, price: price ? parseFloat(price[1].replace(/ /g, '').replace(',', '.')) : 0,
      currency: CUR[(price?.[2] || '').toLowerCase()] || '₽', tags: wishTags,
      kind: KIND[wishFilter] && page === 'wish' ? wishFilter : 'thing'});
  } else done = act('add_task', inSpace({text}));
  done.then(result => { if (result !== undefined) input.value = ''; });
};

document.addEventListener('click', event => {
  const button = event.target.closest('[data-page], [data-act]');
  if (!button) return;
  if (button.dataset.page) show(button.dataset.page);
  else if (button.dataset.act === 'calendar') {
    const now = new Date();
    calendar(now.getFullYear(), now.getMonth(), dayKey(now));
  }
  else if (button.dataset.act === 'push') push();
  else if (button.dataset.act === 'search') search();
  else if (button.dataset.act === 'tray') openTray();
  else if (button.dataset.act === 'lower') call('lower').catch(fail);
  else if (button.dataset.act === 'quiet') $('#quiet').hidden = false;
  else if (button.dataset.act === 'stream') setStream(!document.body.classList.contains('stream'));
  else if (button.dataset.act === 'new-space') {
    const name = h('input', {placeholder: 'название: клиент, проект, личное'});
    const add = async () => {
      closeModal();
      try {
        const space = await call('add_space', {name: name.value});
        page = 'overview';
        await load(space.id);
      } catch (error) { fail(error); }
    };
    modal(field('новое пространство', name), h('div.row', null,
      h('button', {onclick: closeModal}, 'отмена'), h('button.main', {onclick: add}, 'создать')));
    name.focus();
  }
});
$('#quiet').onclick = () => { $('#quiet').hidden = true; };
$('#modal').onpointerdown = event => { if (event.target.id === 'modal') closeModal(); };

document.addEventListener('keydown', event => {
  const typing = event.target.matches('input, textarea');
  // по месту клавиши (любая раскладка) или по букве
  const key = letter => event.code === 'Key' + letter.toUpperCase() || event.key.toLowerCase() === letter;
  if (event.key === 'Enter' && !$('#modal').hidden && event.target.matches('#modal input, #modal select')) {
    const main = $('#modal .row .main');
    if (main) { event.preventDefault(); main.click(); }
  } else if (event.ctrlKey && event.shiftKey && key('s')) { event.preventDefault(); setStream(!document.body.classList.contains('stream')); }
  else if (event.ctrlKey && key('k')) { event.preventDefault(); search(); }
  else if (event.key === 'Escape') {
    // Esc закрывает окно и сразу опускает поднятый стол
    call('lower').catch(fail);
    if (trayOpen) { closeTray(); return; }
    if (page === 'search' && $('#modal').hidden) show(back);
    closeModal();
    $('#quiet').hidden = true;
  }
  else if (event.ctrlKey && key('v') && $('#modal').hidden) {
    if (page === 'notes' && noteName) {
      // в редакторе обычная вставка текста остаётся; перехватываем только картинку
      call('clipboard').then(image => image && insertImage(image)).catch(fail);
    } else if (page === 'overview' && !typing) {
      call('clipboard').then(image => image ? addSticker(image) : toast('В буфере нет картинки', true)).catch(fail);
    } else if (page === 'wish' && !typing) {
      call('clipboard').then(image => image ? addWish(image) : toast('В буфере нет картинки', true)).catch(fail);
    }
  }
});

// перетащенные файлы картинок
document.addEventListener('dragover', event => { event.preventDefault(); document.body.classList.add('dragging'); });
document.addEventListener('dragleave', event => { if (!event.relatedTarget) document.body.classList.remove('dragging'); });
document.addEventListener('drop', event => {
  event.preventDefault();
  document.body.classList.remove('dragging');
  if (!['wish', 'notes', 'overview'].includes(page)) return toast('Картинки кладутся на холст, в вишлист или в заметку', true);
  const files = [...event.dataTransfer.files].filter(f => f.type.startsWith('image/'));
  if (!files.length) return toast('Перетащите файл картинки (или Ctrl+V)', true);
  for (const file of files) {
    const reader = new FileReader();
    reader.onload = () => {
      const base64 = reader.result.split(',')[1];
      if (page === 'notes') insertImage(base64);
      else if (page === 'overview') addSticker(base64);
      else addWish(base64, files.length > 1 ? file.name.replace(/\.\w+$/, '') : '');
    };
    reader.readAsDataURL(file);
  }
});

tick();
setInterval(tick, 10000);
// другие программы и «забрать» меняют файлы: перечитываем, пока человек ничего не печатает
window.addEventListener('focus', reload);
// размер окна или масштаб изменился: холст раскладывается заново
let resizing = 0;
window.addEventListener('resize', () => { clearTimeout(resizing); resizing = setTimeout(() => { if (page === 'overview') reload(); }, 300); });
// пока человек печатает или тащит, холст под руками не перерисовываем
function reload() {
  if (data && !dragging && !pending && !editing && $('#modal').hidden
      && !document.activeElement.matches('input, textarea')) load().catch(fail);
}
window.desk = {fakeTray: items => { tray = items; drawTray(); }, reload, raised: up => { $('#lower').hidden = !up; if (!up) { closeModal(); closeTray(); if (page === 'search') show(back); } }, call, show, load: () => load(), get data() { return data; }, flush, search,
  h, act, fail, toast, modal, closeModal, field, dayKey, money, PAGES, renderPage, refreshAlerts, tagChips, knownTags, parseTags, tagText, tagSuggest, openTag,
  get page() { return page; }};
setInterval(refreshAlerts, 10000);
setInterval(refreshTray, 5000);
// страницы из pages.js регистрируются сразу после этого файла
setTimeout(() => load().then(() => { tick(); refreshAlerts(); refreshTray(); }).catch(fail));
}());
