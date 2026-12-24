'use strict';
// Страницы, вкладки и перерисовка
// --- страницы
const PAGES = {overview: canvas, tasks: tasksPage, notes: notesPage, wish: wishPage, settings: settingsPage, search: searchPage};
const TITLES = {wish: 'Вишлист', settings: 'Настройки', system: 'Система', search: 'Поиск'};
const TABS = [['overview', 'Обзор'], ['tasks', 'Задачи'], ['notes', 'Заметки'],
  ['projects', 'Проекты'], ['servers', 'Сервера'], ['work', 'Часы и счета'], ['debts', 'Долги']];
function show(name) { flush(); logDebug('переход: ' + name); page = name; editing = false; render(); }
function renderPage() {
  const places = ['#canvas', '#page > .scroll'].map(s => [s, $(s)?.scrollLeft, $(s)?.scrollTop]);
  if (page !== 'tasks') editingColumns = false;
  if (page !== 'overview') $('#quick .tools')?.remove();
  document.body.dataset.view = page;
  const began = performance.now();
  $('#page').replaceChildren(PAGES[page]());
  if (debugOn) logDebug(`страница ${page} построена за ${Math.round(performance.now() - began)} мс`);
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
