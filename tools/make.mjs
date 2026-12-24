// node tools/make.mjs song.wav encoder.muzak.wasm "message" [keyword] [speed] [tro] [tune] [back]
// With tro the message travels as a cracktro that scrolls it, and plays the tune if there is one
// ("784:265 880:265 0:530": pitch in Hz and milliseconds). back is a background from art.js.
// Makes an encoder for a song (16-bit, 48 kHz WAV) and a message, as the page does.
import fs from 'node:fs'
import {Encoder,mixDown} from '../muzak.js'
import {readWav} from '../test/wav.mjs'
import {cracktro,tuneOf} from '../tro.js'
import {BACKS} from '../art.js'

const [song,file,message,keyword='',speed='normal',tro,tune='',back]=process.argv.slice(2)
if(!message){console.error('usage: node tools/make.mjs song.wav encoder.muzak.wasm "message" [keyword] [speed] [tro]');process.exit(2)}
const codec=new Uint8Array(fs.readFileSync(new URL('../muzak.wasm',import.meta.url)))
const name=file.split('/').pop().replace(/\.muzak\.wasm$|\.wasm$/,'')
const encoder=await Encoder.make(codec,{name,speed},mixDown(readWav(song)),tro?{program:cracktro(message,tuneOf(tune),BACKS[back])}:{text:message},keyword)
fs.writeFileSync(file,encoder.file())
console.log(`wrote ${file}: ${encoder.parts} pieces of ${encoder.frameSeconds.toFixed(0)} s, ${Math.floor(encoder.frames/encoder.parts)} time(s) round, ${keyword?'locked':'open'}, mark ${await encoder.mark()}`)
