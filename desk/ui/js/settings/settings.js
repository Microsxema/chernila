'use strict';
// Настройки: каркас, git-изменения, клавиши, режим стримера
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
const SECTIONS = [['data', 'Данные и git'], ['spaces', 'Пространства'], ['behavior', 'Поведение'], ['tags', 'Теги'], ['icons', 'Значки в панели'], ['keys', 'Клавиши'], ['debug', 'Отладка']];
let section = 'data', prefs = null, switches = null, barIcons = null;
function settingsPage() {
  if (section === 'spaces') return spacesSettings();
  if (section === 'behavior') return behaviorSettings();
  if (section === 'icons') return iconSettings();
  if (section === 'tags') return tagSettings();
  if (section === 'debug') return debugSettings();
  if (section === 'keys') {
    return h('div.scroll', null, h('div.block.narrow', null, h('h4', null, 'клавиши'),
      KEYS.map(([key, what]) => h('div.row', null, h('span.chip', null, key), h('span.muted', null, what)))));
  }
  return dataSettings();
}
// значки в панели: замена иконки у каждого приложения из трея; waybar перечитывает файл сам
