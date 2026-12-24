// node tools/makestream.mjs song.wav encoder.muzak.wasm "text" [keyword] [pieces]
// Makes an encoder for a song whose text can be read piece by piece as it is heard: the text is not packed, and
// each piece is scrambled only by its own frame's key (which the song gives).
import fs from 'node:fs'
import {Encoder,mixDown} from '../muzak.js'
import {readWav} from '../test/wav.mjs'
const [song,file,message,keyword='',pieces='0']=process.argv.slice(2)
if(!message){console.error('usage: node tools/makestream.mjs song.wav encoder.muzak.wasm "text" [keyword] [pieces]');process.exit(2)}
const codec=new Uint8Array(fs.readFileSync(new URL('../muzak.wasm',import.meta.url)))
const name=file.split('/').pop().replace(/\.muzak\.wasm$|\.wasm$/,'')
const e=await Encoder.makeSet(codec,{name,speed:'dense',open:true},[mixDown(readWav(song))],{text:message},keyword,+pieces)
fs.writeFileSync(file,e.file())
console.log(`wrote ${file}: ${e.parts} pieces of ${e.frameSeconds.toFixed(0)} s, ${e.frames} frames (${(e.frames/e.parts).toFixed(1)} times round), mark ${await e.mark()}`)
