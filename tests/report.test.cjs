'use strict';
const fs = require('node:fs');
const path = require('node:path');
const vm = require('node:vm');
const assert = require('node:assert/strict');
const test = require('node:test');
const FrameScope = require('../core.js');

// Minimal DOM adapter exercises real startup/import logic with no packages.
// The actual dashboard is also covered by browser-smoke.cjs.
const app = fs.readFileSync(path.join(__dirname, '..', 'app.js'), 'utf8');
class Element {
  constructor(tagName) {
    Object.assign(this, {
      tagName, children: [], attrs: {}, handlers: {}, dataset: {},
      value: '0', hidden: false, classList: {add() {}, remove() {}}
    });
  }
  appendChild(element) { this.children.push(element); }
  replaceChildren() { this.children = []; }
  getBoundingClientRect() { return {width: 815, height: 230, left: 0}; }
  setAttribute(key, value) { this.attrs[key] = value; }
  addEventListener(event, handler) { this.handlers[event] = handler; }
}
function boot(capture) {
  const elements = new Map();
  const get = id => {
    if (!elements.has(id)) elements.set(id, new Element(id));
    return elements.get(id);
  };
  get('budget').value = '60 FPS';
  const document = {
    getElementById: get, createElement: name => new Element(name),
    createElementNS: (_, name) => new Element(name), querySelector: get,
    body: get('body')
  };
  const window = {addEventListener() {}, confirm() {return true;}};
  const context = {document, window, FrameScope, URL, Blob, setTimeout, console, atob, Uint8Array, TextDecoder};
  if (capture !== undefined) context.FRAMESCOPE_CAPTURE = capture;
  vm.runInNewContext(app, context);
  return {
    get,
    traces: () => get('chart').children.filter(e => e.tagName === 'polyline'),
    metric: key => get('metrics').children.find(e => e.dataset.key === key),
    async upload(id, text, name) {
      const field = get('file-' + id);
      field.files = [{size: Buffer.byteLength(text), name, text: async () => text}];
      field.handlers.change();
      await new Promise(resolve => setImmediate(resolve));
    }
  };
}
const encoded = (name, csv) => ({name, base64: Buffer.from(csv, 'utf8').toString('base64')});
const pair = {
  a: encoded('Record 001', 'FrameTimeMs\n10\n10\n10'),
  b: encoded('<img src=x onerror=alert(1)>', 'FrameTimeMs\n20\n20\n20')
};

test('standalone dashboard still opens the clearly labeled demo', () => {
  const ui = boot();
  assert.equal(ui.traces().length, 2);
  assert.match(ui.get('mode-note').textContent, /Демо/);
  assert.equal(ui.get('session-summary').hidden, true);
});

test('native report loads both records and treats names as plain text', () => {
  const ui = boot(pair);
  assert.equal(ui.get('name-a').textContent, pair.a.name);
  assert.equal(ui.get('name-b').textContent, pair.b.name);
  assert.equal(ui.get('name-b').children.length, 0);
  assert.match(ui.metric('meanFps').children[1].textContent, /100,0 FPS/);
  assert.match(ui.metric('meanFps').children[2].textContent, /50,0 FPS/);
  assert.equal(ui.get('session-summary').hidden, false);
  assert.equal(ui.traces().length, 2);
  assert.equal(ui.get('notice').hidden, true);
});

test('invalid embedded reports fail atomically without demo substitution', () => {
  const invalidRecords = [
    {a: pair.a, b: {name: 'broken', base64: '!invalid'}},
    {a: pair.a, b: {name: 'invalid UTF-8', base64: Buffer.from([0xc0, 0xaf]).toString('base64')}},
    {a: pair.a},
    {a: pair.a, b: {name: 'oversized', base64: 'A'.repeat(44_739_248)}},
    {a: pair.a, b: encoded('bad CSV', 'FPS\n120')},
    null
  ];
  for (const bad of invalidRecords) {
    const ui = boot(bad);
    assert.equal(ui.traces().length, 0);
    assert.equal(ui.get('notice').hidden, false);
    assert.equal(ui.get('export').disabled, true);
    assert.doesNotMatch(ui.get('mode-note').textContent, /Демо/);
  }
});

test('manual import replaces only the selected real record and relabels session', async () => {
  const ui = boot(pair);
  await ui.upload('a', 'FrameTimeMs\n5\n5', 'manual-a.csv');
  assert.equal(ui.get('name-a').textContent, 'manual-a.csv');
  assert.equal(ui.get('name-b').textContent, pair.b.name);
  assert.match(ui.get('mode-note').textContent, /CSV/);
  assert.equal(ui.get('session-summary').hidden, true);
  assert.match(ui.metric('meanFps').children[1].textContent, /200,0 FPS/);
});

test('first real import drops both synthetic runs, and demo reset drops captured runs', async () => {
  const demo = boot();
  await demo.upload('b', 'FrameTimeMs\n20\n20', 'manual-b.csv');
  assert.equal(demo.traces().length, 1);
  assert.equal(demo.get('name-b').textContent, 'manual-b.csv');
  assert.doesNotMatch(demo.get('mode-note').textContent, /Демо/);
  const report = boot(pair);
  report.get('demo').handlers.click();
  assert.match(report.get('mode-note').textContent, /Демо/);
  assert.equal(report.get('session-summary').hidden, true);
  assert.notEqual(report.get('name-a').textContent, pair.a.name);
});
