// Packing, wrapping, and the programs that travel in a song
import fs from 'node:fs'
import assert from 'node:assert/strict'
import {Encoder,encoderFile,splitEncoder,wrap,unwrap,mixDown,RATE} from '../muzak.js'
import {cracktro,tuneOf,runnable,WIDE,HIGH,PICTURE} from '../tro.js'
import {BACKS} from '../art.js'
import {pack,unpack} from '../pack.js'
import {codec} from './common.mjs'

const bytes=new Uint8Array(300).map((_,i)=>i*7)
const packed=await wrap({name:'a.bin',bytes})
assert.deepEqual(await unwrap(packed.note,packed.flags,'',{}),{name:'a.bin',bytes})

// a cracktro: a program small enough for a song, which the page's screen can run
const program=cracktro('Muzak\nKaikki on systeemia!')
const tro=await wrap({program})
for(const n of [0,1,2,300,5000]){const b=new Uint8Array(n).map((_,i)=>i*i>>3);assert.deepEqual(unpack(pack(b)),b,`${n} bytes pack and unpack`)}
assert.deepEqual(await unwrap(tro.note,tro.flags,'',{}),{program})
assert.equal(program.length<500&&tro.note.length<400,true,'the cracktro stays small')
const screen=runnable(program)
screen.frame(1234)
const picture=new Uint8Array(screen.memory.buffer,PICTURE,WIDE*HIGH*4)
assert.equal(picture.every((v,i)=>i%4!==3||v===255),true,'every pixel is opaque')
assert.equal(new Set(new Uint32Array(screen.memory.buffer,PICTURE,WIDE*HIGH)).size>=6,true,'and there is something to see')
assert.equal(screen.pitch,null,'no tune was asked for')
const sings=runnable(cracktro('la',tuneOf('440:100 0:50 660:200')))
assert.deepEqual([0,90,110,120,170,175,360,395,410].map(t=>sings.pitch(t)>0?Math.round(sings.pitch(t)/220):0),[2,2,0,0,0,3,3,0,2],'a tune goes round, each note with its gap')
assert.throws(()=>tuneOf('440'),/not a note/)
for(const [k,b] of Object.entries(BACKS)){
 const run=runnable(cracktro('la',tuneOf('440:100'),b)),shot=t=>{run.frame(t);return new Uint32Array(run.memory.buffer,PICTURE,WIDE*HIGH).slice()}
 assert.equal(run instanceof Error,false,`the background ${k} runs`)
 // a day of it, and the far end of the clock, without leaving its memory
 for(const t of [0,8.64e7,2**31-1])assert.equal(shot(t).every(v=>v>>>24===255),true,`${k} is opaque`)
 const a=shot(1000),z=shot(2600)
 assert.equal(a.filter((v,i)=>v!==z[i]).length>WIDE*HIGH/10,true,`${k} moves`)
}
assert.equal(runnable(codec) instanceof Error,true,'the codec is no program for the screen')
