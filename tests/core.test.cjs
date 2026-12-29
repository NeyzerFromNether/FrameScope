'use strict';
const test = require('node:test');
const assert = require('node:assert/strict');
let api = {};
try { api = require('../core.js'); } catch (e) { if (e.code !== 'MODULE_NOT_FOUND' || !String(e.message).includes("'../core.js'")) throw e; }
const {parseCsv, summarize} = api;
const approx = (x, y) => assert.ok(Math.abs(x-y)<1e-8, x+' != '+y);

test('PresentMon CSV: quoted fields, BOM, CRLF and skipped invalid rows', () => {
  const csv='\ufeff"Application","TimeInSeconds","MsBetweenPresents"\r\n"Game, Demo",1.3,17.5\r\n"Game, Demo",1.4,0\r\nDemo,1.5,NaN\r\n"Game, Demo",1.6,18\r\n\r\n';
  assert.deepEqual(parseCsv(csv),{frames:[17.5,18],skipped:2,field:'MsBetweenPresents',delimiter:','});
});
test('semicolon delimiter and decimal comma seconds convert to milliseconds', () => {
  assert.deepEqual(parseCsv('stage;Frame Time (s)\na;0,016\nb;0,025').frames,[16,25]);
});
test('tab delimiter, quoted tabs/double quotes/multiline and UTF-8 header', () => {
  const r=parseCsv('комментарий\tFrameTimeMs\n"clip\t""alpha""\nsecond line"\t13.25\n');
  assert.equal(r.delimiter,'\t'); assert.deepEqual(r.frames,[13.25]);
});
test('standard frame-time aliases explicitly recognized, including milliseconds/seconds', () => {
  for(const name of ['FrameTime','FrameTimeMs','Frame Time (ms)','Frametime [milliseconds]','frame_time_ms','msBetweenPresents']){
    assert.deepEqual(parseCsv(name+'\n15.5').frames,[15.5],name);
  }
  for(const name of ['FrameTimeSeconds','Frame Time [s]','FrameTime (seconds)']){
    assert.deepEqual(parseCsv(name+'\n0.0155').frames,[15.5],name);
  }
});
test('unsupported FPS/timestamp/CPU columns rejected instead of guessing', () => {
  for(const field of ['FPS','TimeInSeconds','TimestampMs','CPUFrameTime','GPUTime','Frame','FrameTime (us)','FrameTimeAverage','Duration','FrameTime per second']) assert.throws(()=>parseCsv(field+'\n16'));
});
test('headerless numeric lists are only accepted when explicitly enabled', () => {
  assert.throws(()=>parseCsv('12.5\n16\n'));
  assert.deepEqual(parseCsv('12.5\n16\n',{allowHeaderless:true}).frames,[12.5,16]);
  assert.throws(()=>parseCsv('12,16\n13,17',{allowHeaderless:true}));
});
test('ambiguous identical preferred columns are rejected; other session columns are allowed', () => {
  assert.throws(()=>parseCsv('FrameTime,FrameTimeMs\n9,10'));
  const r=parseCsv('FrameTime,GPUTime,MsBetweenPresents\n9,8,7');
  assert.equal(r.field,'FrameTime'); assert.deepEqual(r.frames,[9]);
});
test('bad numeric values, incomplete rows and excess columns are counted', () => {
  const r=parseCsv('id,FrameTime\na,16\na,1e1\nb,-3\nb,2x\nb,Infinity\nb,0x10\nb,4,0\nb\nb,\nb,0\nb,1e9999\n');
  assert.deepEqual(r.frames,[16,10]); assert.equal(r.skipped,9);
});
test('rejects empty/empty-data, invalid quoting and excessive input', () => {
  for(const csv of ['', '\ufeff', 'FrameTime\n', 'FrameTime\nN/A\n', 'name,FrameTime\n"oops,12', 'name,FrameTime\n"done"x,14', 'a'.repeat(32*1024*1024+1)]) assert.throws(()=>parseCsv(csv));
});
test('source arrays are untouched; metrics are duration-weighted and use interpolated percentiles', () => {
  const frames=Object.freeze([40,20,10,30]);
  const s=summarize(frames);
  assert.equal(s.count,4); assert.equal(s.durationMs,100); assert.equal(s.meanFps,40);
  assert.equal(s.low1Fps,25); assert.equal(s.low01Fps,25); assert.equal(s.medianMs,25);
  approx(s.p95Ms,38.5); approx(s.p99Ms,39.7); assert.equal(s.maxMs,40);
  assert.equal(s.over33Count,1); assert.equal(s.over50Count,0);
});
test('slowest-tail FPS uses reciprocal of mean of ceil(n × fraction) slowest frame times', () => {
  const s=summarize([...Array(99).fill(10),60,100]);
  approx(s.meanFps,101000/1150); approx(s.low1Fps,12.5); approx(s.low01Fps,10);
  assert.equal(s.p99Ms,60); assert.equal(s.over50Count,2);
});
test('single frame and strict threshold boundaries', () => {
  assert.equal(summarize([16]).low01Fps,62.5);
  const s=summarize([33.33,33.331,50,50.001]); assert.equal(s.over33Count,3); assert.equal(s.over50Count,1);
});
test('undefined metrics and nonfinite/invalid inputs are rejected', () => {
  for(const f of [[],[NaN],[Infinity],[0],[-1],['10'],Array(3),[Number.MAX_VALUE, Number.MAX_VALUE],[Number.MIN_VALUE]]) assert.throws(()=>summarize(f));
});
test('parser enforces row and column limits', () => {
  assert.throws(()=>parseCsv('FrameTime\n'+'1\n'.repeat(2_000_001)));
  assert.throws(()=>parseCsv(Array(257).fill('X').join(',')+',FrameTime\n1'));
});


test('rejects mixed capture identities by Application, ProcessID, or SwapChainAddress', () => {
  for (const header of ['Application', 'ProcessID', 'SwapChainAddress', 'process_id', 'Swap Chain Address']) {
    assert.throws(() => parseCsv(header+',Frametime\na,16\nb,17\n'), /одн(?:ого|у)/i, header);
  }
});
test('mixed identity rejection checks each independently, including swap chains of the same process', () => {
  assert.throws(()=>parseCsv('Application,ProcessID,SwapChainAddress,FrameTime\nGame,10,0x1,14\nGame,10,0x2,16'), /одн(?:ого|у)/i);
  assert.throws(()=>parseCsv('Application,ProcessID,FrameTime\nGame,10,14\nGame,11,16'), /одн(?:ого|у)/i);
});
test('empty identities and invalid-duration rows do not create a false mixed-run conflict', () => {
  const csv='Application,ProcessID,SwapChainAddress,FrameTime\n,,0xA,15\nGame,21,0xA,16\n,21,,17\nOther,7,0xB,0\nGame,,0xA,18\n';
  assert.deepEqual(parseCsv(csv).frames,[15,16,17,18]);
  assert.equal(parseCsv(csv).skipped,1);
});
test('mixed-run checking remembers known identities across empty ones', () => {
  assert.throws(()=>parseCsv('Application,ProcessID,FrameTime\nGame,1,16\n,,17\nGame,2,18'), /одн(?:ого|у)/i);
});


test('equivalent explicit identity columns agree whenever both are present', () => {
  assert.deepEqual(parseCsv('ProcessID,pid,FrameTime\n1,1,16\n,1,17').frames,[16,17]);
  assert.throws(()=>parseCsv('ProcessID,pid,FrameTime\n1,2,16'), /одн(?:ого|у)/i);
});


test('supports up to two million compact normalized frame records', () => {
  const csv='FrameTimeMs\n'+'8.250001\n'.repeat(2_000_000);
  const parsed=parseCsv(csv);
  assert.equal(parsed.frames.length,2_000_000);
  assert.equal(parsed.skipped,0);
  const summary=summarize(parsed.frames);
  assert.ok(Math.abs(summary.meanFps-1000/8.250001)<1e-6);
  assert.equal(summary.maxMs,8.250001);
  assert.throws(()=>parseCsv(csv+'8.25\n'),/2 000 000/);
});
test('caps long capture payload and keeps invalid input bounded', () => {
  assert.throws(()=>parseCsv('a'.repeat(32*1024*1024+1)),/32/);
});
