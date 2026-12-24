'use strict';
// Настройки: режим отладки и журнал
const logView = {level: 'debug', query: '', lines: 300, follow: true};
const LOG_LEVELS = [['debug', 'всё'], ['info', 'события и выше'], ['warn', 'предупреждения и ошибки'], ['error', 'только ошибки']];
function debugSettings() {
  if (!prefs) {
    call('settings').then(found => { prefs = found; if (page === 'settings') renderPage(); }).catch(fail);
    return h('p.muted', null, 'Чтение…');
  }
  const view = h('div.log', {tabIndex: 0});
  const info = h('span.muted');
  let first = true, asking = false;
  const ask = () => ({lines: logView.lines, level: logView.level, query: logView.query});
  const refresh = async () => {
    if (asking) return;
    asking = true;
    try {
      const got = await call('log_read', ask());
      const stick = first || view.scrollTop + view.clientHeight >= view.scrollHeight - 40;
      view.replaceChildren(...got.entries.map(e => h('div.' + e.level, null, e.text)));
      if (!got.entries.length) view.replaceChildren(h('p.muted', null, 'Записей нет.'));
      info.textContent = `показано ${got.shown} из ${got.total} · ${got.size} · ${got.path}`;
      if (stick) view.scrollTop = view.scrollHeight;
      first = false;
    } catch (error) { fail(error); } finally { asking = false; }
  };
  const select = (options, value, change) => {
    const node = h('select', null, options.map(([v, name]) => h('option', {value: v}, name)));
    node.value = value;
    node.onchange = () => { change(node.value); refresh(); };
    return node;
  };
  const toggle = h('input', {type: 'checkbox', checked: prefs.debug});
  toggle.onchange = async () => {
    try {
      await call('set_setting', {key: 'debug', value: toggle.checked});
      prefs.debug = debugOn = toggle.checked;
      toast(toggle.checked ? 'Режим отладки включён' : 'Режим отладки выключен');
      refresh();
    } catch (error) { toggle.checked = !toggle.checked; fail(error); }
  };
  const query = h('input', {placeholder: 'поиск по журналу', value: logView.query, spellcheck: false});
  let typing = 0;
  query.oninput = () => { logView.query = query.value; clearTimeout(typing); typing = setTimeout(refresh, 250); };
  const follow = h('input', {type: 'checkbox', checked: logView.follow});
  follow.onchange = () => { logView.follow = follow.checked; };
  const timer = setInterval(() => {
    if (!view.isConnected) return clearInterval(timer);
    if (logView.follow && !document.hidden) refresh();
  }, 2000);
  refresh();
  return h('div.scroll', null, h('div.block.debugpage', null,
    h('h4', null, 'отладка и журнал'),
    h('div.line', null,
      h('div.row', null, h('b.grow', null, 'Режим отладки'), toggle),
      h('span.muted', null, 'Пишет в журнал каждый запрос интерфейса с временем выполнения, команды системы, записи на диск и действия на экране. '
        + 'Включайте, чтобы найти причину, потом выключайте: файл растёт быстрее. Ошибки и медленные запросы пишутся всегда.'),
      h('span.muted', null, 'В журнале могут быть названия задач, адреса серверов и имена. Длинные тексты сокращаются, картинки и секреты не пишутся, '
        + 'но перед отправкой журнала кому-либо просмотрите его.')),
    h('div.row.logbar', null,
      select(LOG_LEVELS, logView.level, v => { logView.level = v; }),
      select([[100, '100 записей'], [300, '300 записей'], [1000, '1000 записей'], [3000, '3000 записей']], logView.lines, v => { logView.lines = Number(v); }),
      query,
      h('label.check', null, follow, 'следить'),
      h('button', {onclick: refresh}, 'обновить'),
      h('button', {onclick: () => call('log_copy', ask()).then(n => toast(`Скопировано записей: ${n}`)).catch(fail)}, 'копировать'),
      sure('очистить', 'точно очистить?', () => call('log_clear').then(() => { first = true; refresh(); }).catch(fail))),
    view, info));
}
