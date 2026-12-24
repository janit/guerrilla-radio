// node test/hear.mjs encoder.muzak.wasm recording.wav [keyword]
// Reads a recording (16-bit, 48 kHz WAV) with an encoder file, as the page's microphone would.
import fs from 'node:fs'
import {Encoder,unwrap,mixDown,RATE} from '../muzak.js'
import {readWav} from './wav.mjs'

const [file,recording,keyword='']=process.argv.slice(2)
const encoder=await Encoder.open(new Uint8Array(fs.readFileSync(file)))
const mono=mixDown(readWav(recording)),right=await encoder.unlock(keyword)
if(!right){console.log('locked, and this keyword does not open it');process.exit(2)}
const ear=encoder.listener()
let state=null
for(let at=0;at<mono.length;at+=RATE/4){
 state=ear.feed(mono.subarray(at,at+RATE/4))
 if(state.note){
  const found=await unwrap(state.note,state.flags,keyword,encoder.settings)
  console.log(`whole after ${((at+RATE/4)/RATE).toFixed(0)} s (best match ${state.best.toFixed(2)}, song key answers turned round ${state.flips}): `+(found.locked?'locked, and this keyword does not open it':found.program?`a program of ${found.program.length} bytes for the page's screen`:found.bytes?`file ${found.name}, ${found.bytes.length} bytes`:found.text))
  process.exit(found.locked?2:0)
 }
}
console.log(`not whole: ${state.have} of ${state.count} pieces, best match ${state.best.toFixed(2)}, song key answers turned round ${state.flips}`)
process.exit(1)
