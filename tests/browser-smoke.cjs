// End-to-end smoke test against an isolated, headless Chromium profile. No npm dependencies.
// Usage: node tests/browser-smoke.cjs [--screenshots=<folder>] ; set CHROMIUM_PATH if necessary.
'use strict';
const fs = require('node:fs/promises');
const { existsSync } = require('node:fs');
const path = require('node:path');
const os = require('node:os');
const { pathToFileURL } = require('node:url');
const { spawn } = require('node:child_process');
const assert = require('node:assert/strict');

const root = path.resolve(__dirname, '..');
const entry = path.join(root, 'index.html');
const paths = [process.env.CHROMIUM_PATH,
  process.env.PROGRAMFILES && path.join(process.env.PROGRAMFILES,'Google','Chrome','Application','chrome.exe'),
  process.env['ProgramFiles(x86)'] && path.join(process.env['ProgramFiles(x86)'],'Microsoft','Edge','Application','msedge.exe'),
  '/usr/bin/chromium', '/usr/bin/google-chrome',
  '/Applications/Google Chrome.app/Contents/MacOS/Google Chrome'].filter(Boolean);
const browser = paths.find(existsSync);
const outOpt = process.argv.find(arg => arg.startsWith('--screenshots='));
const output = outOpt ? path.resolve(outOpt.slice('--screenshots='.length)) : null;
const delay = ms => new Promise(resolve => setTimeout(resolve, ms));
async function waitFor(fn, description, ms=12000) {
  const end = Date.now()+ms; let last;
  while (Date.now()<end) {
    try {const value=await fn(); if(value) return value;} catch (err) {last=err;}
    await delay(80);
  }
  throw new Error('Timed out waiting for '+description+(last?' ('+last.message+')':''));
}
class Devtools {
  constructor(url) {
    this.ws = new WebSocket(url); this.waiting = new Map(); this.events = []; this.id=0;
    this.ready = new Promise((ok,no) => {this.ws.onopen=ok; this.ws.onerror=()=>no(new Error('CDP connection failed'));});
    this.ws.onclose = () => {for (const {timer,no} of this.waiting.values()) {clearTimeout(timer); no(new Error('CDP connection closed'));} this.waiting.clear();};
    this.ws.onmessage = event => {
      const msg=JSON.parse(event.data);
      if (msg.id !== undefined) {
        const cb=this.waiting.get(msg.id);
        if (!cb) return;
        this.waiting.delete(msg.id); clearTimeout(cb.timer);
        if (msg.error) cb.no(new Error(msg.error.message)); else cb.ok(msg.result);
      } else if (['Runtime.exceptionThrown','Runtime.consoleAPICalled','Network.requestWillBeSent'].includes(msg.method)) {
        this.events.push(msg);
      }
    };
  }
  async call(method, params={}) {
    await this.ready; const id=++this.id;
    return new Promise((ok,no) => {
      const timer=setTimeout(()=>{this.waiting.delete(id);no(new Error('Timed out: '+method));},12000);
      this.waiting.set(id,{ok,no,timer}); this.ws.send(JSON.stringify({id,method,params}));
    });
  }
  async js(expression) {
    const value=await this.call('Runtime.evaluate',{expression,returnByValue:true,awaitPromise:true});
    if (value.exceptionDetails) throw new Error(value.exceptionDetails.exception?.description || value.exceptionDetails.text);
    return value.result.value;
  }
  async loadFile(selector, file) {
    const {root}=await this.call('DOM.getDocument',{depth:1});
    const {nodeId}=await this.call('DOM.querySelector',{nodeId:root.nodeId,selector});
    assert.ok(nodeId,'File input is present: '+selector);
    await this.call('DOM.setFileInputFiles',{nodeId,files:[file]});
  }
  async viewport(width,height) {
    await this.call('Emulation.setDeviceMetricsOverride',{width,height,deviceScaleFactor:1,mobile:false});
    await this.js('new Promise(r=>requestAnimationFrame(()=>requestAnimationFrame(r)))');
  }
  async shot(name) {
    if(!output) return;
    const {data}=await this.call('Page.captureScreenshot',{format:'png',captureBeyondViewport:false});
    await fs.mkdir(output,{recursive:true});
    await fs.writeFile(path.join(output,name+'.png'),Buffer.from(data,'base64'));
  }
  close() {this.ws.close();}
}
async function run(){
  assert.ok(browser,'Set CHROMIUM_PATH to an installed Chrome, Chromium, or Edge binary.');
  for (const name of ['index.html','app.js','core.js','styles.css']) await fs.access(path.join(root,name));
  const owned = await fs.mkdtemp(path.join(os.tmpdir(),'framescope-smoke-'));
  const profile=path.join(owned,'profile');
  let child, cdp;
  try {
    await fs.mkdir(profile);
    const files=['Run A.csv','Run B.csv','Broken capture.csv'].map(f=>path.join(owned,f));
    const a=Array(100).fill('10'), b=[...Array(99).fill('8'),'48'];
    await Promise.all([
      fs.writeFile(files[0],['FrameTimeMs',...a].join('\r\n')),
      fs.writeFile(files[1],['FrameTimeMs',...b].join('\r\n')),
      fs.writeFile(files[2],'fps,timestamp\n240,123\n')
    ]);
    child=spawn(browser,['--headless=new','--remote-debugging-address=127.0.0.1','--remote-debugging-port=0',
      '--user-data-dir='+profile,'--disable-sync','--no-default-browser-check','--no-first-run',
      '--disable-extensions','--disable-background-networking','--disable-component-update',
      '--metrics-recording-only','--disable-search-engine-choice-screen','about:blank'],
      {windowsHide:true,stdio:'ignore'});
    let spawnError=null; child.once('error',err=>{spawnError=err;});
    const port=await waitFor(async()=>{
      if(spawnError) throw spawnError;
      if(child.exitCode!==null) throw new Error('Isolated browser exited: '+child.exitCode);
      const data=await fs.readFile(path.join(profile,'DevToolsActivePort'),'utf8');
      return /^([1-9]\d*)\r?\n/.exec(data)?.[1];
    },'the isolated browser');
    const page=await waitFor(async()=>{
      const res=await fetch('http://127.0.0.1:'+port+'/json/list',{signal:AbortSignal.timeout(2000)});
      return (await res.json()).find(t=>t.type==='page' && t.url==='about:blank');
    },'the scratch tab');
    cdp=new Devtools(page.webSocketDebuggerUrl);
    await Promise.all(['Page.enable','Network.enable','DOM.enable','Runtime.enable'].map(m=>cdp.call(m)));
    await cdp.call('Network.setBlockedURLs',{urls:['http://*','https://*','ws://*','wss://*']});
    await cdp.viewport(1440,1000);
    const nav=await cdp.call('Page.navigate',{url:pathToFileURL(entry).href});
    assert.ok(!nav.errorText,nav.errorText);
    await waitFor(()=>cdp.js('document.readyState==="complete" && !!document.querySelector("input[type=file]")'),'the offline app');
    const expect = (condition,msg)=>{assert.ok(condition,msg); console.log('PASS '+msg);};
    const qtxt=selector=>cdp.js('document.querySelector('+JSON.stringify(selector)+')?.textContent?.trim() || ""');
    const metric=async(key,slot)=>{
      const s=await qtxt('#metrics tr[data-key="'+key+'"] td[data-slot="'+slot+'"]');
      const match=s.replace(/\u2212/g,'-').match(/[-+]?\d+(?:[.,]\d+)?/);
      return match ? Number(match[0].replace(',','.')) : NaN;
    };
    const closeTo=(actual,expected,tol=.55)=>Number.isFinite(actual)&&Math.abs(actual-expected)<=tol;
    const mode=await qtxt('#mode-note');
    expect(/демо|синтет|пример|sample|demo/i.test(mode),'Synthetic demo is identified');
    expect(Number.isFinite(await metric('meanFps','a')) && Number.isFinite(await metric('meanFps','b')),'Both demo results rendered');
    await cdp.shot('framescope-desktop');
    await cdp.loadFile('#file-a',files[0]);
    await waitFor(async()=>closeTo(await metric('meanFps','a'),100) && /Run A/i.test(await qtxt('#name-a')),'baseline CSV results');
    expect(!Number.isFinite(await metric('meanFps','b')),'First real input clears synthetic comparison');
    await cdp.loadFile('#file-b',files[1]);
    await waitFor(async()=>/Run B/i.test(await qtxt('#name-b')) && closeTo(await metric('meanFps','b'),119.047619),'candidate CSV results');
    expect(closeTo(await metric('low1Fps','b'),20.833333),'Single 48 ms long frame reduces 1% low');
    expect(closeTo(await metric('p99Ms','b'),8.4),'P99 uses interpolated 8.4 ms');
    expect((await metric('meanFps','b')) > (await metric('meanFps','a')) && (await metric('low1Fps','b')) < (await metric('low1Fps','a')),'Improved throughput and worse tail are distinguished');
    expect((await metric('meanFps','delta'))>0 && (await metric('low1Fps','delta'))<0,'Comparison deltas have the correct signs');
    await cdp.shot('framescope-imported');
    await cdp.viewport(360,780);
    const layout=await cdp.js('({width:document.documentElement.clientWidth,scrollWidth:document.documentElement.scrollWidth})');
    expect(layout.scrollWidth<=layout.width+1,'360px layout has no horizontal page overflow');
    expect(await cdp.js('document.querySelector("#pick-a").focus(); document.activeElement===document.querySelector("#pick-a")'),'Upload is keyboard-focusable');
    expect(await cdp.js('Boolean(document.querySelector("#pick-b")?.textContent.trim() || document.querySelector("#pick-b")?.getAttribute("aria-label"))'),'Upload control has an accessible name');
    await cdp.shot('framescope-mobile');
    const beforeNotice=await qtxt('#notice');
    await cdp.loadFile('#file-a',files[2]);
    await waitFor(async()=>{const msg=await qtxt('#notice'); return msg && msg!==beforeNotice;},'a visible import error');
    expect(closeTo(await metric('meanFps','b'),119.047619),'A failed import preserves the other valid run');
    const downloadDir=path.join(owned,'downloads'); await fs.mkdir(downloadDir);
    await cdp.call('Browser.setDownloadBehavior',{behavior:'allow',downloadPath:downloadDir});
    await cdp.js('document.getElementById("export").click()');
    const exported=await waitFor(async()=>{
      const f=(await fs.readdir(downloadDir)).find(x=>x.endsWith('.csv'));return f && fs.readFile(path.join(downloadDir,f),'utf8');
    },'the local summary CSV');
    const exportedRows=new Map(exported.trim().replace(/^\uFEFF/,'').split(/\r?\n/).map(line=>{const [key,...v]=line.split(',');return [key,v];}));
    expect(closeTo(Number(exportedRows.get('meanFps')?.[2]),119.047619,0.0001) && closeTo(Number(exportedRows.get('p99Ms')?.[3]),-1.6,0.0001),'Downloaded CSV agrees with independent fixture calculations');
    await cdp.js('const s=document.querySelector("#budget"); s.value="165 FPS"; s.dispatchEvent(new Event("change"))');
    expect(/6[.,]06/.test(await qtxt('#budget-value')),'165 Hz target draws a 6.06 ms budget');
    await cdp.js('const r=document.querySelector("#cursor-time"); r.value=1000; r.dispatchEvent(new Event("input"))');
    const cursor=await qtxt('#cursor-output');
    expect(/10[.,]00/.test(cursor)&&/B\s+[—–]/.test(cursor),'Cursor does not extrapolate shorter capture past its end');
    const many=path.join(owned,'Long trace.csv');
    await fs.writeFile(many,'FrameTimeMs\n'+'10\n'.repeat(149999)+'60\n');
    await cdp.loadFile('#file-a',many);await waitFor(async()=>/Long trace/i.test(await qtxt('#name-a')),'large trace import');
    expect(closeTo(await metric('maxMs','a'),60) && closeTo(await metric('meanFps','a'),99.9967),'150,000-frame import preserves a single outlier');

    const network = cdp.events.filter(e=>e.method==='Network.requestWillBeSent' && /^https?:|^wss?:/.test(e.params.request.url));
    expect(network.length===0,'The page issued no external network requests');
    const errors=cdp.events.filter(e=>e.method==='Runtime.exceptionThrown' || (e.method==='Runtime.consoleAPICalled' && e.params.type==='error'));
    assert.equal(errors.length,0,JSON.stringify(errors.map(e=>e.params.exceptionDetails?.text || e.params.type)));
    console.log('PASS No uncaught exceptions or console errors');
    if(output) console.log('Screenshots: '+output);
  } finally {
    if(cdp) {try {await cdp.call('Browser.close');} catch {} try {cdp.close();} catch {}}
    if(child && child.exitCode===null && child.signalCode===null) {
      // Only the child created above. On Windows Browser.close lets its child processes exit normally.
      await Promise.race([new Promise(r=>child.once('exit',r)),delay(700)]);
      if(child.exitCode===null && child.signalCode===null) child.kill();
    }
    try {
      const p=await fs.realpath(owned), base=await fs.realpath(os.tmpdir());
      if(path.dirname(p)!==base || !/^framescope-smoke-[a-zA-Z0-9]+$/.test(path.basename(p))) throw new Error('Unexpected temporary path');
      await fs.rm(p,{recursive:true,force:true,maxRetries:10,retryDelay:120});
    }
    catch {console.warn('Could not remove the isolated test profile: '+owned);}
  }
}
run().catch(e=>{console.error(e.message);process.exitCode=1;});
