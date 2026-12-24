'use strict';
// Запуск: строка записи, клавиши, перетаскивание файлов, таймеры
$('#quick').onsubmit = event => {
  event.preventDefault();
  const input = $('#quick input');
  const text = input.value.trim();
  if (!text) return;
  let done;
  if (text.startsWith('!')) done = act('add_note', inSpace({title: text.slice(1)}));
  else if (text.startsWith('*')) {
    let title = text.slice(1).trim().replace(/^хочу\s+/i, '');
    const wishTags = inlineTags(title);
    title = title.replace(/(?:^|\s)#[\p{L}\d_-]+/gu, '').trim();
    const price = title.match(/\s(\d[\d ]*(?:[.,]\d{1,2})?)\s*(₽|р|руб|\$|€|usd|eur)?$/i);
    if (price) title = title.slice(0, price.index);
    done = act('add_wish', {title, price: price ? parseFloat(price[1].replace(/ /g, '').replace(',', '.')) : 0,
      currency: CUR[(price?.[2] || '').toLowerCase()] || '₽', tags: wishTags,
      kind: KIND[wishFilter] && page === 'wish' ? wishFilter : 'thing'});
  } else done = act('add_task', inSpace({text}));
  done.then(result => { if (result !== undefined) input.value = ''; });
};

document.addEventListener('click', event => {
  const button = event.target.closest('[data-page], [data-act]');
  if (!button) return;
  if (button.dataset.page) show(button.dataset.page);
  else if (button.dataset.act === 'calendar') {
    const now = new Date();
    calendar(now.getFullYear(), now.getMonth(), dayKey(now));
  }
  else if (button.dataset.act === 'push') push();
  else if (button.dataset.act === 'search') search();
  else if (button.dataset.act === 'tray') openTray();
  else if (button.dataset.act === 'lower') call('lower').catch(fail);
  else if (button.dataset.act === 'quiet') $('#quiet').hidden = false;
  else if (button.dataset.act === 'stream') setStream(!document.body.classList.contains('stream'));
  else if (button.dataset.act === 'new-space') {
    const name = h('input', {placeholder: 'название: клиент, проект, личное'});
    const add = async () => {
      closeModal();
      try {
        const space = await call('add_space', {name: name.value});
        page = 'overview';
        await load(space.id);
      } catch (error) { fail(error); }
    };
    modal(field('новое пространство', name), h('div.row', null,
      h('button', {onclick: closeModal}, 'отмена'), h('button.main', {onclick: add}, 'создать')));
    name.focus();
  }
});
$('#quiet').onclick = () => { $('#quiet').hidden = true; };
$('#modal').onpointerdown = event => { if (event.target.id === 'modal') closeModal(); };

document.addEventListener('keydown', event => {
  const typing = event.target.matches('input, textarea');
  // по месту клавиши (любая раскладка) или по букве
  const key = letter => event.code === 'Key' + letter.toUpperCase() || event.key.toLowerCase() === letter;
  if (event.key === 'Enter' && !$('#modal').hidden && event.target.matches('#modal input, #modal select')) {
    const main = $('#modal .row .main');
    if (main) { event.preventDefault(); main.click(); }
  } else if (event.ctrlKey && event.shiftKey && key('s')) { event.preventDefault(); setStream(!document.body.classList.contains('stream')); }
  else if (event.ctrlKey && key('k')) { event.preventDefault(); search(); }
  else if (event.key === 'Escape') {
    // Esc закрывает окно и сразу опускает поднятый стол
    call('lower').catch(fail);
    if (trayOpen) { closeTray(); return; }
    if (page === 'search' && $('#modal').hidden) show(back);
    closeModal();
    $('#quiet').hidden = true;
  }
  else if (event.ctrlKey && key('v') && $('#modal').hidden) {
    if (page === 'notes' && noteName) {
      // в редакторе обычная вставка текста остаётся; перехватываем только картинку
      call('clipboard').then(image => image && insertImage(image)).catch(fail);
    } else if (page === 'overview' && !typing) {
      call('clipboard').then(image => image ? addSticker(image) : toast('В буфере нет картинки', true)).catch(fail);
    } else if (page === 'wish' && !typing) {
      call('clipboard').then(image => image ? addWish(image) : toast('В буфере нет картинки', true)).catch(fail);
    }
  }
});

// перетащенные файлы картинок
document.addEventListener('dragover', event => { event.preventDefault(); document.body.classList.add('dragging'); });
document.addEventListener('dragleave', event => { if (!event.relatedTarget) document.body.classList.remove('dragging'); });
document.addEventListener('drop', event => {
  event.preventDefault();
  document.body.classList.remove('dragging');
  if (!['wish', 'notes', 'overview'].includes(page)) return toast('Картинки кладутся на холст, в вишлист или в заметку', true);
  const files = [...event.dataTransfer.files].filter(f => f.type.startsWith('image/'));
  if (!files.length) return toast('Перетащите файл картинки (или Ctrl+V)', true);
  for (const file of files) {
    const reader = new FileReader();
    reader.onload = () => {
      const base64 = reader.result.split(',')[1];
      if (page === 'notes') insertImage(base64);
      else if (page === 'overview') addSticker(base64);
      else addWish(base64, files.length > 1 ? file.name.replace(/\.\w+$/, '') : '');
    };
    reader.readAsDataURL(file);
  }
});

tick();
setInterval(tick, 10000);
// другие программы и «забрать» меняют файлы: перечитываем, пока человек ничего не печатает
window.addEventListener('focus', reload);
// размер окна или масштаб изменился: холст раскладывается заново
let resizing = 0;
window.addEventListener('resize', () => { clearTimeout(resizing); resizing = setTimeout(() => { if (page === 'overview') reload(); }, 300); });
// пока человек печатает или тащит, холст под руками не перерисовываем
function reload() {
  if (data && !dragging && !pending && !editing && $('#modal').hidden
      && !document.activeElement.matches('input, textarea')) load().catch(fail);
}
window.desk = {fakeTray: items => { tray = items; drawTray(); }, reload, raised: up => { $('#lower').hidden = !up; if (!up) { closeModal(); closeTray(); if (page === 'search') show(back); } }, call, show, load: () => load(), get data() { return data; }, flush, search,
  h, act, fail, toast, modal, closeModal, field, dayKey, money, PAGES, renderPage, refreshAlerts, tagChips, knownTags, parseTags, tagText, tagSuggest, openTag,
  get page() { return page; }};
setInterval(refreshAlerts, 10000);
setInterval(refreshTray, 5000);
// страницы из js/pages регистрируются после этого файла, поэтому первая загрузка — когда разобраны все скрипты
document.addEventListener('DOMContentLoaded', () => {
  call('settings').then(found => { prefs = found; debugOn = found.debug; setStream(found.stream, false); }).catch(() => {});
  load().then(() => { tick(); refreshAlerts(); refreshTray(); }).catch(fail);
});
