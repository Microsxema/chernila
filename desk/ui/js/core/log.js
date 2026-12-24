'use strict';
// Журнал: ошибки интерфейса уходят в общий файл, подробности — только в режиме отладки
let debugOn = false;
const flood = {count: 0, at: 0};
function logToFile(level, text) {
  const now = Date.now();
  if (now - flood.at > 1000) { flood.at = now; flood.count = 0; }
  if (++flood.count > 20) return;   // лавина одинаковых ошибок не нужна, хватает первых
  call('log', {level, text: String(text).slice(0, 2000)}).catch(() => {});
}
const logDebug = text => { if (debugOn) logToFile('debug', text); };
const where = file => String(file || '').split('/').slice(-2).join('/');
window.addEventListener('error', e => logToFile('error', `${e.message} (${where(e.filename)}:${e.lineno}:${e.colno})`));
window.addEventListener('unhandledrejection', e =>
  logToFile('error', 'необработанный отказ: ' + (e.reason?.stack || e.reason?.message || e.reason)));
