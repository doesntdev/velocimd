#!/usr/bin/env node
// Matched-state geometry control for the T08 browser comparison.
import assert from 'node:assert/strict'
import {createServer} from 'node:http'
import {readFile,mkdir,writeFile} from 'node:fs/promises'
import {createHash} from 'node:crypto'
import {spawnSync} from 'node:child_process'
import {resolve,join,dirname} from 'node:path'
import {fileURLToPath} from 'node:url'
import {chromium,firefox} from 'playwright'
import {PNG} from 'pngjs'

const root=resolve(dirname(fileURLToPath(import.meta.url)),'..')
const repo=resolve(root,'../../..')
const fixture=await readFile(join(repo,'tests/parity/fixture.md'),'utf8')
const contract=JSON.parse(await readFile(join(repo,'tests/parity/contract.json'),'utf8'))
const assets=['index.html','velocimd.js','velocimd_bg.wasm','browser-store.js']
const hash=b=>createHash('sha256').update(b).digest('hex')
const args=Object.fromEntries(process.argv.slice(2).map((v,i,a)=>v.startsWith('--')?[v.slice(2),a[i+1]]:[]).filter(x=>x.length))
assert(args.baseline&&args.candidate&&args.output,'Use --baseline --candidate --output')
const inputs={baseline:resolve(args.baseline),candidate:resolve(args.candidate),output:resolve(args.output)}
const hosted={}
for(const lane of ['baseline','candidate']){
  const bytes=Object.fromEntries(await Promise.all(assets.map(async name=>[name,await readFile(join(inputs[lane],name))])))
  const server=createServer((req,res)=>{const path=new URL(req.url,'http://127.0.0.1').pathname;const name=path==='/'?'index.html':path.slice(1);if(!assets.includes(name)){res.writeHead(404).end();return}res.writeHead(200,{'Content-Type':name.endsWith('.html')?'text/html':name.endsWith('.wasm')?'application/wasm':'text/javascript','Cache-Control':'no-store','Access-Control-Allow-Origin':'*'});res.end(bytes[name])})
  await new Promise(r=>server.listen(0,'127.0.0.1',r))
  hosted[lane]={server,url:`http://127.0.0.1:${server.address().port}/`,hashes:Object.fromEntries(Object.entries(bytes).map(([n,b])=>[n,hash(b)]))}
}
await mkdir(inputs.output,{recursive:true})
const report={schema:1,status:'running',purpose:'separate matched-state geometry control; not a timing sample',state:{source:'tests/parity/fixture.md',fixtureSha256:hash(Buffer.from(fixture)),title:'parity.md',mode:'Split',light:false,split_ratio:0.5,viewport:contract.viewport},geometryTolerancePoints:contract.geometryTolerancePoints,engines:{},origins:Object.fromEntries(Object.entries(hosted).map(([k,v])=>[k,{url:v.url,assets:v.hashes}]))}
const expected={editor:[18,97,610,693],preview:[652,89,612,701]}
try{
  for(const [engineName,engine] of [['chromium',chromium],['firefox',firefox]]){
    const env={...process.env,LIBGL_ALWAYS_SOFTWARE:'1',GALLIUM_DRIVER:'llvmpipe'}
    const browser=await engine.launch({headless:false,env,...(engineName==='chromium'?{chromiumSandbox:true,args:['--force-device-scale-factor=1']}:{firefoxUserPrefs:{'layout.css.devPixelsPerPx':'1'}})})
    const laneResults={}
    try{
      for(const lane of ['baseline','candidate']){
        const errors=[]
        const context=await browser.newContext({viewport:{width:1280,height:800},deviceScaleFactor:1})
        context.setDefaultTimeout(30000)
        await context.addInitScript(({fixture})=>{localStorage.setItem('velocimd.browser-drafts.v1',JSON.stringify({version:1,documents:[{title:'parity.md',content:fixture}],active:0,mode:'Split',split_ratio:0.5,light:false}));localStorage.setItem('velocimd.parity.seeded','true')}, {fixture})
        const page=await context.newPage()
        page.on('pageerror',e=>errors.push(String(e)))
        page.on('console',m=>{if(m.type()==='error')errors.push(m.text())})
        try{
          await page.goto(hosted[lane].url,{waitUntil:'load'})
          await page.waitForFunction(()=>document.documentElement.dataset.ready==='true',null,{timeout:60000})
          await page.evaluate(()=>window.velocimd.set_ui_probe(true))
          await page.waitForFunction(()=>JSON.parse(window.velocimd.ui_snapshot()).regions?.editor)
          const app=await page.evaluate(()=>({state:JSON.parse(window.velocimd.snapshot()),doc:JSON.parse(window.velocimd.active_document()),ui:JSON.parse(window.velocimd.ui_snapshot())}))
          assert.equal(app.doc.title,'parity.md');assert.equal(app.doc.content,fixture,'Geometry control must use exact parity fixture bytes')
          assert.equal(app.state.mode,'Split');assert.equal(app.state.documents.length,1)
          assert.deepEqual(app.ui.viewport,[1280,800]);assert.equal(app.ui.pixels_per_point,1)
          const box=await page.locator('canvas').boundingBox();assert(box&&box.width===1280&&box.height===800,'Unexpected application canvas bounds')
          const screenshotStarted=await page.evaluate(()=>performance.now())
          const png=await page.locator('canvas').screenshot()
          const screenshotEnded=await page.evaluate(()=>performance.now())
          const observed={editor:app.ui.regions.editor,preview:app.ui.regions.preview,editor_pane:app.ui.regions.editor_pane,preview_pane:app.ui.regions.preview_pane,divider:app.ui.regions.divider,viewport:app.ui.viewport}
          const matchesExpected=JSON.stringify(observed.editor)===JSON.stringify(expected.editor)&&JSON.stringify(observed.preview)===JSON.stringify(expected.preview)
          const img=PNG.sync.read(png);assert.equal(img.width,1280);assert.equal(img.height,800)
          const path=join(inputs.output,`${engineName}-${lane}-parity-split.png`);await writeFile(path,png)
          const rival=await context.newPage()
          const rivalErrors=[]
          rival.on('pageerror',e=>rivalErrors.push(String(e)))
          await rival.goto(hosted[lane].url,{waitUntil:'load'})
          await rival.waitForFunction(()=>document.querySelector('#error')?.textContent.includes('Another Velocimd editor is open'),null,{timeout:30000})
          const leaseCheck={status:'passed',error:await rival.locator('#error').textContent(),ready:await rival.evaluate(()=>document.documentElement.dataset.ready==='true'),consoleErrors:rivalErrors}
          assert.equal(leaseCheck.ready,false,'Second same-origin tab must not become an editor while lease is held')
          assert.deepEqual(rivalErrors,[])
          await rival.close()
          laneResults[lane]={state:{title:app.doc.title,contentSha256:hash(Buffer.from(app.doc.content)),contentBytes:Buffer.byteLength(app.doc.content),mode:app.state.mode,light:app.state.light,split_ratio:app.state.split_ratio},observed,expected,matchesExpected,screenshot:{path,sha256:hash(png),captureStartMs:screenshotStarted,captureEndMs:screenshotEnded,ocrCheck:'not used as screenshot endpoint'},leaseCheck,consoleErrors:errors}
          assert.deepEqual(errors,[])
        }finally{await context.close()}
      }
      assert.deepEqual(laneResults.baseline.state,laneResults.candidate.state,'Baseline and candidate must be the same stored document/state')
      report.engines[engineName]={version:browser.version(),lanes:laneResults,geometryComparison:{status:laneResults.baseline.matchesExpected&&laneResults.candidate.matchesExpected?'matched':'mismatch',baselineEqualsCandidate:JSON.stringify(laneResults.baseline.observed)===JSON.stringify(laneResults.candidate.observed),expected}}
    }finally{await browser.close()}
  }
  report.status='completed'
  report.geometryContract='Geometry is checked against unchanged native Split reference rectangles; no tolerance or oracle change.'
  if(Object.values(report.engines).some(e=>e.geometryComparison.status==='mismatch'))report.qualification='matched-state-control-completed-with-geometry-mismatch'
}catch(error){report.status='failed';report.error=String(error);report.stack=error.stack;throw error}
finally{
  for(const value of Object.values(hosted))await new Promise(r=>value.server.close(r))
  report.completedAt=new Date().toISOString()
  await writeFile(join(inputs.output,'geometry-control.json'),JSON.stringify(report,null,2)+'\n')
}
