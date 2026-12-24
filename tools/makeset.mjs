// node tools/makeset.mjs encoder.muzak.wasm pieces "message" keyword [tune] [back] -- one.wav two.wav ...
// Makes one encoder for several songs (16-bit, 48 kHz WAV): the message travels as a cracktro, cut into `pieces`
// parts, and the parts are dealt out among the songs, so that every song is needed to hear it whole.
import fs from 'node:fs'
import {Encoder,mixDown} from '../muzak.js'
import {readWav} from '../test/wav.mjs'
import {cracktro,tuneOf} from '../tro.js'
import {BACKS} from '../art.js'

const args=process.argv.slice(2),cut=args.indexOf('--')
const [file,pieces,message,keyword='',tune='',back]=args.slice(0,cut),songs=args.slice(cut+1)
if(cut<0||!message||!songs.length){console.error('usage: node tools/makeset.mjs encoder.muzak.wasm pieces "message" keyword [tune] [back] -- one.wav two.wav ...');process.exit(2)}
const codec=new Uint8Array(fs.readFileSync(new URL('../muzak.wasm',import.meta.url)))
const name=file.split('/').pop().replace(/\.muzak\.wasm$|\.wasm$/,'')
const encoder=await Encoder.makeSet(codec,{name,speed:'dense'},songs.map(s=>mixDown(readWav(s))),{program:cracktro(message,tuneOf(tune),BACKS[back])},keyword,+pieces)
fs.writeFileSync(file,encoder.file())
const e=await Encoder.open(encoder.file());await e.unlock(keyword)
console.log(`wrote ${file}: ${e.parts} pieces of ${e.frameSeconds.toFixed(0)} s in ${e.songs} songs, ${e.frames} frames, ${(encoder.file().length/1024).toFixed(0)} KB, mark ${await e.mark()}`)
songs.forEach((s,j)=>console.log(`  ${s.split('/').pop()}: pieces ${e.partSongs.map((x,i)=>x===j?i+1:0).filter(Boolean).join(', ')}`))
