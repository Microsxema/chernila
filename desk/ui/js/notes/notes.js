'use strict';
// Заметки
// --- заметки
async function newNote() {
  const name = await act('add_note', inSpace({title: 'Новая заметка'}));
  if (name) { noteName = name; editing = true; page = 'notes'; render(); }
}
let saveTimer = null, pending = null;
function flush() {
  clearTimeout(saveTimer);
  if (!pending) return Promise.resolve();
  const args = pending;
  pending = null;
  return call('save_note', args).then(refreshGit).catch(fail);
}
function notesPage() {
  const note = data.notes.find(n => n.name === noteName) || data.notes[0];
  noteName = note ? note.name : null;
  const space = data.space;
  const list = h('div.list', null, h('button', {onclick: newNote}, '+ заметка'),
    data.notes.map(n => h('button' + (n === note ? '.on' : ''), {onclick: () => openNote(n.name)}, n.title)));
  const view = h('div.view');
  if (!note) {
    view.append(h('p.muted', null, 'Заметок нет. Создайте через «+ заметка» или «!» в строке записи.'));
  } else {
    view.append(h('div.bar', null,
      h('button' + (editing ? '' : '.main'), {onclick: () => { editing = false; flush().then(() => load()); }}, 'читать'),
      h('button' + (editing ? '.main' : ''), {onclick: () => { editing = true; renderPage(); }}, 'править md'),
      h('button', {onclick: () => insertImage(null)}, 'картинка из буфера'),
      h('button', {onclick: () => modal(h('p', null, `Удалить заметку «${note.title}»?`), h('div.row', null,
        h('button', {onclick: closeModal}, 'отмена'),
        h('button.main', {onclick: () => { closeModal(); pending = null; act('delete_note', {space, name: note.name}); }}, 'удалить')))}, 'удалить')));
    if (editing) {
      const area = h('textarea', {value: note.text, spellcheck: false});
      area.oninput = () => {
        note.text = area.value;
        pending = {space, name: note.name, text: area.value};
        clearTimeout(saveTimer);
        saveTimer = setTimeout(flush, 500);
      };
      view.append(area);
    } else {
      view.append(markdown(note.text, noteBase(), index => {
        const lines = note.text.split('\n');
        lines[index] = lines[index].replace(/\[([ xX])\]/, (_, c) => (c === ' ' ? '[x]' : '[ ]'));
        act('save_note', {space, name: note.name, text: lines.join('\n')});
      }));
    }
  }
  return h('div.notes', null, list, view);
}
// base64 == null — взять картинку из буфера обмена
async function insertImage(base64) {
  try {
    const image = base64 || await call('clipboard');
    if (!image) return toast('В буфере нет картинки', true);
    const space = data.space, name = noteName;
    if (!name) return toast('Сначала откройте заметку', true);
    const path = await call('note_image', {space, data: image});
    await flush();
    const note = data.notes.find(n => n.name === name);
    const area = $('.notes textarea');
    const at = area ? area.selectionStart : note.text.length;
    const text = `${note.text.slice(0, at)}\n![снимок](${path})\n${note.text.slice(at)}`;
    await call('save_note', {space, name, text});
    await load();
  } catch (error) { fail(error); }
}
