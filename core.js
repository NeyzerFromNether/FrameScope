/* FrameScope · offline frame-duration CSV reader and summary statistics.
 * Browser: globalThis.FrameScope; Node: require('./core.js'). No dependencies.
 */
(function (root, factory) {
  'use strict';
  const api = Object.freeze(factory());
  if (typeof module === 'object' && module.exports) module.exports = api;
  else root.FrameScope = api;
})(globalThis, function () {
  'use strict';

  const MAX_CHARS = 16 * 1024 * 1024;
  const MAX_ROWS = 500000;
  const MAX_COLUMNS = 256;
  const MAX_CELL_CHARS = 256 * 1024;
  const NUMBER = /^[+-]?(?:\d+(?:\.\d*)?|\.\d+)(?:e[+-]?\d+)?$/i;

  function sniff(text) {
    // Look only at the first nonblank logical record. Commas inside quoted
    // names aren't separators and leading blank lines don't determine format.
    const counts = { ',': 0, ';': 0, '\t': 0 };
    let quoted = false, content = false;
    for (let i = 0; i < text.length; i++) {
      const c = text[i];
      if (c === '"') {
        content = true;
        if (quoted && text[i + 1] === '"') i++;
        else quoted = !quoted;
      } else if (!quoted && (c === '\r' || c === '\n')) {
        if (content) break;
        counts[','] = counts[';'] = counts['\t'] = 0;
      } else if (!quoted && Object.hasOwn(counts, c)) {
        counts[c]++;
        if (c !== '\t') content = true;
      } else if (c !== ' ' && c !== '\t') content = true;
    }
    return Object.keys(counts).reduce((a, b) => counts[a] >= counts[b] ? a : b);
  }

  function* records(text, sep) {
    let row = [], cell = '', quoted = false, afterQuote = false;
    function finishCell() {
      if (row.length >= MAX_COLUMNS) throw Error('В таблице больше 256 столбцов.');
      row.push(cell.trim()); cell = ''; afterQuote = false;
    }
    for (let i = 0; i < text.length; i++) {
      const c = text[i];
      if (quoted) {
        if (c === '"') {
          if (text[i + 1] === '"') { cell += '"'; i++; }
          else { quoted = false; afterQuote = true; }
        } else cell += c;
      } else if (c === sep) {
        finishCell();
      } else if (c === '\r' || c === '\n') {
        if (c === '\r' && text[i + 1] === '\n') i++;
        finishCell(); yield row; row = [];
      } else if (c === '"') {
        if (afterQuote || cell.trim() !== '') throw Error('Лишняя кавычка в CSV. Проверьте разделители и формат файла.');
        cell = ''; quoted = true;
      } else if (afterQuote) {
        if (c !== ' ' && c !== '\t') throw Error('Ожидался разделитель после закрывающей кавычки.');
      } else cell += c;
      if (cell.length > MAX_CELL_CHARS) throw Error('Слишком длинное поле CSV.');
    }
    if (quoted) throw Error('В CSV не закрыта кавычка.');
    if (row.length || cell !== '' || afterQuote) { finishCell(); yield row; }
  }

  function readNumber(raw, allowDecimalComma) {
    let token = raw.trim();
    if (allowDecimalComma && token.includes(',')) {
      if (token.includes('.')) return NaN; // Thousands separators aren't supported.
      token = token.replace(',', '.');
    }
    if (!NUMBER.test(token)) return NaN;
    const value = Number(token);
    return Number.isFinite(value) && value > 0 ? value : NaN;
  }

  function columnInfo(field) {
    const key = field.toLowerCase().replace(/[\s_()[\]{}-]/g, '');
    if (/^frametime(?:ms|msec|msecs|millisecond|milliseconds)?$/.test(key)) return {scale: 1, rank: 0};
    if (/^frametime(?:s|sec|secs|second|seconds)$/.test(key)) return {scale: 1000, rank: 0};
    if (key === 'msbetweenpresents') return {scale: 1, rank: 1};
    return null;
  }

  function identityKind(field) {
    const key = field.toLowerCase().replace(/[\s_-]/g, '');
    if (key === 'application') return 'application';
    if (key === 'processid' || key === 'pid') return 'processid';
    if (key === 'swapchainaddress' || key === 'swapchain') return 'swapchain';
    return null;
  }

  function parseCsv(text, {allowHeaderless = false} = {}) {
    if (typeof text !== 'string') throw TypeError('Нужен текст CSV.');
    if (text.length > MAX_CHARS) throw RangeError('Лимит: 16 млн символов CSV (16 Mi).');
    if (text.charCodeAt(0) === 0xfeff) text = text.slice(1);
    const delimiter = sniff(text);
    const frames = [];
    // Mixed PresentMon streams can't be summed as one sequence of frame times.
    let identityColumns = [];
    const knownIdentities = new Map();
    let width = 0, index = -1, scale = 1, field = '', skipped = 0, rows = 0;
    for (const row of records(text, delimiter)) {
      if (row.length === 1 && row[0] === '') continue;
      if (!width) {
        width = row.length;
        const candidates = row.map((field, i) => ({info: columnInfo(field), i})).filter(c => c.info);
        candidates.sort((a, b) => a.info.rank - b.info.rank);
        if (candidates.length) {
          if (candidates[1] && candidates[1].info.rank === candidates[0].info.rank) {
            throw Error('Несколько столбцов времени кадра. Оставьте один столбец для сравнения.');
          }
          index = candidates[0].i; scale = candidates[0].info.scale; field = row[index];
          identityColumns = row.map((field, i) => ({kind: identityKind(field), i})).filter(c => c.kind);
          continue;
        }
        if (allowHeaderless && width === 1 && Number.isFinite(readNumber(row[0], false))) {
          index = 0; field = '(ms)';
        } else throw Error('Не найден столбец FrameTimeMs, Frame Time (ms), Frame Time (s) или MsBetweenPresents. FPS и метки времени не подходят.');
      }
      if (++rows > MAX_ROWS) throw RangeError('Лимит: 500 000 строк данных.');
      const ms = row.length === width ? readNumber(row[index], delimiter !== ',') * scale : NaN;
      if (!Number.isFinite(ms) || ms <= 0) skipped++;
      else {
        for (const {kind, i} of identityColumns) {
          const value = row[i];
          if (!value) continue;
          if (knownIdentities.has(kind) && knownIdentities.get(kind) !== value) {
            throw Error('В CSV смешаны кадры разных приложений, процессов или цепочек представления. Отфильтруйте CSV до одного приложения, ProcessID и SwapChainAddress.');
          }
          knownIdentities.set(kind, value);
        }
        frames.push(ms);
      }
    }
    if (!frames.length) throw Error('Нет корректных строк: время кадра должно быть положительным числом.');
    return {frames, skipped, field, delimiter};
  }

  function summarize(frames) {
    if (!Array.isArray(frames) || !frames.length || frames.length > MAX_ROWS) {
      throw RangeError('Нужно от 1 до 500 000 кадров.');
    }
    const count = frames.length;
    let durationMs = 0, over33Count = 0, over50Count = 0;
    for (const ms of frames) {
      if (!Number.isFinite(ms) || ms <= 0) throw RangeError('Время кадра должно быть положительным конечным числом.');
      durationMs += ms;
      if (ms > 33.33) over33Count++;
      if (ms > 50) over50Count++;
    }
    const meanFps = 1000 / (durationMs / count);
    if (!Number.isFinite(durationMs) || !Number.isFinite(meanFps)) throw RangeError('Значения вне числового диапазона.');
    const sorted = frames.slice().sort((a, b) => a - b);
    function quantile(p) {
      const position = (count - 1) * p;
      const lo = Math.floor(position), hi = Math.ceil(position);
      return sorted[lo] + (sorted[hi] - sorted[lo]) * (position - lo);
    }
    function slowTailFps(denominator) {
      const n = Math.ceil(count / denominator);
      let tail = 0;
      for (let i = count - n; i < count; i++) tail += sorted[i];
      return 1000 / (tail / n);
    }
    return {
      count, durationMs, meanFps,
      low1Fps: slowTailFps(100), low01Fps: slowTailFps(1000),
      medianMs: quantile(.5), p95Ms: quantile(.95), p99Ms: quantile(.99),
      maxMs: sorted[count - 1], over33Count, over50Count
    };
  }

  return {parseCsv, summarize};
});
