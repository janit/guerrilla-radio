// What must give nothing, open encoders, old files, and files that are no encoders
import fs from 'node:fs'
import assert from 'node:assert/strict'
import {Encoder,encoderFile,splitEncoder,wrap,unwrap,mixDown,RATE} from '../muzak.js'
import {codec,song,heard,secret,madeUp,listen} from './common.mjs'

const listener=await Encoder.make(codec,{name:'test',speed:'normal'},song,{text:secret},'hunter2')
// another song gives nothing, and so does silence
assert.equal(await listen(listener,madeUp(120,2),'hunter2'),null,'another song gives nothing')
assert.equal(await listen(listener,new Float32Array(RATE*60),'hunter2'),null,'silence gives nothing')

// an open message
const open=await Encoder.make(codec,{name:'open',speed:'fast'},song,{text:'no lock'},'')
assert.deepEqual(await listen(await Encoder.open(open.file()),heard,''),{seconds:(await listen(open,heard,'')).seconds,text:'no lock'})

// a file of version 2, from before the seal, still opens and reads: its lock is on the note
const old=await Encoder.open(new Uint8Array(fs.readFileSync(new URL('v2.muzak.wasm',import.meta.url))))
assert.equal(old.sealed,false)
assert.equal((await listen(old,heard,'hunter2')).text,'an old file')
assert.equal((await listen(old,heard,'wrong')).locked,true)

// a file of version 3, sealed but from before the song's key, still reads
const three=await Encoder.open(new Uint8Array(fs.readFileSync(new URL('v3.muzak.wasm',import.meta.url))))
assert.equal((await listen(three,heard,'hunter2')).text,'a file of version 3')
assert.equal((await listen(three,heard,'wrong')).locked,true)

// what is not an encoder, and what does not fit
await assert.rejects(Encoder.open(codec),/bare codec/)
await assert.rejects(Encoder.open(new Uint8Array([1,2,3,4,5,6,7,8,9])),/not an encoder file/)
await assert.rejects(Encoder.open(encoderFile(codec,{...open.settings,seg:1000})),/refuses/)
await assert.rejects(Encoder.open(encoderFile(codec,{...open.settings,speed:'sturdy',seg:8192})),/does not fit/)
await assert.rejects(Encoder.make(codec,{name:'long',speed:'sturdy'},song.subarray(0,RATE*40),{text:secret},''),/too short/)
