'use strict';
const assert = require('node:assert/strict');
const {spawn} = require('node:child_process');
const fs = require('node:fs/promises');
const os = require('node:os');
const path = require('node:path');
const {pathToFileURL} = require('node:url');
const {once} = require('node:events');
const wait = ms => new Promise(r => setTimeout(r, ms));
async function until(fn, label) { for (let i=0;i<100;i++) { try {const v=await fn(); if(v) return v;} catch {} await wait(100); } throw Error(label); }
async function cdp(url) {
 const ws = new WebSocket(url); await once(ws,'open',{signal:AbortSignal.timeout(5000)});
 let n=0; const pending=new Map();
 ws.onmessage=({data})=>{const f=JSON.parse(data), p=pending.get(f.id); if(p){pending.delete(f.id);clearTimeout(p.timer);f.error?p.reject(Error(f.error.message)):p.resolve(f.result);}};
 return {send:(method,params={})=>new Promise((resolve,reject)=>{
  const id=++n, timer=setTimeout(()=>{pending.delete(id);reject(Error(method+' timed out'));},5000);
  pending.set(id,{resolve,reject,timer});ws.send(JSON.stringify({id,method,params}));
 }), close:()=>ws.close()};
}
(async()=>{
 const temp=await fs.mkdtemp(path.join(os.tmpdir(),'pk-')); let browser, browserExit, page;
 try {
  browser=spawn(process.env.POKEHUB_TEST_CHROMIUM || 'chromium',['--headless','--disable-gpu','--disable-background-networking','--host-resolver-rules=MAP * ~NOTFOUND','--no-first-run','--no-default-browser-check','--remote-debugging-port=0',`--user-data-dir=${temp}/p`,'--window-size=900,650','about:blank'],{stdio:'ignore',detached:true});
  browserExit=new Promise(resolve=>{browser.once('exit',()=>resolve(true));browser.once('error',()=>resolve(true));});
  const port=await until(async()=>Number((await fs.readFile(`${temp}/p/DevToolsActivePort`,'utf8')).split('\n')[0]),'Chromium não iniciou');
  const tabs=await fetch(`http://127.0.0.1:${port}/json/list`,{signal:AbortSignal.timeout(5000)}).then(r=>r.json()); page=await cdp(tabs.find(t=>t.type==='page').webSocketDebuggerUrl);
  await page.send('Emulation.setEmulatedMedia',{features:[{name:'prefers-reduced-motion',value:'reduce'}]});
  await page.send('Page.navigate',{url:pathToFileURL(path.join(__dirname,'../tests/fixtures/operation-toasts.html')).href});
  const evaluate=async expression=>{const r=await page.send('Runtime.evaluate',{expression,returnByValue:true,awaitPromise:true}); if(r.exceptionDetails) throw Error(r.exceptionDetails.text); return r.result.value;};
  await until(()=>evaluate('!!globalThis.fixtureShadow && !!fixtureShadow.querySelector(".auto")'),'gaveta ausente');
  await evaluate(`fixtureStatus.enabled=false; fixtureStatus.sales_enabled=false; fixtureStatus.character='Teste';`);
  await wait(1500);
  const read=async expr=>evaluate(`(()=>{const r=fixtureShadow; ${expr}})()`);
  const click=async sel=>{const rect=await read(`const e=r.querySelector(${JSON.stringify(sel)}); const b=e.getBoundingClientRect(); return [b.x+b.width/2,b.y+b.height/2]`); for(const type of ['mousePressed','mouseReleased']) await page.send('Input.dispatchMouseEvent',{type,x:rect[0],y:rect[1],button:'left',clickCount:1});};
  const purchaseGate=()=>read(`const targets=[...r.querySelectorAll('#page-buy .field input[data-field]')]; return {
   targets:targets.map(input=>input.disabled),presets:[...r.querySelectorAll('#page-buy .quantity-presets button')].every(button=>button.disabled),
   hours:r.querySelector('[data-field="hours"]').disabled,auto:r.querySelector('.auto').disabled,check:r.querySelector('.check').disabled,
   switches:[...r.querySelectorAll('#page-buy .drawer-side')].every(button=>!button.disabled),note:r.querySelector('#purchase-note').textContent
  }`);
  await click('.handle'); await until(()=>read('return r.querySelector(".drawer").classList.contains("open") && !r.querySelector(".drawer").classList.contains("building")'),'abrir gaveta'); await wait(400);
  assert.equal(await read('return r.querySelector("#tab-sell").getAttribute("aria-selected")'),'true');
  await click('#tab-buy');
  assert.deepEqual(await purchaseGate(),{
   targets:[true,true,true],presets:true,hours:true,auto:true,check:false,switches:true,
   note:'Confirme uma venda nesta conta para liberar as metas e o Auto de compras.'
  });
  for (const kind of ['ball_kind','potion_kind']) {
   const selector = '[data-field="'+kind+'"]';
   await click(selector+' summary');
   assert.equal(await read('return r.querySelector('+JSON.stringify(selector)+').open'),false);
  }
  await click('#page-buy .field input[data-field]'); await click('#page-buy .quantity-presets button'); await click('[data-field="hours"]');
  await click('#tab-sell');
  assert.equal(await read('return r.querySelector(".auto").disabled'),false);
  await click('.auto'); assert.equal(await read('return r.querySelector("dialog h2").textContent'),'Vendas automáticas'); await click('.confirm-cancel');
  await click('#tab-buy'); await click('.check'); await wait(1500);
  assert.deepEqual(await evaluate('fixtureCalls'),['inspect']);
  await until(()=>read('return r.querySelector(".drawer").classList.contains("open")'),'reabrir após inspeção bloqueada');
  await click('#tab-buy'); await wait(1200);
  assert.deepEqual(await evaluate('fixtureRequests'),[{action:'inspect'}]);
  assert.equal((await purchaseGate()).targets.every(Boolean),true);
  await evaluate(`fixtureStatus.sale_completed=false;`); await wait(1300);
  assert.equal((await purchaseGate()).auto,true);
  await evaluate(`fixtureStatus.sale_completed=true;`); await wait(1300);
  assert.deepEqual((await purchaseGate()).targets,[false,false,false]);
  await click('[data-field="ball_kind"] summary');
  assert.equal(await read('return r.querySelector(".picker.ball").open'),true);
  await click('[data-field="ball_kind"] summary');
  assert.equal((await purchaseGate()).auto,false);
  await click('.auto'); assert.equal(await read('return r.querySelectorAll("dialog[open]").length'),1);
  await evaluate(`fixtureStatus.character='Outra personagem';fixtureStatus.sale_completed=false;`); await wait(1300);
  assert.equal(await read('return r.querySelectorAll("dialog[open]").length'),0);
  assert.equal((await purchaseGate()).targets.every(Boolean),true);
  await click('#page-buy .quantity-presets button'); await wait(200);
  assert.deepEqual(await evaluate('fixtureRequests'),[{action:'inspect'}]);
  await evaluate(`fixtureStatus.character='Teste';fixtureStatus.sale_completed=true;`); await wait(1300);
  assert.equal((await purchaseGate()).auto,false);
  console.log('PASS gate de compras ausente/false, abertura por venda, identidade, Vendas e inspeção');
  await evaluate(`fixtureCalls.length=0;fixtureRequests.length=0;fixtureStatus.sale_completed=false;fixtureStatus.enabled=true;`); await wait(1300);
  assert.equal((await purchaseGate()).auto,false);
  await click('.auto'); await wait(1500);
  assert.deepEqual(await evaluate('fixtureRequests'),[{action:'auto',routine:'purchase',enabled:false}]);
  await evaluate(`fixtureCalls.length=0;fixtureRequests.length=0;fixtureStatus.paused=true;fixtureStatus.failed=true;fixtureStatus.failure_notice='purchase_review';fixtureStatus.review='purchase';`); await wait(1300);
  assert.equal((await purchaseGate()).auto,false);
  await click('.auto');
  assert.equal(await read('return r.querySelector("dialog h2").textContent'),'Conferir operação');
  assert.equal(await read('return r.querySelector(".confirm-start").disabled'),false);
  await click('.confirm-start'); await wait(1500);
  await until(()=>read('return r.querySelector(".drawer").classList.contains("open")'),'reabrir após revisão com gate fechado');
  assert.deepEqual(await evaluate('fixtureRequests'),[{action:'review',routine:'purchase'}]);
  await evaluate(`fixtureStatus.paused=false;fixtureStatus.failed=false;fixtureStatus.failure_notice=null;fixtureStatus.sale_completed=true;fixtureCalls.length=0;fixtureRequests.length=0;`); await wait(1300);
  if (await read('return !r.querySelector(".toast-slot").hidden')) { await click('.toast-close'); await wait(300); }
  console.log('PASS desligar Auto existente e revisar compra pausada com gate fechado');
  for(const [tab,title] of [['#tab-buy','Compras automáticas'],['#tab-sell','Vendas automáticas']]) {
   await click(tab); await until(()=>read('return !r.querySelector(".auto").disabled'),'auto saudável indisponível'); await click('.auto');
   const result=await read('return {count:r.querySelectorAll("dialog[open]").length,title:r.querySelector("dialog h2").textContent}');
   assert.deepEqual(result,{count:1,title}); console.log('PASS modal',title); await click('.confirm-cancel');
  }
  await evaluate(`fixtureStatus.paused=true; fixtureStatus.failed=true; fixtureStatus.failure_notice='purchase_review'; fixtureStatus.review='purchase';`); await wait(1700); await click('#tab-buy');
  assert.equal(await read('return r.querySelector(".auto").disabled'),false);
  assert.equal(await read('return r.querySelector(".check").disabled'),false);
  await click('.auto');
  assert.equal(await read('return r.querySelectorAll("dialog[open]").length'),1);
  assert.equal(await read('return r.querySelector("dialog h2").textContent'), 'Conferir operação');
  if (process.env.POKEHUB_REVIEW_SCREENSHOT) {
   await page.send('Emulation.setDeviceMetricsOverride',{width:389,height:374,deviceScaleFactor:1,mobile:false});
   const shot=await page.send('Page.captureScreenshot',{format:'png'});
   await fs.writeFile(process.env.POKEHUB_REVIEW_SCREENSHOT,Buffer.from(shot.data,'base64'));
   await page.send('Emulation.clearDeviceMetricsOverride');
  }
  assert.deepEqual(await evaluate('fixtureCalls'),[]);
  await click('.confirm-cancel');
  console.log('PASS Auto pausado abre conferência sem ativar');
  const info=await read('return {tip:r.querySelector("#auto-tip").textContent,toast:r.querySelector(".toast-title").textContent,detail:r.querySelector(".toast-detail").textContent}'); console.log('PAUSA',JSON.stringify(info));
  await click('.toast-close'); await wait(500);
  await page.send('Emulation.setDeviceMetricsOverride',{width:389,height:374,deviceScaleFactor:1,mobile:false}); await wait(200);
  const box=await read('const n=r.querySelector("#pause-note").getBoundingClientRect(), f=r.querySelector(".actions").getBoundingClientRect(); return {top:n.top,bottom:n.bottom,footerBottom:f.bottom}');
  assert.ok(box.top>=0 && box.bottom<=374 && box.footerBottom<=374, JSON.stringify(box));

  for (const tab of ['#tab-buy','#tab-sell']) {
   await click(tab);
   assert.deepEqual(await read('const n=r.querySelector("#pause-note"); return {hidden:n.hidden,text:n.textContent}'),{hidden:false,text:'Auto pausado. Confira o resultado de Compras no jogo e clique em Auto para verificar.'});
  }
  await click('#tab-buy');
  await evaluate(`globalThis.fixtureReviewFails=true;`);
  await click('.auto');
  const point=await read('const b=r.querySelector(".confirm-start").getBoundingClientRect(); return [b.x+b.width/2,b.y+b.height/2]');
  for (let i=0;i<2;i++) for (const type of ['mousePressed','mouseReleased']) {
   await page.send('Input.dispatchMouseEvent',{type,x:point[0],y:point[1],button:'left',clickCount:1});
  }
  await wait(1500);
  await until(()=>read('return r.querySelector(".drawer").classList.contains("open")'), 'reabrir após falha');
  assert.deepEqual(await evaluate('fixtureRequests'),[{action:'review',routine:'purchase'}]);
  assert.equal(await read('return r.querySelector(".auto").getAttribute("aria-pressed")'),'false');
  assert.equal(await read('return r.querySelector(".toast-title").textContent'),'Não foi possível iniciar a conferência');
  await click('.toast-close'); await wait(300);
  await evaluate(`globalThis.fixtureReviewFails=false;fixtureCalls.length=0;fixtureRequests.length=0;`);
  console.log('PASS duplo clique e reabertura após erro');
  for (const tab of ['#tab-buy','#tab-sell']) {
   await click(tab); await click('.auto');
   assert.match(await read('return r.querySelector("#auto-confirm-detail").textContent'), /resultado de Compras/);
   await click('.confirm-start'); await wait(1500);
   await until(()=>read('return r.querySelector(".drawer").classList.contains("open")'), 'reabrir após revisão');
  }
  assert.deepEqual(await evaluate('fixtureRequests'),[{action:'review',routine:'purchase'},{action:'review',routine:'purchase'}]);
  assert.equal(await read('return r.querySelector(".auto").getAttribute("aria-pressed")'),'false');
  console.log('PASS ambas abas solicitam revisão de compra sem ativar');
  await evaluate(`fixtureCalls.length=0;fixtureRequests.length=0;`);
  await evaluate(`fixtureStatus.busy=true;`); await wait(1500);
  assert.equal(await read('return r.querySelector(".auto").disabled'),true);
  await evaluate(`fixtureStatus.busy=false;fixtureStatus.return_pending=true;`); await wait(1500);
  await click('.auto');
  assert.equal(await read('return r.querySelector(".confirm-start").disabled'),true);
  assert.match(await read('return r.querySelector("#auto-confirm-detail").textContent'), /retorno à atividade/);
  await click('.confirm-cancel');
  await evaluate(`fixtureStatus.return_pending=false;fixtureStatus.connected=false;`); await wait(1500);
  assert.equal(await read('return r.querySelector(".auto").disabled'),true);
  await evaluate(`fixtureStatus.connected=true;fixtureStatus.sales_enabled=true;`); await wait(1500);
  await click('#tab-buy');
  assert.match(await read('return r.querySelector("#pause-note").textContent'), /Desligue os Autos/);
  await click('.auto');
  assert.equal(await read('return r.querySelector(".confirm-start").disabled'),true);
  await click('.confirm-cancel'); await click('#tab-sell'); await click('.auto'); await wait(400);
  assert.deepEqual(await evaluate('fixtureRequests'),[{action:'auto',routine:'sale',enabled:false}]);
  assert.equal(await read('return r.querySelector(".auto").getAttribute("aria-pressed")'),'false');
  await evaluate(`fixtureCalls.length=0;fixtureRequests.length=0;`);
  await click('#tab-buy'); await click('.auto');
  await evaluate(`fixtureStatus.session='other-session';`); await wait(1500);
  assert.equal(await read('return r.querySelectorAll("dialog[open]").length'),0);
  assert.deepEqual(await evaluate('fixtureCalls'),[]);
  console.log('PASS indisponível, OFF e mudança de sessão');
  await evaluate(`fixtureStatus.failed=false; fixtureStatus.failure_notice=null;`); await wait(1500);
  assert.match(await read('return r.querySelector("#pause-note").textContent'), /resultado de Compras/);
  await evaluate(`delete fixtureStatus.review; fixtureStatus.failure_notice='purchase_review';`); await wait(1500);
  assert.match(await read('return r.querySelector("#pause-note").textContent'), /resultado de Compras/);
  console.log('PASS estado anterior sem review');
  await evaluate(`fixtureStatus.review='sale';`); await wait(1500);
  assert.match(await read('return r.querySelector("#pause-note").textContent'), /resultado de Vendas/);
  await click('#tab-sell'); await click('.auto');
  assert.match(await read('return r.querySelector("#auto-confirm-detail").textContent'), /resultado de Vendas/);
  await click('.confirm-start'); await wait(1500);
  await until(()=>read('return r.querySelector(".drawer").classList.contains("open")'), 'reabrir após revisão de venda');
  assert.deepEqual(await evaluate('fixtureRequests'),[{action:'review',routine:'sale'}]);
  await evaluate(`fixtureCalls.length=0;fixtureRequests.length=0;`);
  await evaluate(`fixtureStatus.review='legacy_unknown'; fixtureStatus.failure_notice='purchase_review';`); await wait(1500);
  assert.match(await read('return r.querySelector("#pause-note").textContent'), /não foi identificada/);
  await click('.auto');
  assert.equal(await read('return r.querySelector(".confirm-start").disabled'),true);
  await click('.confirm-cancel');
  await evaluate(`fixtureStatus.review='purchase'; fixtureStatus.failure_notice=null;`); await wait(1500);
  await click('#tab-buy'); await click('.check'); await wait(1500);
  assert.deepEqual(await evaluate('fixtureCalls'),['inspect']); console.log('PASS motivo persistente e Checar envia apenas inspect');
  await until(()=>read('return r.querySelector(".drawer").classList.contains("open")'), 'reabrir após Checar');
  await click('#tab-sell'); await click('.check'); await wait(1500);
  assert.deepEqual(await evaluate('fixtureCalls'),['inspect','sale_preview']); console.log('PASS Checar em Vendas envia sale_preview ao mock');
  await evaluate(`fixtureStatus.paused=false; fixtureStatus.failed=false;`); await wait(1500);
  assert.equal(await read('return r.querySelector("#pause-note").hidden'),true); console.log('PASS motivo desaparece ao terminar a pausa');
 } finally {
  if(page) page.close();
  if(browser?.pid) {
   const signalGroup=signal=>{try {process.kill(-browser.pid,signal);} catch(error) {if(error.code!=='ESRCH') throw error;}};
   signalGroup('SIGTERM');
   const exited=await Promise.race([browserExit,wait(2000).then(()=>false)]);
   signalGroup('SIGKILL');
   if(!exited && !await Promise.race([browserExit,wait(2000).then(()=>false)])) throw Error('Chromium não encerrou');
  }
  await fs.rm(temp,{recursive:true,force:true});
 }
})().catch(e=>{console.error(e);process.exitCode=1;});
