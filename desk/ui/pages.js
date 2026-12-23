'use strict';
// Проекты, серверы и туннели, часы и счета, система.
(function () {
const desk = window.desk;
const {h, call, fail, toast, modal, closeModal, tagChips, tagText, tagSuggest} = desk;

const cache = {};          // последнее прочитанное, чтобы страница не мигала
const draft = {};          // набранное в полях переживает перерисовку
const checked = {};        // сервер -> итог последней проверки

// страница: сразу рисует то, что помнит, и дочитывает свежее
function page(name, method, view) {
  const root = h('div.scroll', {id: 'x-' + name});
  const draw = () => {
    if (cache[name]) root.replaceChildren(view(cache[name]));
    else root.replaceChildren(h('p.muted', null, 'Чтение…'));
  };
  draw();
  call(method).then(found => {
    cache[name] = found;
    if (root.isConnected && !busy(root)) keepScroll(root, draw);
  }).catch(fail);
  return root;
}
const busy = root => root.contains(document.activeElement) && document.activeElement.matches('input, select');
function keepScroll(root, draw) {
  const at = root.scrollTop;
  draw();
  root.scrollTop = at;
}
// действие и перерисовка текущей страницы
async function run(method, args, message) {
  try {
    const result = await call(method, args);
    if (message) toast(message);
    document.activeElement?.blur();
    desk.renderPage();
    desk.refreshAlerts();
    return result === null ? true : result;
  } catch (error) {
    fail(error);
    return undefined;
  }
}
function input(key, placeholder, onEnter) {
  const node = h('input', {value: draft[key] || '', placeholder, id: 'f-' + key.replace(/\W/g, '-'), spellcheck: false});
  node.oninput = () => { draft[key] = node.value; };
  if (onEnter) node.onkeydown = e => { if (e.key === 'Enter') { e.preventDefault(); onEnter(); } };
  return node;
}
const clear = (...keys) => keys.forEach(k => { delete draft[k]; });
// поле «теги» (набранное живёт в draft) с подсказками-чипами известных тегов
function tagInput(key, onEnter) {
  const field = input(key, 'теги: #проект #клиент', onEnter);
  const hints = tagSuggest(() => draft[key] || '', value => { draft[key] = value; field.value = value; }, 8);
  field.addEventListener('input', hints.draw);
  return h('div.tagfield', null, field, hints.row);
}
// опасное срабатывает со второго нажатия
function sure(text, question, action) {
  const node = h('button', null, text);
  node.onclick = () => {
    if (node.textContent === question) return action();
    node.textContent = question;
    setTimeout(() => { node.textContent = text; }, 3000);
  };
  return node;
}
const button = (text, onclick, cls) => h('button' + (cls ? '.' + cls : ''), {onclick}, text);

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

// --- серверы и туннели
let editingServer = '', editingTunnel = '', tunnelOpen = false, serverOpen = false;
const KINDS = {L: '-L  порт сервера к себе', R: '-R  свой порт на сервер', D: '-D  SOCKS-прокси'};

let showHidden = false;
function serversView(data) {
  const saveServer = async () => {
    const done = await run('server_save', {name: draft.sname || '', server: draft.saddr || '',
      note: draft.snote || '', old: editingServer, tags: draft.stags || ''});
    if (done) { closeServer(); desk.renderPage(); }
  };
  const saveTunnel = async () => {
    const done = await run('tunnel_save', {name: draft.tname || '', note: draft.tnote || '', server: draft.tserver || '',
      port: draft.tport || '', target: draft.ttarget || '', kind: draft.tkind || 'L', old: editingTunnel, tags: draft.ttags || ''});
    if (done) { closeTunnel(); desk.renderPage(); }
  };
  const closeServer = () => { serverOpen = false; editingServer = ''; clear('sname', 'saddr', 'snote', 'stags'); };
  const closeTunnel = () => { tunnelOpen = false; editingTunnel = ''; clear('tname', 'tnote', 'tserver', 'tport', 'ttarget', 'tkind', 'ttags'); };
  const openTunnel = values => {
    closeTunnel();
    tunnelOpen = true;
    Object.assign(draft, values);
    desk.renderPage();
  };
  // вставленная целиком команда ssh раскладывается по полям
  const fromCommand = async node => {
    try {
      const found = await call('tunnel_parse', {text: node.value});
      if (!found) return;
      Object.assign(draft, {tkind: found.kind, tserver: found.server, tport: found.port, ttarget: found.target});
      draft.tname = node.id === 'f-tname' ? `порт ${found.port}` : draft.tname || `порт ${found.port}`;
      if (found.skipped) toast(found.skipped + ' не перенесены: пропишите в ~/.ssh/config', true);
      node.blur();
      desk.renderPage();
    } catch (error) { fail(error); }
  };
  const tname = input('tname', 'название или команда ssh целиком', saveTunnel);
  tname.onchange = () => fromCommand(tname);
  const kind = h('select', null, Object.entries(KINDS).map(([v, n]) => h('option', {value: v}, n)));
  kind.value = draft.tkind || 'L';
  kind.onchange = () => { draft.tkind = kind.value; };

  const serverForm = () => h('div.line', null,
    h('div.form', null, input('sname', 'название', saveServer), input('saddr', 'user@host или ssh -p 22 …', saveServer),
      input('snote', 'описание', saveServer)),
    h('div.form', null, tagInput('stags', saveServer)),
    h('div.row', null, button('сохранить', saveServer, 'main'),
      button('отмена', () => { closeServer(); desk.renderPage(); })));
  const tunnelForm = () => h('div.line', null,
    h('div.form', null, tname, input('tnote', 'описание: зачем нужен', saveTunnel)),
    h('div.form', null, kind, input('tserver', 'сервер: user@host', saveTunnel)),
    h('div.form', null, input('tport', 'порт: 5433', saveTunnel), input('ttarget', 'куда: localhost:5432', saveTunnel)),
    h('div.form', null, tagInput('ttags', saveTunnel)),
    h('div.row', null, button('сохранить', saveTunnel, 'main'),
      button('отмена', () => { closeTunnel(); desk.renderPage(); })));
  const serverRow = s => {
    const check = checked[s.server];
    return h('div.line.server.host', null,
      h('div', null, h('b', null, s.name), s.server !== s.name ? h('span.muted', null, s.server) : null, ...tagChips(s.tags)),
      h('div', null, h('span.muted', null, s.note), check ? h(`span.${check.state}-state`, null, check.text) : null),
      h('div.row', null,
        button('подключиться', () => run('server_connect', {server: s.server}), 'main'),
        button('проверить', async () => {
          checked[s.server] = {state: 'wait', text: 'проверяю…'};
          desk.renderPage();
          try { checked[s.server] = await call('server_check', {server: s.server}); }
          catch (error) { delete checked[s.server]; fail(error); }
          if (desk.page === 'servers') desk.renderPage();
        }),
        button('туннель', () => openTunnel({tserver: s.server})),
        button('копировать', () => run('copy', {text: s.command}, 'Скопировано')),
        button('изм.', () => {
          closeServer();
          serverOpen = true;
          editingServer = s.server;
          Object.assign(draft, {sname: s.name, saddr: s.server, snote: s.own ? s.note : '', stags: tagText(s.tags)});
          desk.renderPage();
        }),
        s.own ? sure('×', 'удалить?', () => run('server_remove', {server: s.server, name: s.name}))
          : sure('убрать', 'убрать из списка?', () => run('server_hide', {server: s.server}))));
  };
  const tunnelRow = t => {
    const up = t.state === 'on' || t.state === 'wait';
    return h('div.line.tunnel.host', null,
      h('div.name', null,
        h('button.switch' + (up ? '.on' : ''), {title: up ? 'выключить' : 'включить',
          onclick: () => run('tunnel_toggle', {id: t.id})}),
        h('div', null, h('b', null, t.name), h('span.muted', null, t.describe), ...tagChips(t.tags))),
      h('div', null, h('span.muted', null, t.note), h(`span.${t.state}-state`, null, t.text)),
      h('div.row', null,
        t.state === 'error' ? button('в терминале', () => run('tunnel_terminal', {id: t.id})) : null,
        button('изм.', () => {
          openTunnel({tname: t.name, tnote: t.note, tserver: t.server, tport: t.port, ttarget: t.target, tkind: t.kind, ttags: tagText(t.tags)});
          editingTunnel = t.id;
        }),
        button('копировать', () => run('copy', {text: t.command}, 'Скопировано')),
        sure('×', 'удалить?', () => run('tunnel_remove', {id: t.id}))));
  };
  return h('div.hosts', null,
    h('div.block', null,
      h('div.row.section-head', null, h('h4', null, `сервера · ${data.servers.length}`),
        button('+ сервер', () => { closeServer(); serverOpen = true; desk.renderPage(); }, 'soft')),
      serverOpen ? serverForm() : null,
      data.servers.map(serverRow),
      data.servers.length || serverOpen ? null : h('p.muted', null, 'Серверов нет: нажмите «+ сервер».'),
      data.hidden.length ? h('div.row', null,
        button(showHidden ? 'скрыть список убранных' : `убранные из ~/.ssh/config · ${data.hidden.length}`, () => { showHidden = !showHidden; desk.renderPage(); }, 'soft')) : null,
      showHidden ? data.hidden.map(s => h('div.line.host', null, h('b', null, s.name),
        h('div.row', null, button('вернуть', () => run('server_unhide', {server: s.server}), 'soft')))) : null),
    h('div.block', null,
      h('div.row.section-head', null, h('h4', null, `туннели · ${data.tunnels.length}`),
        button('+ туннель', () => openTunnel({}), 'soft')),
      tunnelOpen ? tunnelForm() : null,
      data.tunnels.map(tunnelRow),
      data.tunnels.length || tunnelOpen ? null : h('p.muted', null, 'Пусто.')));
}

// --- часы и счета
let client = '';
const sum = (value, currency) => `${Number(value.toFixed(2)).toLocaleString('ru-RU')} ${currency}`;
const hhmm = value => { const m = Math.round(value * 60); return `${Math.floor(m / 60)}:${String(m % 60).padStart(2, '0')}`; };
const short = iso => iso.slice(8, 10) + '.' + iso.slice(5, 7);

function workView(data) {
  const active = data.running;
  if (!data.clients.some(c => c.id === client)) client = active?.client || data.clients[0]?.id || '';
  const c = data.clients.find(x => x.id === client);
  const addClient = async () => {
    const key = await run('client_add', {text: `${(draft.cname || '').trim()} ${(draft.crate || '').trim()}`.trim()});
    if (key) { client = key; clear('cname', 'crate'); desk.renderPage(); }
  };
  const list = h('div.block', null, h('h4', null, 'клиенты'),
    h('div.list', null, data.clients.map(x => button((active?.client === x.id ? '● ' : '') + x.name,
      () => { client = x.id; desk.renderPage(); }, x.id === client ? 'on' : ''))),
    h('div.form', null, input('cname', 'название клиента', addClient), input('crate', 'ставка в час: 2000 ₽', addClient)),
    button('добавить клиента', addClient, 'soft'));
  if (!c) {
    return h('div.split', null, list, h('div.block', null, h('h4', null, 'учёт часов'),
      h('p.muted', null, 'Клиентов пока нет. Введите название и ставку за час, затем запускайте таймер или записывайте часы вручную. По отработанным часам выставляются счета.')));
  }
  const start = async () => { if (await run('timer_start', {client, note: draft.note || ''})) { clear('note'); desk.renderPage(); } };
  const log = async () => { if (await run('hours_log', {client, text: draft.note || ''})) { clear('note'); desk.renderPage(); } };
  const entries = data.entries.filter(e => e.client === c.id).slice(0, 14);
  const bills = data.invoices.filter(i => i.client === c.id).slice(0, 8);
  return h('div.split', null, list, h('div.block', null,
    h('div.row', null, h('b', null, c.name), ...tagChips([c.tag]),
      h('span.grow.muted', null, sum(c.rate, c.currency) + '/ч'),
      c.used ? null : sure('убрать', 'точно убрать?', () => run('client_remove', {client: c.id}))),
    h('div.row', null,
      h('span', null, `этот месяц ${hhmm(c.month_hours)} · ${sum(c.month_sum, c.currency)}`),
      h('span.muted', null, `без счёта ${hhmm(c.open_hours)} · ${sum(c.open_sum, c.currency)}`),
      h('span.muted', null, `ожидает оплаты ${sum(c.waiting, c.currency)}`)),
    h('div.form', null, input('note', 'над чем работа #тег   ·   задним числом: 1.5 встреча', start),
      active?.client === c.id ? button(`■ стоп  ${active.spent}`, () => run('timer_stop'), 'main') : button('▶ начать', start, 'main'),
      button('+ часы', log, 'soft'),
      button('выставить счёт', () => run('invoice', {client: c.id}, 'Счёт сохранён'), 'soft')),
    entries.length ? h('h4', null, 'часы') : null,
    entries.map(e => h('div.line', null, h('div.row', null, h('span.muted', null, short(e.start)), h('b', null, e.spent),
      h('span.grow', null, e.note || 'работа'),
      h('span.muted', null, !e.end ? 'идёт' : e.invoice ? 'в счёте' : ''),
      e.invoice ? null : sure('×', 'стереть?', () => run('entry_remove', {id: e.id}))))),
    bills.length ? h('h4', null, 'счета') : null,
    bills.map(i => h('div.line', null, h('div.row', null, h('span.muted', null, short(i.date)),
      h('b', null, sum(i.sum, i.currency)),
      h('span.grow.muted', null, `${i.hours} ч · ` + (i.paid ? `оплачен ${short(i.paid)}` : 'ожидает оплаты')),
      button('открыть', () => run('invoice_open', {id: i.id})),
      i.paid ? null : button('оплачен', () => run('invoice_paid', {id: i.id}), 'main'),
      i.paid ? null : sure('отменить', 'точно отменить?', () => run('invoice_cancel', {id: i.id})))))));
}

// --- система: процессы и переключатели
let order = 'cpu', armed = '';
const size = v => v >= 2 ** 30 ? (v / 2 ** 30).toFixed(1) + ' ГБ' : Math.round(v / 2 ** 20) + ' МБ';

function processView(data) {
  const meter = (name, share, text) => {
    const bar = h('i');
    bar.style.width = Math.min(100, share * 100) + '%';
    return h('div', null, h('div.row', null, h('span.grow', null, name), h('span.muted', null, text)), h('div.meter', null, bar));
  };
  const groups = [...data.groups].sort((a, b) => b[order] - a[order]).slice(0, 22);
  return h('div.block', null,
    meter('процессор', data.cpu / 100, Math.round(data.cpu) + '%'),
    meter('память', data.used / data.total, `${size(data.used)} / ${size(data.total)}`),
    h('div.row', null,
      button('по процессору', () => { order = 'cpu'; desk.renderPage(); }, order === 'cpu' ? 'main' : 'soft'),
      button('по памяти', () => { order = 'memory'; desk.renderPage(); }, order === 'memory' ? 'main' : 'soft'),
      h('span.grow'), button('btop', () => run('monitor'), 'soft')),
    groups.map(g => h('div.proc', null, h('span', null, g.name + (g.count > 1 ? `  ×${g.count}` : '')),
      h('span.num', null, g.cpu.toFixed(1) + '%'), h('span.num', null, size(g.memory)),
      g.keep ? h('span') : button(armed === g.name ? 'завершить?' : '×', () => {
        if (armed !== g.name) {
          armed = g.name;
          desk.renderPage();
          setTimeout(() => { armed = ''; }, 4000);
          return;
        }
        armed = '';
        run('end_process', {name: g.name});
      }))));
}

function controlsView(data) {
  return h('div.block', null, h('h4', null, 'переключатели'),
    data.toggles.map(t => {
      const box = h('input', {type: 'checkbox', checked: t.on});
      box.onchange = () => { t.on = box.checked; call('control_toggle', {name: t.name, on: box.checked}).catch(fail); };
      return h('div.row', null, h('span.grow', null, t.name), box);
    }),
    data.sliders.filter(s => s.value !== null).map(s => {
      const label = h('span.muted', null, s.value + '%');
      const range = h('input', {type: 'range', min: s.low, max: 100, value: s.value});
      range.oninput = () => {
        s.value = Number(range.value);
        label.textContent = range.value + '%';
        call('control_slide', {name: s.name, value: s.value}).catch(fail);
      };
      return h('div', null, h('div.row', null, h('span.grow', null, s.name), label), range);
    }),
    h('h4', null, data.music[0] || 'ничего не воспроизводится'),
    data.music[1] ? h('span.muted', null, data.music[1]) : null,
    h('div.row', null, [['⏮', 'previous'], ['⏯', 'play-pause'], ['⏭', 'next']]
      .map(([sign, action]) => button(sign, () => call('media', {action}).catch(fail), 'soft'))),
    data.launchers.length ? h('h4', null, 'запустить') : null,
    h('div.row', null, data.launchers.map(name => button(name, () => run('launch', {name}), 'soft'))));
}

// --- карточки на холсте: сервер, туннель, проект, контора и панели целиком
const PIN_CALL = {server: 'servers', tunnel: 'servers', servers: 'servers', tunnels: 'servers', project: 'projects',
  projects: 'projects', client: 'work', system: 'processes', controls: 'controls'};
const live = new Set();    // карточки на холсте, которые обновляются сами
const fresh = {};          // последнее прочитанное для карточек

async function pinAct(method, args, message) {
  try {
    await call(method, args);
    if (message) toast(message);
    await pinRefresh();
    desk.refreshAlerts();
  } catch (error) { fail(error); }
}
const pinSwitch = (on, title, onclick) => h('button.switch' + (on ? '.on' : ''), {title, onclick});
const lost = what => h('p.muted', null, what + ' не найдено: удалите карточку (×).');
const PIN_VIEW = {
  server(data, pin) {
    const s = data.servers.find(x => x.server === pin.ref);
    if (!s) return lost('Сервера');
    const check = checked[s.server];
    return h('div.pin', null, h('span.muted', null, s.server), s.note ? h('span.muted', null, s.note) : null,
      check ? h(`span.${check.state}-state`, null, check.text) : null,
      h('div.row', null,
        button('подключиться', () => pinAct('server_connect', {server: s.server}), 'main'),
        button('проверить', async () => {
          checked[s.server] = {state: 'wait', text: 'проверяю…'};
          pinRedraw();
          try { checked[s.server] = await call('server_check', {server: s.server}); } catch (error) { delete checked[s.server]; fail(error); }
          pinRedraw();
        }),
        button('копировать', () => pinAct('copy', {text: s.command}, 'Скопировано'))));
  },
  tunnel(data, pin) {
    const t = data.tunnels.find(x => x.id === pin.ref);
    if (!t) return lost('Туннеля');
    const up = t.state === 'on' || t.state === 'wait';
    return h('div.pin', null,
      h('div.row', null, pinSwitch(up, up ? 'выключить' : 'включить', () => pinAct('tunnel_toggle', {id: t.id})),
        h(`span.${t.state}-state`, null, t.text)),
      h('span.muted', null, t.describe), t.note ? h('span.muted', null, t.note) : null,
      t.state === 'error' ? h('div.row', null, button('в терминале', () => pinAct('tunnel_terminal', {id: t.id}))) : null);
  },
  servers: data => h('div.pin', null, data.servers.map(s => h('div.row.item', null,
    h('b.grow', null, s.name),
    button('подключиться', () => pinAct('server_connect', {server: s.server}), 'soft')))),
  tunnels: data => h('div.pin', null, data.tunnels.length ? data.tunnels.map(t => h('div.row.item', null,
    pinSwitch(t.state === 'on' || t.state === 'wait', t.state === 'on' ? 'выключить' : 'включить', () => pinAct('tunnel_toggle', {id: t.id})),
    h('b.grow', null, t.name), h(`span.${t.state}-state`, null, t.state === 'on' ? 'работает' : t.state === 'error' ? 'ошибка' : '')))
    : h('p.muted', null, 'Туннелей нет.')),
  project(data, pin) {
    const p = data.items.find(x => x.path === pin.ref);
    if (!p) return lost('Проекта');
    return h('div.pin', null, h('span.muted', null, p.short),
      p.exists ? h('div.row', null, data.apps.map(a => button(APP[a], () => pinAct('project_open', {path: p.path, what: a}, 'Открываю ' + APP[a]),
        a === 'webstorm' ? 'main' : ''))) : h('span.error-state', null, 'папки больше нет'));
  },
  projects: data => h('div.pin', null, data.items.map(p => h('div.row.item', null, h('b.grow', null, p.name),
    ...data.apps.slice(0, 3).map(a => button(APP[a], () => pinAct('project_open', {path: p.path, what: a}, 'Открываю ' + APP[a]), 'soft'))))),
  client(data, pin) {
    const c = data.clients.find(x => x.id === pin.ref);
    if (!c) return lost('Клиенты');
    const mine = data.running?.client === c.id;
    return h('div.pin', null, h('span', null, `этот месяц ${hhmm(c.month_hours)} · ${sum(c.month_sum, c.currency)}`),
      h('span.muted', null, `без счёта ${hhmm(c.open_hours)} · ждём оплату ${sum(c.waiting, c.currency)}`),
      h('div.row', null, mine ? button(`■ стоп  ${data.running.spent}`, () => pinAct('timer_stop'), 'main')
        : button('▶ начать', () => pinAct('timer_start', {client: c.id, note: ''}), 'main')));
  },
  system(data) {
    const meter = (name, share, text) => {
      const bar = h('i');
      bar.style.width = Math.min(100, share * 100) + '%';
      return h('div', null, h('div.row', null, h('span.grow', null, name), h('span.muted', null, text)), h('div.meter', null, bar));
    };
    return h('div.pin', null, meter('процессор', data.cpu / 100, Math.round(data.cpu) + '%'),
      meter('память', data.used / data.total, `${size(data.used)} / ${size(data.total)}`),
      [...data.groups].sort((a, b) => b.cpu - a.cpu).slice(0, 6).map(g => h('div.row.item', null,
        h('span.grow', null, g.name + (g.count > 1 ? `  ×${g.count}` : '')), h('span.muted', null, g.cpu.toFixed(1) + '%'))));
  },
  controls: data => h('div.pin', null,
    data.toggles.slice(0, 6).map(t => h('div.row.item', null, h('span.grow', null, t.name),
      pinSwitch(t.on, t.name, () => { t.on = !t.on; pinAct('control_toggle', {name: t.name, on: t.on}); }))),
    h('span.muted', null, data.music[0] || 'ничего не воспроизводится'),
    h('div.row', null, [['⏮', 'previous'], ['⏯', 'play-pause'], ['⏭', 'next']].map(([sign, action]) =>
      button(sign, () => call('media', {action}).catch(fail), 'soft')))),
};
function pinRedraw() {
  for (const entry of live) {
    if (!entry.root.isConnected) { live.delete(entry); continue; }
    const data = fresh[PIN_CALL[entry.pin.kind]];
    if (data) entry.root.replaceChildren(PIN_VIEW[entry.pin.kind](data, entry.pin));
  }
}
async function pinRefresh() {
  const methods = new Set([...live].filter(e => e.root.isConnected).map(e => PIN_CALL[e.pin.kind]));
  await Promise.all([...methods].map(async method => { fresh[method] = await call(method); }));
  pinRedraw();
}
desk.pinBody = pin => {
  const root = h('div.pinroot', null, h('p.muted', null, 'Чтение…'));
  live.add({root, pin});
  pinRefresh().catch(fail);
  return root;
};
const PANEL_NOTE = {servers: 'список со входом', tunnels: 'переключатели', projects: 'открыть в программе', system: 'процессор и память',
  controls: 'яркость, звук, плеер'};
// что предложить в выборе «+ карточка»
desk.pinChoices = async () => {
  const [ssh, proj, work] = await Promise.all([call('servers'), call('projects'), call('work')]);
  const groups = [
    ['панели', [['servers', 'все сервера'], ['tunnels', 'все туннели'], ['projects', 'все проекты'], ['system', 'система'],
      ['controls', 'переключатели']].map(([kind, title]) => ({kind, ref: '', title, note: PANEL_NOTE[kind]}))],
    ['сервера', ssh.servers.map(s => ({kind: 'server', ref: s.server, title: s.name, note: s.server !== s.name ? s.server : s.note}))],
    ['туннели', ssh.tunnels.map(t => ({kind: 'tunnel', ref: t.id, title: t.name, note: t.note || t.describe}))],
    ['проекты', proj.items.map(p => ({kind: 'project', ref: p.path, title: p.name, note: p.short}))],
    ['клиенты', work.clients.map(c => ({kind: 'client', ref: c.id, title: c.name, note: 'часы и таймер'}))]];
  return groups.filter(g => g[1].length);
};
// карточки на холсте обновляются сами, пока их не трогают
setInterval(() => {
  if (document.hidden || desk.page !== 'overview' || !live.size) return;
  if (document.querySelector('#canvas input:focus, #canvas textarea:focus') || !document.querySelector('#modal').hidden) return;
  pinRefresh().catch(() => {});
}, 3000);


// --- долги
const fmt = (value, currency) => `${Number(value.toFixed(2)).toLocaleString('ru-RU')} ${currency}`;
const panels = new Map();   // какая панель открыта у долга: pay | more | edit
function debtsView(items) {
  const add = async direction => {
    const done = await run('add_debt', {who: draft.dwho || '', amount: draft.damount || '', direction, note: draft.dnote || '', due: draft.ddue || '', tags: draft.dtags || ''});
    if (done) { clear('dwho', 'damount', 'dnote', 'ddue', 'dtags'); desk.renderPage(); }
  };
  const today = new Date().toISOString().slice(0, 10);
  const isLate = d => d.due && d.left > 0 && d.due < today;
  const open = items.filter(d => d.left > 0).sort((a, b) => (isLate(b) - isLate(a)) || b.left - a.left), closed = items.filter(d => d.left <= 0);
  const totals = direction => {
    const by = {};
    open.filter(d => d.direction === direction).forEach(d => { by[d.currency] = (by[d.currency] || 0) + d.left; });
    return Object.entries(by).map(([c, v]) => fmt(v, c)).join(' · ') || '—';
  };
  const row = d => {
    const mode = panels.get(d.id);
    const setMode = next => {
      panels.delete(d.id);
      if (next && next !== mode) panels.set(d.id, next);
      clear(...['pay', 'more', 'ew', 'ea', 'en', 'ed', 'et'].map(k => k + d.id));
      if (next === 'edit' && next !== mode) { draft['ew' + d.id] = d.who; draft['ea' + d.id] = `${d.amount} ${d.currency}`; draft['en' + d.id] = d.note; draft['ed' + d.id] = d.due; draft['et' + d.id] = tagText(d.tags); }
      desk.renderPage();
    };
    const finish = ok => { if (ok) setMode(null); };
    const pay = () => run('pay_debt', {debt: d.id, amount: draft['pay' + d.id] || ''}).then(finish);
    const more = () => run('more_debt', {debt: d.id, amount: draft['more' + d.id] || ''}).then(finish);
    const save = () => run('edit_debt', {debt: d.id, who: draft['ew' + d.id], amount: draft['ea' + d.id], note: draft['en' + d.id], due: draft['ed' + d.id], tags: draft['et' + d.id] || ''}).then(finish);
    const panel = {
      pay: () => h('div.form.dform', null, input('pay' + d.id, `сколько вернули (осталось ${fmt(d.left, d.currency)})`, pay),
        button('внести возврат', pay, 'main'), button('закрыть полностью', () => run('pay_debt', {debt: d.id, amount: String(d.left)}).then(finish), 'soft')),
      more: () => h('div.form.dform', null, input('more' + d.id, d.direction === 'out' ? 'сколько занял ещё' : 'сколько дал ещё', more), button('записать', more, 'main')),
      edit: () => h('div.form.dform', null, input('ew' + d.id, 'с кем', save), input('ea' + d.id, 'вся сумма долга', save), input('en' + d.id, 'примечание', save),
        input('ed' + d.id, 'вернуть до: 2027-01-31', save), tagInput('et' + d.id, save), button('сохранить', save, 'main'))
    }[mode];
    const late = isLate(d);
    const meta = [d.note, 'с ' + short(d.date), (d.more || []).length ? 'добавлено: ' + d.more.map(m => fmt(m.amount, d.currency) + ' ' + short(m.date)).join(', ') : '',
      d.due ? (late ? 'срок вышел ' : 'вернуть до ') + short(d.due) : ''].filter(Boolean).join(' · ');
    const tab = (key, text) => button(text, () => setMode(key), mode === key ? 'on' : '');
    return h('div.line.debt', null,
      h('div.row', null, h('b', null, d.who), ...tagChips(d.tags), h('span.grow.muted', null, meta),
        h('b', {style: late ? 'color: var(--red)' : ''}, fmt(d.left, d.currency)),
        h('span.muted', null, d.paid.length ? `из ${fmt(d.amount, d.currency)}` : '')),
      d.paid.length ? h('div.meter', null, h('i', {style: `width: ${Math.min(100, Math.round(100 * (d.amount - d.left) / d.amount))}%`})) : null,
      h('div.acts', null, d.left > 0 ? [tab('pay', 'вернули часть'), tab('more', d.direction === 'out' ? 'занял ещё' : 'дал ещё')] : h('span.muted', null, 'возвращён'),
        tab('edit', 'изменить'), h('span.grow'), sure('удалить', 'точно удалить?', () => run('delete_debt', {debt: d.id}))),
      panel ? panel() : null);
  };
  const group = (title, direction) => {
    const list = open.filter(d => d.direction === direction);
    return h('div.block', null, h('h4', null, title), list.length ? list.map(row) : h('p.muted', null, 'Нет записей.'));
  };
  const sum = (title, direction) => h('div.sum', null, h('span.muted', null, title), h('b', null, totals(direction)));
  return h('div.block', null,
    h('div.sums', null, sum('Я должен', 'out'), sum('Мне должны', 'in')),
    h('div.newdebt', null,
      h('div.form', null, input('dwho', 'с кем: имя или организация', () => add('out')), input('damount', 'сумма: 5000 ₽ или 30 $', () => add('out'))),
      h('div.form', null, input('dnote', 'примечание', () => add('out')), input('ddue', 'вернуть до: 2027-01-31', () => add('out')),
        button('я должен', () => add('out'), 'main'), button('мне должны', () => add('in'), 'alt')),
      h('div.form', null, tagInput('dtags', () => add('out')))),
    group('Я должен', 'out'), group('Мне должны', 'in'),
    closed.length ? h('h4', null, 'возвращённые') : null, closed.map(row));
}
desk.PAGES.debts = () => page('debts', 'debts', debtsView);
desk.PAGES.projects = () => page('projects', 'projects', projectsView);
desk.PAGES.servers = () => page('servers', 'servers', serversView);
desk.PAGES.work = () => page('work', 'work', workView);
desk.PAGES.system = () => h('div.scroll', null, h('div.two', null,
  page('processes', 'processes', processView), page('controls', 'controls', controlsView)));

// живые страницы перечитываются сами, пока в них не печатают
const LIVE = {servers: 3000, system: 3000, work: 30000};
let last = 0;
setInterval(() => {
  const every = LIVE[desk.page];
  if (!every || Date.now() - last < every || document.hidden) return;
  if (document.querySelector('#page input:focus, #page select:focus') || !document.querySelector('#modal').hidden || armed) return;
  last = Date.now();
  desk.renderPage();
}, 1000);
}());
