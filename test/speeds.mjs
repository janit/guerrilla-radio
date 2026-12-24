// The song played too fast or too slow
import fs from 'node:fs'
import assert from 'node:assert/strict'
import {Encoder,encoderFile,splitEncoder,wrap,unwrap,mixDown,RATE} from '../muzak.js'
import {codec,song,heard,secret,listen} from './common.mjs'

const listener=await Encoder.make(codec,{name:'test',speed:'normal'},song,{text:secret},'hunter2')
// a player that runs fast or slow: the song comes out shorter or longer, and higher or lower
const played=speed=>Float32Array.from({length:Math.floor((heard.length-1)/speed)},(_,i)=>{const t=i*speed,n=Math.floor(t);return heard[n]+(heard[n+1]-heard[n])*(t-n)})
for(const speed of [0.948,0.9973,1.031]){
 const off=await listen(listener,played(speed),'hunter2')
 assert.equal(off&&off.text,secret,`the song played at ${speed} of its speed`)
}
assert.equal(await listen(listener,played(1.12),'hunter2'),null,'far off its speed the song gives nothing')
