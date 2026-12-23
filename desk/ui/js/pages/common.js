'use strict';
// Общее для страниц: черновики, запросы, поля, кнопки
const cache = {};          // последнее прочитанное, чтобы страница не мигала
const draft = {};          // набранное в полях переживает перерисовку
const checked = {};        // сервер -> итог последней проверки

// страница: сразу рисует то, что помнит, и дочитывает свежее
function livePage(name, method, view) {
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
