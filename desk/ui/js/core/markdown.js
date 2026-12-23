'use strict';
// Markdown для заметок и переходы по ссылкам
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
