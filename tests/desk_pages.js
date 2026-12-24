// Страницы «Рабочего стола» внутри настоящего приложения. Заголовок test:shot:имя просит снимок.
(async () => {
  const sleep = ms => new Promise(r => setTimeout(r, ms));
  const $ = s => document.querySelector(s);
  const until = async (what, check) => {
    for (let i = 0; i < 60; i++) { if (check()) return; await sleep(100); }
    throw new Error(what);
  };
  const button = (text, root = '#page') => [...document.querySelectorAll(root === '#page' ? '#page button, #quick button' : root + ' button')].find(b => b.textContent.trim() === text);
  const press = (text, root) => { const b = button(text, root); if (!b) throw new Error('нет кнопки ' + text); b.click(); };
  const type = (selector, value) => {
    const node = $(selector);
    node.value = value;
    node.dispatchEvent(new Event('input'));
    node.dispatchEvent(new Event('change'));
  };
  const shot = async name => { await sleep(400); document.title = 'test:shot:' + name; await sleep(900); };
  const tab = name => press(name, '#tabs');
  try {
    await until('стол загрузился', () => window.desk && window.desk.data && $('#canvas'));
    // пустая домашняя папка: нужное для сценария создаём здесь
    const first = window.desk.data.space;
    await window.desk.call('add_task', {space: first, text: 'поправить корзину сегодня 18:00 #сайт'});
    const seeded = await window.desk.call('add_note', {space: first, title: 'Созвон', body: '- [ ] корзина\n'});
    await window.desk.call('place', {space: first, card: 'note:' + seeded, box: [20, 470, 250, 220]});
    await window.desk.call('add_wish', {title: 'монитор', kind: 'thing', price: 30000});
    await window.desk.call('add_wish', {title: 'Бумажный флот', kind: 'nintendo'});
    await window.desk.reload();
    await until('заметка на холсте', () => $('[data-card^="note:"]'));

    press('+ стикер');
    await until('стикер', () => $('.sticker textarea'));
    type('.sticker textarea', 'купить молоко');
    press('+ зона');
    await until('зона', () => $('.zone'));
    const zone = $('.zone').getBoundingClientRect();
    const covered = [...document.querySelectorAll('.card')].some(c => {
      const r = c.getBoundingClientRect();
      return r.left < zone.right && r.right > zone.left && r.top < zone.bottom && r.bottom > zone.top;
    });
    if (covered) throw new Error('новая зона под карточками');
    await sleep(700);
    await shot('9-canvas');
    const api = window.desk;
    const space = () => api.data.space;
    const id = 'sticker:' + api.data.stickers.at(-1).id;
    const zoneId = api.data.zones.at(-1).id;
    const z = api.data.zones.at(-1).box;
    await api.call('place', {space: space(), card: id, box: [z[0] + 30, z[1] + 60, 200, 150]});
    await api.load();
    const card = () => $(`[data-card="${id}"]`);
    const zoneButton = title => $(`[data-zone="${zoneId}"] button[title="${title}"]`);
    zoneButton('свернуть').click();
    await until('свёрнуто: карточка спрятана', () => !card() && $('.zone.folded') && $('.zone.folded .chip')?.textContent === '1');
    await shot('21-folded');
    zoneButton('развернуть').click();
    await until('развёрнуто: карточка вернулась', () => card() && !$('.zone.folded'));
    const head = $(`[data-zone="${zoneId}"] .head`);
    const before = [card().offsetLeft, card().offsetTop];
    const at = head.getBoundingClientRect();
    const fire = (type, x, y) => (type === 'pointerdown' ? head : window).dispatchEvent(
      new PointerEvent(type, {button: 0, clientX: x, clientY: y, bubbles: true}));
    fire('pointerdown', at.x + 300, at.y + 10);
    fire('pointermove', at.x + 340, at.y + 40);
    fire('pointerup', at.x + 340, at.y + 40);
    await until('зона везёт карточку', () => card() && card().offsetLeft === before[0] + 40 && card().offsetTop === before[1] + 30
      && api.data.canvas[id][0] === before[0] + 40);

    // нахлёст запрещён: карточку нельзя перетащить на другую
    {
      const cs = [...document.querySelectorAll('.card')].filter(c => c.offsetWidth);
      const [a, b] = cs;
      const hit = (p, q) => p.offsetLeft < q.offsetLeft + q.offsetWidth && q.offsetLeft < p.offsetLeft + p.offsetWidth
        && p.offsetTop < q.offsetTop + q.offsetHeight && q.offsetTop < p.offsetTop + p.offsetHeight;
      const wasHit = cs.some((p, i) => cs.slice(i + 1).some(q => hit(p, q)));
      if (!wasHit && a && b) {
        const ha = a.querySelector('.head').getBoundingClientRect(), tb = b.getBoundingClientRect();
        const ev = (type, x, y) => (type === 'pointerdown' ? a.querySelector('.head') : window).dispatchEvent(
          new PointerEvent(type, {button: 0, clientX: x, clientY: y, bubbles: true}));
        ev('pointerdown', ha.x + 20, ha.y + 5);
        ev('pointermove', tb.x + tb.width / 2, tb.y + tb.height / 2);
        ev('pointerup', tb.x + tb.width / 2, tb.y + tb.height / 2);
        await new Promise(r => setTimeout(r, 300));
        if (cs.some((p, i) => cs.slice(i + 1).some(q => hit(p, q)))) throw new Error('карточки налезли друг на друга при перетаскивании');
      }
    }

    // резкий рывок углом далеко за соседа: карточка доходит до него и останавливается на зазоре
    {
      await api.call('place', {space: space(), card: 'tasks', box: [16, 16, 400, 250]});
      await api.call('place', {space: space(), card: 'wish', box: [760, 16, 300, 200]});
      await api.load();
      const tasks = $('[data-card="tasks"]'), wish = $('[data-card="wish"]');
      if (!tasks || !wish) throw new Error('нет карточек для проверки упора');
      const g = tasks.querySelector('.grip').getBoundingClientRect();
      const ev = (type, x, y) => (type === 'pointerdown' ? tasks.querySelector('.grip') : window).dispatchEvent(
        new PointerEvent(type, {button: 0, clientX: x, clientY: y, bubbles: true}));
      ev('pointerdown', g.x + 5, g.y + 5);
      ev('pointermove', g.x + 900, g.y + 5);
      ev('pointerup', g.x + 900, g.y + 5);
      await new Promise(r => setTimeout(r, 300));
      const left = wish.offsetLeft - (tasks.offsetLeft + tasks.offsetWidth);
      if (left < 12 || left > 18) throw new Error('карточка не дошла до соседа вплотную к зазору: ' + left);
    }

    tab('Проекты');
    await until('проекты', () => $('#f-path'));
    type('#f-path', '~/work');
    type('#f-pname', 'сайт #ромашка');
    press('добавить');
    await until('проект в списке', () => $('.project b')?.textContent === 'сайт');
    await shot('10-projects');

    tab('Сервера');
    await until('серверы', () => button('+ сервер'));
    press('+ сервер');
    await until('форма сервера', () => $('#f-sname'));
    type('#f-sname', 'стенд');
    type('#f-saddr', 'deploy@stage.example.invalid');
    type('#f-snote', 'тестовый');
    press('сохранить');
    await until('сервер в списке', () => $('.server b')?.textContent === 'стенд');
    press('+ туннель');
    await until('форма туннеля', () => $('#f-tname'));
    type('#f-tname', 'ssh -L 5433:localhost:5432 deploy@stage.example.invalid');
    await until('команда разложена по полям', () => $('#f-tport')?.value === '5433');
    press('сохранить', '.line .row');
    const saved = () => [...document.querySelectorAll('.tunnel b')].some(b => b.textContent === 'порт 5433');
    await until('туннель в списке', saved);
    await shot('11-servers');

    tab('Часы и счета');
    await until('часы', () => $('#f-cname'));
    type('#f-cname', 'Ромашка');
    type('#f-crate', '2000 ₽');
    press('добавить клиента');
    await until('контора', () => $('#f-note'));
    type('#f-note', '1.5 созвон #сайт');
    press('+ часы');
    await until('часы записаны', () => $('#page').textContent.includes('1:30'));
    press('выставить счёт');
    await until('счёт', () => $('#page').textContent.includes('ч · ожидает оплаты'));
    press('оплачен');
    await until('счёт оплачен', () => $('#page').textContent.includes('оплачен '));
    press('▶ начать');
    await until('таймер', () => $('#page').textContent.includes('■ стоп'));
    await shot('12-work');

    const flat = () => $('#page').textContent.replace(/\s/g, ' ');
    // карточка, налезшая на зону, не перекрывает её: зона уезжает вниз
    {
      const sp = window.desk.data.space, zone = window.desk.data.zones[0];
      if (zone) {
        const wide = window.desk.data.canvas.tasks || [20, 20, 780, 420];
        await window.desk.call('update_zone', {space: sp, zone: zone.id, box: [40, 700, 600, 300]});
        await window.desk.call('place', {space: sp, card: 'tasks', box: [40, 450, 700, 300]});
        await window.desk.load();
        window.desk.show('overview');
        await until('зона ниже карточки', () => {
          const t = window.desk.data.canvas.tasks, z = window.desk.data.zones[0];
          return z.box[1] >= t[1] + t[3] + 14;
        });
        await window.desk.call('place', {space: sp, card: 'tasks', box: wide});
        await window.desk.load();
      }
    }
    // при перетаскивании задачи текст не выделяется
    tab('Задачи');
    await until('задачи', () => $('.task'));
    {
      const card = $('.task'), at = card.getBoundingClientRect();
      const at0 = {bubbles: true, button: 0, clientX: at.left + 20, clientY: at.top + 10};
      card.dispatchEvent(new PointerEvent('pointerdown', at0));
      window.dispatchEvent(new PointerEvent('pointermove', {...at0, clientX: at0.clientX + 40, clientY: at0.clientY + 60}));
      const select = new Event('selectstart', {bubbles: true, cancelable: true});
      card.dispatchEvent(select);
      if (!document.body.classList.contains('moving')) throw new Error('при перетаскивании нет защиты от выделения');
      if (!select.defaultPrevented) throw new Error('при перетаскивании текст выделяется');
      window.dispatchEvent(new PointerEvent('pointerup', {...at0, clientX: at0.clientX + 40, clientY: at0.clientY + 60}));
      if (document.body.classList.contains('moving')) throw new Error('защита от выделения не снята');
    }
    tab('Долги');
    await until('долги', () => $('#f-dwho'));
    type('#f-dwho', 'Иван');
    type('#f-damount', '5 000 ₽');
    type('#f-dnote', 'на ремонт');
    type('#f-dtags', '#сайт');
    press('я должен');
    await until('долг записан', () => flat().includes('Иван') && flat().includes('5 000 ₽'));
    type('#f-dwho', 'Анна');
    type('#f-damount', '30 $');
    press('мне должны');
    await until('долг мне', () => $('#page').textContent.includes('30 $'));
    const ivan = (await api.call('debts')).find(d => d.who === 'Иван');
    press('вернули часть');
    await until('панель возврата', () => $('#f-pay' + ivan.id));
    type('#f-pay' + ivan.id, '2000');
    press('внести возврат');
    await until('возврат учтён', () => flat().includes('3 000 ₽') && flat().includes('из 5 000 ₽'));
    press('занял ещё');
    await until('панель «занял ещё»', () => $('#f-more' + ivan.id));
    type('#f-more' + ivan.id, '1000');
    press('записать');
    await until('занял ещё', () => flat().includes('из 6 000 ₽') && flat().includes('4 000 ₽'));
    press('изменить');
    await until('форма правки', () => $('#f-ew' + ivan.id));
    await shot('30a-debt-edit');
    type('#f-ew' + ivan.id, 'Иван П');
    press('сохранить');
    await until('правка', () => flat().includes('Иван П') && !$('#f-ew' + ivan.id));
    await shot('30-debts');

    document.querySelector('#stream').click();
    await until('режим стримера', () => document.body.classList.contains('stream') && getComputedStyle($('#page')).filter.includes('blur'));
    await shot('31-stream');
    window.desk.show('overview');
    await until('на холсте размыты названия карточек и зон', () => {
      const title = document.querySelector('.card > .head > span'), zone = document.querySelector('.zone .head input');
      return title && getComputedStyle(title).filter.includes('blur') && (!zone || getComputedStyle(zone).filter.includes('blur'));
    });
    await shot('31b-stream-canvas');
    document.querySelector('#stream').click();
    await until('стример выключен', () => !document.body.classList.contains('stream'));

    // теги: один слой для задач, желаний, долгов и т. д.
    {
      tab('Долги');
      await until('тег у долга виден чипом', () => [...document.querySelectorAll('.debt .chip.tag')].some(c => c.textContent === '#сайт'));
      await api.call('add_task', {space: space(), text: 'сверстать #сайт'});
      await api.call('add_wish', {title: 'Лампа', tags: '#сайт #временный'});
      await api.load();
      window.desk.openTag('сайт');
      await until('всё с тегом #сайт из разных разделов', () => {
        const heads = [...document.querySelectorAll('#found h4')].map(x => x.textContent);
        return heads.some(x => x.startsWith('#сайт: найдено')) && ['задача', 'вишлист', 'долг'].every(k => heads.some(x => x.startsWith(k + ' ·')));
      });
      await shot('33-tag');
      press('⚙ настройки', 'aside');
      await until('настройки', () => $('.sync h4'));
      press('Теги', '#tabs');
      await until('список тегов', () => $('[data-tag="временный"]'));
      $('[data-tag="временный"] input').value = 'постоянный';
      press('переименовать', '[data-tag="временный"]');
      await until('тег переименован везде', () => $('[data-tag="постоянный"]') && !$('[data-tag="временный"]'));
      if (!api.data.wishes.some(w => w.title === 'Лампа' && w.tags.includes('постоянный') && !w.tags.includes('временный'))) throw new Error('желание не получило новый тег');
      await shot('34-tags-settings');
      press('Данные и git', '#tabs');
      await until('снова данные и git', () => $('.sync h4'));
    }
    press('▤ система', 'aside');
    await until('процессы', () => document.querySelectorAll('.proc').length > 2 && document.querySelector('input[type=checkbox]'));
    await shot('13-system');

    $('#clock').click();
    await until('календарь', () => document.querySelectorAll('#modal .grid button').length > 27);
    type('#modal input', 'сдать макет 18:00');
    press('записать', '#modal');
    await until('дело из календаря', () => $('#modal').textContent.includes('сдать макет'));
    await shot('14-calendar');
    press('закрыть', '#modal');

    await window.desk.refreshAlerts();
    await until('сигнал о сроке', () => $('#urgent button'));
    press('★ вишлист', 'aside');
    await until('вишлист', () => $('.cover.nintendo .band'));
    await shot('15-wish');
    await window.desk.call('add_note', {space: window.desk.data.space, title: 'таблицы',
      body: '<table class="arr"><tr><td class="seen">5</td><td class="key">2</td></tr></table>\n\n| a | b |\n|---|---:|\n| 1 | <img src=x> |\n'});
    await window.desk.load();
    window.desk.show('notes');
    await until('таблицы в заметке', () => document.querySelectorAll('.view .md table').length === 2);
    const cells = [...document.querySelectorAll('.view .md td')].map(c => c.textContent);
    if (cells.join() !== '5,2,a,b,1,<img src=x>') throw new Error('ячейки: ' + cells.join());
    if (document.querySelector('.view .md img')) throw new Error('разметка из заметки выполнилась');
    await shot('17-tables');
    press('⚙ настройки', 'aside');
    await until('настройки', () => $('.sync .row input') && $('.sync h4'));
    await shot('18-settings');
    press('Пространства', '#tabs');
    await until('цвета пространств', () => $('.swatch'));
    document.querySelectorAll('.swatch')[3].click();
    await until('цвет выбран', () => document.querySelectorAll('.swatch')[3].classList.contains('on'));
    await shot('22-spaces');
    press('Значки в панели', '#tabs');
    await until('значки в панели', () => [...document.querySelectorAll('h4')].some(x => x.textContent === 'значки в панели'));
    const [appId, appIcon] = [...document.querySelectorAll('input')].filter(i => i.placeholder.startsWith('код приложения') || i.placeholder === 'файл или имя иконки');
    appId.value = 'DemoApp';
    appIcon.value = 'demo-icon';
    press('добавить');
    await until('замена записана', () => $('[data-icon="DemoApp"]')?.textContent.includes('не запущено') && $('[data-icon="DemoApp"]').textContent.includes('своя иконка'));
    await shot('32-bar-icons');
    press('сбросить', '[data-icon="DemoApp"]');
    await until('замена снята', () => !$('[data-icon="DemoApp"]'));
    // отладка и журнал: включение пишет подробности, запрос интерфейса виден в журнале
    press('Отладка', '#tabs');
    await until('вкладка отладки', () => [...document.querySelectorAll('h4')].some(x => x.textContent === 'отладка и журнал'));
    const debugBox = $('.debugpage input[type=checkbox]');
    if (!debugBox.checked) debugBox.click();
    await until('отладка включена', () => $('.debugpage input[type=checkbox]').checked);
    await api.call('tag_rename', {old: 'журнал-проба', new: 'журнал-проба2'});
    press('обновить');
    await until('запрос в журнале', () => $('.log')?.textContent.includes('запрос tag_rename') && $('.log').textContent.includes('журнал-проба'));
    await until('запуск в журнале', () => $('.log').textContent.includes('режим отладки включён'));
    const queryBox = $('.debugpage input[placeholder="поиск по журналу"]');
    queryBox.value = 'tag_rename';
    queryBox.dispatchEvent(new Event('input'));
    await until('поиск по журналу', () => $('.log').textContent.includes('tag_rename') && !$('.log').textContent.includes('режим отладки включён'));
    await shot('35-debug');
    $('.debugpage input[type=checkbox]').click();
    await until('отладка выключена', () => !$('.debugpage input[type=checkbox]').checked);
    press('Поведение', '#tabs');
    await until('поведение', () => $('.look input[type=checkbox]'));
    press('115%');
    await until('масштаб', () => button('115%').classList.contains('main'));
    await shot('23-behavior');
    press('100%');
    await until('масштаб назад', () => button('100%').classList.contains('main'));
    press('★ вишлист', 'aside');
    await until('у общих разделов нет вкладок', () => $('#tabs').hidden);
    await api.call('add_wish', {title: 'Игра', price: '59.99', currency: '$'});
    await api.load();
    await until('вишлист: итог в долларах', () => $('.wish .sum')?.textContent.includes('59,99 $') && flat().includes('59,99 $'));
    window.desk.search();
    await until('разделы в поиске', () => document.querySelectorAll('#found .hit').length > 5 && $('#modal').hidden);
    await until('теги в поиске', () => $('#found .chip'));
    await shot('19-search-empty');
    type('#find', 'сайт');
    await until('результаты', () => $('#found .hit.on') && $('#found h4').textContent.startsWith('найдено'));
    await shot('20-search');
    $('#spaces button').click();
    await until('вкладки пространства', () => !$('#tabs').hidden);
    press('Обзор', '#tabs');
    await until('холст', () => $('#canvas .card'));
    {
      // карточка лежит в зоне далеко от её угла: после выравнивания она должна оказаться у угла
      const zb = api.data.zones.find(zn => !zn.folded).box;
      await api.call('place', {space: space(), card: id, box: [zb[0] + 150, zb[1] + 90, 200, 150]});
      await api.load();
    }
    press('⊞ выровнять');
    const rects = () => [...document.querySelectorAll('#canvas > .card')].map(n => [n.offsetLeft, n.offsetTop, n.offsetWidth, n.offsetHeight]);
    const clash = list => list.some((a, i) => list.some((b, j) => i < j && a[0] < b[0] + b[2] && b[0] < a[0] + a[2] && a[1] < b[1] + b[3] && b[1] < a[1] + a[3]));
    await until('выровнено без наложений и без прокрутки вбок', () => Object.keys(api.data.canvas).length && $('#canvas .card')
      && !clash(rects()) && $('#canvas').scrollWidth <= $('#canvas').clientWidth);
    {
      // карточки зоны собраны у её левого верхнего угла, зона не шире содержимого
      const zn = api.data.zones.find(z => !z.folded);
      const inner = Object.values(api.data.canvas).filter(b => Array.isArray(b) && b[0] >= zn.box[0] && b[0] < zn.box[0] + zn.box[2] && b[1] >= zn.box[1] && b[1] < zn.box[1] + zn.box[3]);
      if (!inner.length) throw new Error('в зоне нет карточки после выравнивания');
      if (inner.length && (Math.min(...inner.map(b => b[0])) - zn.box[0] !== 12 || Math.min(...inner.map(b => b[1])) - zn.box[1] !== 44))
        throw new Error('карточки зоны не у левого верхнего угла: ' + JSON.stringify([zn.box, inner]));
      if (inner.length && zn.box[0] + zn.box[2] < Math.max(...inner.map(b => b[0] + b[2]))) throw new Error('карточка выступает из зоны');
    }
    {
      // зона стоит вплотную к соседям: от ближайшего блока выше или левее ровно зазор, не больше
      const zn = api.data.zones.find(z => !z.folded);
      const others = [...document.querySelectorAll('#canvas > .card')].map(n => [n.offsetLeft, n.offsetTop, n.offsetWidth, n.offsetHeight])
        .filter(r => r[0] < zn.box[0] + zn.box[2] && r[0] + r[2] > zn.box[0] && r[1] + r[3] <= zn.box[1]);
      if (others.length) {
        const gap = zn.box[1] - Math.max(...others.map(r => r[1] + r[3]));
        if (gap > 16) throw new Error('между зоной и карточкой над ней пустота: ' + gap);
      }
    }
    const label = $('.zone:not(.folded) .head input');
    label.scrollIntoView({block: 'center'});
    const spot = label.getBoundingClientRect();
    await until('подпись зоны не закрыта', () => document.elementFromPoint(spot.x + 20, spot.y + spot.height / 2) === label);
    $('#canvas').scrollTop = 0;
    await shot('24-arranged');
    press('Задачи', '#tabs');
    await until('доска', () => button('✎ колонки') && !$('.column-head'));
    press('✎ колонки');
    await until('режим правки', () => $('.column-head input') && !$('.column.done .drop-column'));
    press('+ колонка');
    await until('колонка добавлена', () => document.querySelectorAll('.board .column').length === 4);
    const name = [...document.querySelectorAll('.column-head input')].at(-1);
    name.value = 'проверка';
    name.dispatchEvent(new Event('change'));
    await until('переименована', () => api.data.columns.at(-1).name === 'проверка');
    await shot('25-columns');
    const drop = () => [...document.querySelectorAll('.drop-column')].at(-1);
    drop().click();
    drop().click();
    await until('колонка убрана со второго нажатия', () => api.data.columns.length === 3);
    press('✓ закончить правку');
    await until('обычный режим', () => !$('.column-head'));
    press('Сервера', '#tabs');
    await until('сервера строками', () => $('.host.server'));
    await shot('26-hosts');
    // карточки-вещи на холсте
    await until('холст для карточек', () => !$('#tabs').hidden);
    press('Обзор', '#tabs');
    await until('холст', () => $('#canvas .card'));
    press('+ карточка');
    await until('выбор карточек', () => $('.picker .tile'));
    await shot('28-picker');
    [...document.querySelectorAll('.picker .tile')].find(b => b.textContent.includes('все сервера')).click();
    await until('панель серверов', () => $('[data-card^="pin:"] .pin .item'));
    press('+ карточка');
    await until('выбор снова', () => $('.picker .tile'));
    const tunnelChoice = [...document.querySelectorAll('.picker .tile')].find(b => b.textContent.includes('порт 5433'));
    tunnelChoice.click();
    await until('туннель отдельной карточкой', () => document.querySelectorAll('[data-card^="pin:"]').length === 2);
    const tunnelCard = [...document.querySelectorAll('[data-card^="pin:"]')].find(n => n.querySelector('.switch'));
    tunnelCard.querySelector('.switch').scrollIntoView();
    press('⊞ выровнять');
    await until('выровнено с карточками-вещами', () => !clash(rects()) && $('#canvas').scrollWidth <= $('#canvas').clientWidth);
    await shot('27-pins');
    tunnelCard.querySelector('.head button[title="закрыть карточку"]').click();
    await until('карточка снята, туннель остался', () => api.data.pins.length === 1 && api.data.pins[0].kind === 'servers');
    $('#bell').click();
    await until('трей открыт', () => $('#tray .tray-head') && $('#tray .tray-list'));
    await new Promise(r => setTimeout(r, 400));
    window.desk.fakeTray(Array.from({length: 14}, (_, i) => ({n: i + 1, app: 'poweralertd', time: null, summary: 'Power status: ucsi-source-psy-USBC000:001 (line power)', body: 'Power supply offline'})));
    await shot('29-tray');
    document.body.dispatchEvent(new KeyboardEvent('keydown', {key: 'Escape', bubbles: true}));
    await until('трей закрыт по Esc', () => !$('#tray'));
    const noteId = $('[data-card^="note:"]').dataset.card;
    $('[data-card="' + noteId + '"] button[title^="скрыть"]').click();
    await until('карточка скрыта', () => !$('[data-card="' + noteId + '"]') && [...document.querySelectorAll('.tools button')].some(b => b.textContent.startsWith('скрытые')));
    press('⊞ выровнять');
    await sleep(1500);
    if ($('[data-card="' + noteId + '"]')) throw new Error('выравнивание вернуло скрытую карточку ' + noteId + ' ' + JSON.stringify(api.data.canvas) + JSON.stringify(api.data.zones));
    document.title = 'test:ok';
  } catch (error) {
    document.title = 'test:fail ' + error.message;
  }
})();
