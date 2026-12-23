'use strict';
// Подключение страниц и обновление живых
desk.PAGES.debts = () => livePage('debts', 'debts', debtsView);
desk.PAGES.projects = () => livePage('projects', 'projects', projectsView);
desk.PAGES.servers = () => livePage('servers', 'servers', serversView);
desk.PAGES.work = () => livePage('work', 'work', workView);
desk.PAGES.system = () => h('div.scroll', null, h('div.two', null,
  livePage('processes', 'processes', processView), livePage('controls', 'controls', controlsView)));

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
