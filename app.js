/* FrameScope: local display only. All captures live in this tab's memory. */
(function () {
  'use strict';
  const $ = id => document.getElementById(id);
  const runs = [null, null], version = [0, 0];
  const keys = ['a','b'];
  const ns = 'http://www.w3.org/2000/svg';
  const limitBytes = 16 * 1024 * 1024;
  const dict = [
    ['meanFps','Средний FPS','FPS',1,1], ['low1Fps','1% low','FPS',1,1],
    ['low01Fps','0,1% low','FPS',1,1], ['medianMs','Медиана','мс',2,-1],
    ['p95Ms','P95 кадра','мс',2,-1], ['p99Ms','P99 кадра','мс',2,-1],
    ['maxMs','Самый долгий кадр','мс',2,-1], ['over33Count','Кадры > 33,33 мс','кадр.',0,0],
    ['over50Count','Кадры > 50 мс','кадр.',0,0], ['count','Всего кадров','кадр.',0,0],
    ['durationMs','Длительность','с',2,0]
  ];
  const fmts = [0,1,2].map(n => new Intl.NumberFormat('ru-RU',{minimumFractionDigits:n,maximumFractionDigits:n}));
  const fmt = (n,k=1) => !Number.isFinite(n) ? '—' : Math.abs(n)>=1e8 ? n.toExponential(2).replace('.',',') : fmts[k].format(n);
  const signed = (n,k) => Number.isFinite(n) ? (Math.abs(n) < .5 / 10**k ? fmt(0,k) : (n>0?'+':'−')+fmt(Math.abs(n),k)) : '—';
  const val = (s,k) => !s ? null : k === 'durationMs' ? s.durationMs/1000 : s[k];
  const add = (tag, v, parent, cls) => {const e=document.createElement(tag); if(v!==null)e.textContent=v;if(cls)e.className=cls;parent.appendChild(e);return e;};
  const ink = (tag,attrs,parent,txt) => {const e=document.createElementNS(ns,tag);for(const [k,v] of Object.entries(attrs||{}))e.setAttribute(k,String(v));if(txt!==undefined)e.textContent=txt;parent.appendChild(e);return e;};
  const tone = (d,dir) => !dir || !Number.isFinite(d) || Math.abs(d)<1e-8 ? 'neutral' : d*dir>0 ? 'good' : 'bad';
  const status = text => {$('status').textContent=text;};
  const fail = text => {const e=$('notice');e.hidden=!text;e.textContent=text;};
  let demo = false, geom = null;
  let core = globalThis.FrameScope;
  function makeRun(frames,name,skipped,field) {
    const s=core.summarize(frames);
    let elapsed=0; const times=new Float64Array(frames.length);
    for(let i=0;i<frames.length;i++){elapsed+=frames[i];times[i]=elapsed;}
    return {frames,times,name,skipped,field,s};
  }
  function demoSignal(n,channel) {
    let seed=channel?238761:763906;
    const random=()=>{seed=(Math.imul(seed,1664525)+1013904223)>>>0;return seed/4294967296;};
    return Array.from({length:n},(_,i)=>{
      const base=channel?7.34:8.75, t=i/n;
      const load=(Math.sin(t*23.4)+1)*.52+Math.sin(t*91)*.41;
      let y=base+load+(random()-.5)*(channel?1.4:2.1);
      const bursts=[.13,.296,.345,.558,.636,.81,.929];
      for(let j=0;j<bursts.length;j++){
        const d=(t-bursts[j])*n;
        if(d>=0&&d<13) y+=(channel?[8,20,7,31,9,15,12]:[24,51,13,62,20,38,27])[j]*Math.exp(-d/3.6);
      }
      if(random()<(channel?.005:.009)) y+=random()*13;
      return Math.round(y*1000)/1000;
    });
  }
  function loadDemo(){
    if(!demo&&runs.some(Boolean)&&!window.confirm('Заменить загруженные замеры демонстрационными? Исходные файлы не изменятся.'))return;
    version[0]++;version[1]++;fail('');
    runs[0]=makeRun(demoSignal(2800,0),'Конфигурация A',0,'синтетика');
    runs[1]=makeRun(demoSignal(3350,1),'Конфигурация B',0,'синтетика');
    demo=true;$('cursor-time').value=0;render();status('Загружены два синтетических замера.');
  }
  async function importFile(slot,file) {
    if(!file)return;
    const stamp=++version[slot], letter=keys[slot].toUpperCase();
    fail('');status('Читаю замер '+letter+'…');
    try {
      if(file.size>limitBytes)throw new Error('Ограничение файла: 16 МиБ.');
      const text=await file.text();if(stamp!==version[slot])return;
      const p=core.parseCsv(text,{allowHeaderless:true});
      const run=makeRun(p.frames,file.name,p.skipped,p.field);
      if(demo){runs[0]=null;runs[1]=null;demo=false;}
      runs[slot]=run;$('cursor-time').value=0;render();status('Замер '+letter+' загружен.');
    }catch(error){if(stamp!==version[slot])return;fail('Замер '+letter+' не загружен. '+(error&&error.message?error.message:'Не удалось прочитать файл.')+' Предыдущие данные сохранены.');}
  }
  function render() {
    fail('');$('mode-note').textContent=demo?'Демо: два синтетических замера':'Локальные данные · '+runs.filter(Boolean).length+' из 2 замеров';
    runs.forEach((r,i)=>{
      const k=keys[i];$('name-'+k).textContent=r?r.name:'Замер не загружен';
      $('meta-'+k).textContent=r?fmt(r.s.count,0)+' кадров · '+fmt(r.s.durationMs/1000,1)+' с'+(r.skipped?' · пропущено: '+fmt(r.skipped,0):''):'CSV с длительностью кадров';
      $('name-'+k).title=r?r.name:'';
    });
    const body=$('metrics');body.replaceChildren();
    for(const [key,title,unit,prec,dir] of dict){
      const a=val(runs[0]?.s,key),b=val(runs[1]?.s,key),d=a===null||b===null?null:b-a;
      const row=add('tr',null,body);row.dataset.key=key;add('th',title,row).scope='row';
      for(const [k,n] of [['a',a],['b',b],['delta',d]]){
        const td=add('td',n===null?'—':(k==='delta'?signed(n,prec):fmt(n,prec))+' '+unit,row,k==='delta'?tone(d,dir):null);td.dataset.slot=k;
      }
    }
    const group=$('readouts');group.replaceChildren();const active=runs[1]?'B':'A';
    for(const [key,title,unit,prec,dir] of [dict[0],dict[1],dict[5]]){
      const a=val(runs[0]?.s,key),b=val(runs[1]?.s,key),current=active==='B'?b:a;
      const card=add('div',null,group,'stat');add('small',active+' / '+title,card);
      add('strong',fmt(current,prec),card);add('span',unit,card,'unit');
      if(a!==null&&b!==null&&a!==0){
        const d=(b-a)/a*100;const el=add('span',signed(d,1)+'%',card,'change '+tone(d,dir));el.title='Изменение B относительно A';
      }
    }
    $('export').disabled=!runs.some(Boolean);draw();
  }
  function niceStep(span){
    const target=span/4, decade=10**Math.floor(Math.log10(target));
    return ([1,2,2.5,5,10].find(v=>v>=target/decade)||10)*decade;
  }
  function nearestFrame(run,t) {
    if(!run||t>run.s.durationMs)return null;
    let lo=0,hi=run.times.length-1;
    while(lo<hi){const m=(lo+hi)>>1;if(run.times[m]<t)lo=m+1;else hi=m;}
    return lo;
  }
  function draw(){
    const svg=$('chart'), w=Math.max(280,Math.round(svg.getBoundingClientRect().width)||800),h=Math.max(160,Math.round(svg.getBoundingClientRect().height)||230);
    const left=38,right=16,top=10,bottom=29;const pw=w-left-right,ph=h-top-bottom;
    const budget=1000/parseFloat($('budget').value);
    const longest=Math.max(1,...runs.map(r=>r?r.s.durationMs:0));
    const ymaxData=Math.max(budget,...runs.map(r=>r?r.s.maxMs:0));
    const step=niceStep(ymaxData), rawMax=Math.ceil(ymaxData/step)*step;
    const ymax=Number.isFinite(rawMax)&&rawMax>0?rawMax:ymaxData;
    const ticks=Math.min(6,Math.max(1,Math.round(ymax/step)||4));
    const x=t=>left+pw*(t/longest),y=v=>top+ph*(1-v/ymax);
    svg.setAttribute('viewBox','0 0 '+w+' '+h);svg.replaceChildren();
    ink('title',{id:'chart-desc'},svg,'Время кадра в миллисекундах по прошедшему времени записи. Пунктир A, сплошная линия B. Точные значения доступны с помощью курсора и в таблице.');
    for(let tick=0;tick<=ticks;tick++){
      const v=ymax*(tick/ticks);
      ink('line',{x1:left,x2:w-right,y1:y(v),y2:y(v),stroke:'#363636','stroke-width':v===0?1.25:.7},svg);
      ink('text',{x:left-6,y:y(v)+4,'text-anchor':'end'},svg,fmt(v,Number.isInteger(step)?0:1));
    }
    const divisions=w<470?3:6;
    for(let i=0;i<=divisions;i++){
      const t=longest*(i/divisions);ink('line',{x1:x(t),x2:x(t),y1:top,y2:h-bottom,stroke:'#343434','stroke-width':.55,'stroke-dasharray':'2 4'},svg);
      ink('text',{x:x(t),y:h-8,'text-anchor':i===0?'start':i===divisions?'end':'middle'},svg,fmt(t/1000,longest<10000?2:1)+' с');
    }
    ink('line',{x1:left,x2:w-right,y1:y(budget),y2:y(budget),stroke:'#8c8d87','stroke-dasharray':'2 4','stroke-width':1},svg);
    $('budget-value').textContent=fmt(budget,2)+' мс';
    runs.forEach((run,i)=>{
      if(!run)return;
      // Preserve the first, last, minimum and maximum sample in each time bucket.
      const buckets=Math.max(36,Math.floor(pw/2));let bucket=-1,first=0,last=0,mn=0,mx=0;
      const points=[[x(0),y(run.frames[0])]];
      const append=()=>{if(bucket<0)return;const indexes=[...new Set([first,mn,mx,last])].sort((a,b)=>a-b);for(const j of indexes)points.push([x(run.times[j]),y(run.frames[j])]);};
      for(let j=0;j<run.frames.length;j++){
        const id=Math.min(buckets-1,Math.floor(run.times[j]/longest*buckets));
        if(id!==bucket){append();bucket=id;first=last=mn=mx=j;}
        else{last=j;if(run.frames[j]<run.frames[mn])mn=j;if(run.frames[j]>run.frames[mx])mx=j;}
      }append();
      ink('polyline',{points:points.map(p=>p[0].toFixed(2)+','+p[1].toFixed(2)).join(' '),fill:'none',stroke:i?'#f4f3ea':'#999c99','stroke-width':i?1.6:1.55,'stroke-dasharray':i?'none':'5 3','stroke-linejoin':'round','stroke-linecap':'round'},svg);
    });
    const marks=ink('g',{},svg);geom={longest,x,y,marks,w,h,left,right,top,bottom};updateCursor();
  }
  function updateCursor(){
    if(!geom)return;const g=geom,t=Number($('cursor-time').value)/1000*g.longest,px=g.x(t);
    const mark=g.marks;mark.replaceChildren();
    ink('line',{x1:px,x2:px,y1:g.top,y2:g.h-g.bottom,stroke:'#999','stroke-width':1,'stroke-dasharray':'3 4'},mark);
    const values=runs.map((r,i)=>{const j=nearestFrame(r,t);if(j===null)return '—';const v=r.frames[j];ink('circle',{cx:px,cy:g.y(v),r:3,fill:i?'#f4f3ea':'#999',stroke:'#111','stroke-width':1},mark);return fmt(v,2)+' мс';});
    const label=fmt(t/1000,2)+' с  /  A '+values[0]+'  /  B '+values[1];$('cursor-output').textContent=label;$('cursor-time').setAttribute('aria-valuetext',label);
  }
  function exportRows(){
    const rows=[['metric','unit','A','B','B_minus_A']];
    for(const [key,,unit] of dict){const a=val(runs[0]?.s,key),b=val(runs[1]?.s,key);rows.push([key==='durationMs'?'durationSec':key,({'с':'s','мс':'ms','кадр.':'frames'})[unit]||unit,a,b,a!==null&&b!==null?b-a:null]);}
    // Only fixed metric labels and finite numeric values are exported. No filenames or user-provided cells.
    const normalize=v=>v===null?'':typeof v==='number'?String(Number(v.toFixed(5))):v;
    const blob=new Blob(['\uFEFF'+rows.map(row=>row.map(normalize).join(',')).join('\r\n')+'\r\n'],{type:'text/csv;charset=utf-8'});
    const url=URL.createObjectURL(blob),link=add('a',null,document.body);link.href=url;link.download=demo?'framescope-demo-summary.csv':'framescope-summary.csv';link.click();link.remove();setTimeout(()=>URL.revokeObjectURL(url),1200);status('CSV-отчёт подготовлен.');
  }
  if(!core||typeof core.parseCsv!=='function'||typeof core.summarize!=='function'){fail('Не найден модуль расчётов. Распакуйте весь проект и откройте index.html рядом с core.js.');$('mode-note').textContent='Модуль недоступен';['demo','pick-a','pick-b','export'].forEach(id=>$(id).disabled=true);return;}
  keys.forEach((k,i)=>{
    const input=$('file-'+k);$('pick-'+k).addEventListener('click',()=>input.click());
    input.addEventListener('change',()=>{importFile(i,input.files[0]);input.value='';});
    const tray=document.querySelector('[data-slot="'+i+'"]');
    tray.addEventListener('dragover',e=>{e.preventDefault();e.dataTransfer.dropEffect='copy';tray.classList.add('drag');});
    tray.addEventListener('dragleave',e=>{if(!tray.contains(e.relatedTarget))tray.classList.remove('drag');});
    tray.addEventListener('drop',e=>{e.preventDefault();tray.classList.remove('drag');if(e.dataTransfer.files.length!==1){fail('Перетащите в слот ровно один файл.');return;}importFile(i,e.dataTransfer.files[0]);});
  });
  $('demo').addEventListener('click',loadDemo);$('budget').addEventListener('change',draw);$('export').addEventListener('click',exportRows);$('cursor-time').addEventListener('input',updateCursor);
  $('chart').addEventListener('pointermove',e=>{if(!geom||e.pointerType==='touch')return;const b=$('chart').getBoundingClientRect(),nx=(e.clientX-b.left-geom.left)/(geom.w-geom.left-geom.right);$('cursor-time').value=Math.round(Math.max(0,Math.min(1,nx))*1000);updateCursor();});
  if('ResizeObserver' in window)new ResizeObserver(()=>{if(geom)draw();}).observe($('chart'));
  else window.addEventListener('resize',draw);
  loadDemo();
})();
