'use strict';
// Мост в Python, общее состояние, запросы, подсказки и построитель узлов h()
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
const fail = error => { toast(error.message, true); logToFile('warn', 'показано пользователю: ' + error.message); };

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
