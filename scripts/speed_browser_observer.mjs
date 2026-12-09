import assert from 'node:assert/strict'
import { createHash } from 'node:crypto'

export const freshDraft={title:'Welcome.md',content:'# Velocimd\n\nA fast Markdown reader/editor in Rust.\n\n- Tabs\n- Command palette\n- Edit / preview / split modes\n- TOML themes\n'}
export function activeDocumentBody(head,documents){
  assert(head&&Array.isArray(head.documents),'Missing coherent session head')
  assert(Number.isInteger(head.active)&&head.active>=0&&head.active<head.documents.length,'Invalid active index')
  const descriptor=head.documents[head.active]
  assert(descriptor&&typeof descriptor.id==='string','Missing active descriptor')
  const entry=documents.find(([id])=>id===descriptor.id)
  assert(entry,'Active descriptor body is missing')
  assert.equal(typeof entry[1],'string','Active descriptor body is not serialized text')
  const content=JSON.parse(entry[1])
  assert.equal(typeof content,'string','Active descriptor body is not a serialized string')
  assert.equal(Buffer.byteLength(entry[1]),descriptor.body_bytes,'Active descriptor byte length differs')
  assert.equal(createHash('sha256').update(entry[1]).digest('hex'),descriptor.checksum,'Active descriptor checksum differs')
  return {descriptor,body:entry[1],content}
}
export function countChangedRgbPixels(a,b){
  assert.equal(a.width,b.width);assert.equal(a.height,b.height)
  assert.equal(a.data.length,b.data.length)
  let count=0
  for(let i=0;i<a.data.length;i+=4)if(a.data[i]!==b.data[i]||a.data[i+1]!==b.data[i+1]||a.data[i+2]!==b.data[i+2])count++
  return count
}
export function assertSameAssets(baseline,candidate){
  assert.deepEqual(Object.keys(baseline).sort(),Object.keys(candidate).sort(),'A/A assets differ in inventory')
  for(const name of Object.keys(baseline))assert.equal(baseline[name],candidate[name],`A/A asset mismatch: ${name}`)
  return true
}
