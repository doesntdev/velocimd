#!/usr/bin/env node
// Isolated, same-bundle browser latency observer. No product hooks or edits.
import assert from 'node:assert/strict'
import { createServer } from 'node:http'
import { readFile, mkdir, writeFile } from 'node:fs/promises'
import { createHash } from 'node:crypto'
import { spawnSync } from 'node:child_process'
import { resolve, join, dirname } from 'node:path'
import { fileURLToPath } from 'node:url'
import { chromium, firefox } from 'playwright'
import { PNG } from 'pngjs'
import { freshDraft, activeDocumentBody, countChangedRgbPixels, assertSameAssets } from './speed_browser_observer.mjs'

const root=resolve(dirname(fileURLToPath(import.meta.url)),'..')
const assets=['index.html','velocimd.js','velocimd_bg.wasm','browser-store.js']
const hash=b=>createHash('sha256').update(b).digest('hex')
const args=Object.fromEntries(process.argv.slice(2).map((v,i,a)=>v.startsWith('--')?[v.slice(2),a[i+1]]:[]).filter(x=>x.length))
const engineName=args.browser||'chromium'
assert(['chromium','firefox'].includes(engineName),'--browser must be chromium or firefox')
const rounds=Number(args.rounds||3)
assert(Number.isInteger(rounds)&&rounds>=1&&rounds<=30,'--rounds must be 1..30')
assert(args.baseline&&args.candidate&&args.output,'Use --baseline --candidate --output')
const paths={baseline:resolve(args.baseline),candidate:resolve(args.candidate),output:resolve(args.output)}
const hosts=Object.fromEntries(await Promise.all(Object.entries(paths).filter(([k])=>k!=='output').map(async([name,dir])=>{
  const bytes=Object.fromEntries(await Promise.all(assets.map(async f=>[f,await readFile(join(dir,f))])))
  const server=createServer(async(req,res)=>{
    const pathname=new URL(req.url,'http://127.0.0.1').pathname
    const name=pathname==='/'?'index.html':pathname.slice(1)
    if(!assets.includes(name)){res.writeHead(404);res.end();return}
    res.writeHead(200,{'Content-Type':name.endsWith('.html')?'text/html':name.endsWith('.wasm')?'application/wasm':'text/javascript','Cache-Control':'no-store','Access-Control-Allow-Origin':'*'})
    res.end(bytes[name])
  })
  await new Promise(r=>server.listen(0,'127.0.0.1',r))
  return [name,{server,url:`http://127.0.0.1:${server.address().port}/`,hashes:Object.fromEntries(Object.entries(bytes).map(([k,v])=>[k,hash(v)])),bytes:Object.fromEntries(Object.entries(bytes).map(([k,v])=>[k,v.length]))}]
})))
await mkdir(paths.output,{recursive:true})
const aaControl=assets.every(name=>hosts.baseline.hashes[name]===hosts.candidate.hashes[name])
const report={schema:1,status:'running',kind:aaControl?'identical-stock-aa-control':'baseline-candidate-comparison',engine:engineName,roundsRequested:rounds,viewport:{width:1280,height:800,dpr:1},origins:{},assetEquality:aaControl?'all four pinned release assets byte-identical':'candidate differs from baseline; per-asset identities recorded',limits:['Fresh isolated browser context and origin store per measured round; no warm HTTP-cache or restored-state claims.','Initial and edited screenshot timestamps bracket the actual PNG capture; later OCR checks are recorded separately and are not timing endpoints.','Write completion brackets observed pending=false after a pending edit and exact active-body readback from its descriptor ID.'],results:[],consoleErrors:[],requestFailures:[]}
for(const [name,host] of Object.entries(hosts))report.origins[name]={url:host.url,assets:host.hashes,bytes:host.bytes}
if(aaControl)assertSameAssets(hosts.baseline.hashes,hosts.candidate.hashes)
const ensureOcr=()=>{const r=spawnSync('tesseract',['--version'],{encoding:'utf8'});assert.equal(r.status,0,'tesseract required to qualify rendered pixels')}
ensureOcr()
const ocr=png=>{const r=spawnSync('tesseract',['stdin','stdout','--psm','6'],{input:png,encoding:'buffer',maxBuffer:4*1024*1024});assert.equal(r.status,0,`tesseract failed: ${r.stderr?.toString()}`);return r.stdout.toString('utf8').replace(/\s+/g,' ').trim()}
function pane(png,rect){const src=PNG.sync.read(png),[x,y,w,h]=rect;const out=new PNG({width:w,height:h});PNG.bitblt(src,out,x,y,w,h,0,0);return PNG.sync.write(out)}
const browserType=engineName==='chromium'?chromium:firefox
let browser
try{
  const env={...process.env,LIBGL_ALWAYS_SOFTWARE:'1',GALLIUM_DRIVER:'llvmpipe'}
  browser=await browserType.launch({headless:false,env,...(engineName==='chromium'?{chromiumSandbox:true,args:['--force-device-scale-factor=1']}:{firefoxUserPrefs:{'layout.css.devPixelsPerPx':'1'}})})
  report.browserVersion=browser.version()
  for(let round=1;round<=rounds;round++){
    const order=round%2?['baseline','candidate']:['candidate','baseline']
    for(const lane of order){
      const host=hosts[lane], pageErrors=[], requestFailed=[]
      const context=await browser.newContext({viewport:{width:1280,height:800},deviceScaleFactor:1})
      context.setDefaultTimeout(30000)
      const page=await context.newPage()
      await context.addInitScript(()=>{
        window.__speed={navigationStart:performance.now(),keyStart:null,db:[],lease:[]}
        document.addEventListener('keydown',e=>{if(window.__speed.armed&&window.__speed.keyStart===null&&!e.ctrlKey&&!e.metaKey)window.__speed.keyStart=performance.now()},true)
        const locks=navigator.locks
        if(locks?.request){const original=locks.request.bind(locks);locks.request=(name,options,callback)=>{const requested=performance.now();return original(name,options,lock=>{if(lock)window.__speed.lease.push({requested,granted:performance.now(),name});return callback(lock)})}}
        const txn=IDBDatabase.prototype.transaction
        IDBDatabase.prototype.transaction=function(...a){const t=performance.now(),tx=txn.apply(this,a),item={start:t,mode:typeof a[1]==='string'?a[1]:'readonly',stores:Array.from(a[0]||[]),complete:null,aborted:null};window.__speed.db.push(item);tx.addEventListener('complete',()=>item.complete=performance.now(),{once:true});tx.addEventListener('abort',()=>item.aborted=performance.now(),{once:true});return tx}
      })
      page.on('pageerror',e=>pageErrors.push(String(e)))
      page.on('console',m=>{if(m.type()==='error')pageErrors.push(m.text())})
      page.on('requestfailed',r=>requestFailed.push({url:r.url(),error:r.failure()?.errorText}))
      const requests=[];page.on('response',r=>{const u=new URL(r.url());if(u.origin===host.url.slice(0,-1))requests.push({url:u.href,status:r.status(),fromServiceWorker:r.fromServiceWorker()})})
      const start=Date.now()
      try{
        await page.goto(host.url,{waitUntil:'load'})
        await page.waitForFunction(()=>document.documentElement.dataset.ready==='true',null,{timeout:60000})
        const canvas=page.locator('canvas')
        const initialBox=await canvas.boundingBox();assert(initialBox&&initialBox.width===1280,'Canvas width differs from the split contract')
        const overhead=800-initialBox.height;assert(overhead>=0&&overhead<=40,'Unexpected HTML chrome reduces the editor viewport')
        if(overhead){await page.setViewportSize({width:1280,height:800+overhead});await page.waitForFunction(()=>document.querySelector('canvas')?.getBoundingClientRect().height===800)}
        await page.evaluate(()=>window.velocimd.set_ui_probe(true))
        await page.waitForFunction(()=>JSON.parse(window.velocimd.ui_snapshot()).regions?.editor)
        const navigationToAppReadyAndProbeMs=await page.evaluate(()=>performance.now()-window.__speed.navigationStart)
        const ui=await page.evaluate(()=>JSON.parse(window.velocimd.ui_snapshot()))
        const initial=await page.evaluate(()=>({state:JSON.parse(window.velocimd.snapshot()),doc:JSON.parse(window.velocimd.active_document()),ui:JSON.parse(window.velocimd.ui_snapshot())}))
        assert.equal(initial.doc.title,freshDraft.title,'Expected fresh empty-origin browser draft, not a restored/legacy seed')
        assert.equal(initial.doc.content,freshDraft.content,'Fresh draft must match src/app_state.rs:234')
        assert.equal(initial.state.documents.length,1)
        assert.equal(initial.state.mode,'Split')
        const box=await canvas.boundingBox();assert.equal(box.width,1280);assert.equal(box.height,800)
        const geometry={expected:{editor:[18,97,610,693],preview:[652,89,612,701]},observed:{editor:initial.ui.regions.editor,preview:initial.ui.regions.preview,editorPane:initial.ui.regions.editor_pane,previewPane:initial.ui.regions.preview_pane,viewport:initial.ui.viewport}}
        geometry.matchesExpected=JSON.stringify(geometry.observed.editor)===JSON.stringify(geometry.expected.editor)&&JSON.stringify(geometry.observed.preview)===JSON.stringify(geometry.expected.preview)
        const initialCaptureStartedAt=await page.evaluate(()=>performance.now())
        const initialPng=await canvas.screenshot()
        const initialPixelsAt=await page.evaluate(()=>performance.now())
        const initialOcr=ocr(initialPng)
        const initialOcrVerifiedAt=await page.evaluate(()=>performance.now())
        assert.match(initialOcr,/Velocimd/i,'Rendered initial pixels must OCR the source-backed # Velocimd heading')
        const basePath=join(paths.output,`${engineName}-r${String(round).padStart(2,'0')}-${lane}-initial.png`);await writeFile(basePath,initialPng)
        const previewRect=initial.ui.regions.preview,editorRect=initial.ui.regions.editor
        const beforePreview=pane(initialPng,previewRect)
        await canvas.click({position:{x:editorRect[0]+100,y:editorRect[1]+42}})
        await page.keyboard.press('Control+a')
        const marker=`Latency marker ${String(round).padStart(2,'0')}`
        await page.evaluate(()=>{window.__speed.armed=true})
        await page.keyboard.type(`# ${marker}`,{delay:0})
        await page.waitForFunction(expected=>JSON.parse(window.velocimd.active_document()).content===expected,`# ${marker}`)
        const accepted=await page.evaluate(()=>({accepted:performance.now(),keyStart:window.__speed.keyStart}))
        assert(accepted.keyStart!==null,'No real keyboard event observed')
        await page.waitForFunction(()=>JSON.parse(window.velocimd.snapshot()).pending===true)
        const pendingStart=await page.evaluate(()=>performance.now())
        const previewCaptureStartedAt=await page.evaluate(()=>performance.now())
        const previewPng=await canvas.screenshot()
        const previewCapturedAt=await page.evaluate(()=>performance.now())
        const previewText=ocr(pane(previewPng,previewRect)),previewDiff=countChangedRgbPixels(PNG.sync.read(beforePreview),PNG.sync.read(pane(previewPng,previewRect)))
        assert.match(previewText,new RegExp(marker.replace(/[.*+?^${}()|[\\]\\\\]/g,'\\\\$&'),'i'),'Changed opposite-pane pixels must OCR the real typed marker')
        assert(previewDiff>0,'Opposite preview pane pixels must change')
        const previewOcrVerifiedAt=await page.evaluate(()=>performance.now())
        const finalPath=join(paths.output,`${engineName}-r${String(round).padStart(2,'0')}-${lane}-edited.png`);await writeFile(finalPath,previewPng)
        await page.waitForFunction(()=>{const s=JSON.parse(window.velocimd.snapshot());return s.pending===false&&s.error===null})
        const pending=await page.evaluate(()=>({state:JSON.parse(window.velocimd.snapshot()),at:performance.now()}))
        assert.equal(pending.state.pending,false)
        const readback=await page.evaluate(async()=>{
          const result=await new Promise((resolve,reject)=>{const r=indexedDB.open('velocimd.browser-drafts.v2',1);r.onsuccess=()=>resolve(r.result);r.onerror=()=>reject(r.error)})
          try{return await new Promise((resolve,reject)=>{const tx=result.transaction(['session','documents'],'readonly'),s=tx.objectStore('session'),d=tx.objectStore('documents');let head;const hr=s.get('head');hr.onsuccess=()=>{head=JSON.parse(hr.result);const keys=head.documents.map(x=>x.id);const values=new Map();for(const id of keys){const br=d.get(id);br.onsuccess=()=>values.set(id,br.result)}tx.oncomplete=()=>resolve({head,documents:[...values]});};tx.onerror=()=>reject(tx.error);tx.onabort=()=>reject(tx.error)})}finally{result.close()}
        })
        const readbackAt=await page.evaluate(()=>performance.now())
        const active=activeDocumentBody(readback.head,readback.documents)
        assert.equal(active.descriptor.title,freshDraft.title);assert.equal(active.content,`# ${marker}`,'Read the active descriptor ID body, not an arbitrary getAll substring')
        const resourceTimings=await page.evaluate(()=>performance.getEntriesByType('resource').filter(r=>/velocimd\.js|velocimd_bg\.wasm|browser-store\.js/.test(r.name)).map(r=>({name:new URL(r.name).pathname,responseEnd:r.responseEnd,transferSize:r.transferSize,encodedBodySize:r.encodedBodySize,decodedBodySize:r.decodedBodySize})))
        const idbTransactions=await page.evaluate(()=>window.__speed.db)
        const dirtyWriteTransaction=[...idbTransactions].reverse().find(t=>t.mode==='readwrite'&&t.complete!==null)
        assert(dirtyWriteTransaction,'No completed real IndexedDB readwrite transaction observed')
        assert(dirtyWriteTransaction.start>=accepted.accepted&&dirtyWriteTransaction.complete<=pending.at,'Observed write transaction must be bracketed by accepted edit and app acknowledgment')
        const crossings={input:{keyDown:accepted.keyStart,acceptedSnapshot:accepted.accepted},initialPixels:{captureStart:initialCaptureStartedAt,captureEnd:initialPixelsAt,ocrVerified:initialOcrVerifiedAt},preview:{acceptedSnapshot:accepted.accepted,captureStart:previewCaptureStartedAt,captureEnd:previewCapturedAt,ocrVerified:previewOcrVerifiedAt},write:{dirtyPendingObserved:pendingStart,transactionStart:dirtyWriteTransaction.start,transactionComplete:dirtyWriteTransaction.complete,appAcknowledged:pending.at,independentDescriptorReadback:readbackAt}}
        const timing={navigationToAppReadyAndProbeMs,navigationToVerifiedInitialPixelsMs:initialPixelsAt,keyToAcceptedInputMs:accepted.accepted-accepted.keyStart,acceptedToStoreAckMs:pending.at-accepted.accepted,keyToStoreAckMs:pending.at-accepted.keyStart,keyToPreviewScreenshotMs:previewCapturedAt-accepted.keyStart,keyToPreviewOcrVerifiedMs:previewOcrVerifiedAt-accepted.keyStart,storeAckToReadbackMs:readbackAt-pending.at,dirtyPendingObservedAt:pendingStart,dirtyWriteTransaction,observedLease:await page.evaluate(()=>window.__speed.lease),idbTransactions,resourceTimings,requests}
        const result={round,lane,stateClass:'fresh-empty-origin/default-draft',geometry,initialTitle:initial.doc.title,fixtureSha256:hash(Buffer.from(initial.doc.content)),activeDescriptor:{id:active.descriptor.id,title:active.descriptor.title,revision:active.descriptor.revision,bodyBytes:active.descriptor.body_bytes,checksum:active.descriptor.checksum,bodySha256:hash(Buffer.from(active.body))},initialOcr,previewOcr:previewText,previewChangedRgbPixels:previewDiff,crossings,timing,images:{initial:basePath,initialSha256:hash(initialPng),edited:finalPath,editedSha256:hash(previewPng)},consoleErrors:pageErrors,requestFailures:requestFailed,elapsedWallMs:Date.now()-start}
        assert.deepEqual(pageErrors,[]);assert.deepEqual(requestFailed,[])
        assert(requests.some(r=>r.url.endsWith('/velocimd_bg.wasm')&&r.status===200),'Expected actual WASM transfer')
        assert(requests.some(r=>r.url.endsWith('/velocimd.js')&&r.status===200),'Expected actual JS transfer')
        report.results.push(result)
      }catch(error){report.status='failed';report.error=String(error);report.stack=error.stack;report.partialRequests=requests;throw error}
      finally{await context.close()}
    }
  }
  report.geometryContract={status:report.results.every(x=>x.geometry.matchesExpected)?'matched':'mismatch',expected:report.results[0]?.geometry.expected,observed:report.results[0]?.geometry.observed}
  report.status=report.results.length===rounds*2?'completed':'incomplete'
  if(report.geometryContract.status==='mismatch')report.qualification='completed-with-geometry-mismatch'
}catch(error){report.error=report.error||String(error);report.stack=report.stack||error.stack;throw error}
finally{
  if(browser)await browser.close().catch(()=>{})
  for(const host of Object.values(hosts))await new Promise(r=>host.server.close(r))
  report.completedAt=new Date().toISOString()
  await writeFile(join(paths.output,`${engineName}-${aaControl?'aa':'compare'}.json`),JSON.stringify(report,null,2)+'\n')
}
