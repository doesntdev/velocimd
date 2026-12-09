import test from 'node:test'
import assert from 'node:assert/strict'
import { createHash } from 'node:crypto'
import { freshDraft, activeDocumentBody, countChangedRgbPixels, assertSameAssets } from './speed_browser_observer.mjs'

test('fresh default document is the source-backed initial draft',()=>{
  assert.equal(freshDraft.title,'Welcome.md')
  assert.match(freshDraft.content,/^# Velocimd\n/)
})
test('active body follows coherent descriptor index and checks descriptor integrity',()=>{
  const raw=JSON.stringify('active body')
  const descriptor={id:'42',title:'active.md',revision:7,body_bytes:Buffer.byteLength(raw),checksum:createHash('sha256').update(raw).digest('hex')}
  const other=JSON.stringify('not active')
  const head={active:1,documents:[{id:'1',title:'other.md'},descriptor]}
  assert.equal(activeDocumentBody(head,[['1',other],['42',raw]]).content,'active body')
  assert.throws(()=>activeDocumentBody(head,[['1',other]]),/body is missing/)
  assert.throws(()=>activeDocumentBody(head,[['42',JSON.stringify('corrupt')]]),/byte length differs|checksum differs/)
})
test('pixel oracle counts only RGB changes and rejects different dimensions',()=>{
  const rgba=(r,g,b,a=255)=>({width:1,height:1,data:Buffer.from([r,g,b,a])})
  assert.equal(countChangedRgbPixels(rgba(1,2,3,255),rgba(1,2,3,1)),0)
  assert.equal(countChangedRgbPixels(rgba(1,2,3),rgba(1,2,4)),1)
  assert.throws(()=>countChangedRgbPixels(rgba(1,2,3),{width:2,height:1,data:Buffer.alloc(8)}))
})
test('A/A gate compares complete byte-hash inventory',()=>{
  assert.equal(assertSameAssets({a:'1',b:'2'},{b:'2',a:'1'}),true)
  assert.throws(()=>assertSameAssets({a:'1'},{a:'2'}),/A\/A asset mismatch/)
  assert.throws(()=>assertSameAssets({a:'1'},{b:'1'}),/inventory/)
})
