'use strict';
// Карточки на холсте: сервер, туннель, проект, контора и панели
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
