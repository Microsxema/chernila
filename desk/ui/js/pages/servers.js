'use strict';
// Серверы и туннели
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
