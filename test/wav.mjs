import fs from 'node:fs'
import assert from 'node:assert/strict'
import {RATE} from '../muzak.js'

// A 16-bit 48 kHz WAV file as channels
export function readWav(path){
 const b=fs.readFileSync(path),dv=new DataView(b.buffer,b.byteOffset,b.length)
 let at=12,ch=1
 while(at<b.length-8){
  const id=b.toString('latin1',at,at+4),n=dv.getUint32(at+4,true)
  if(id==='fmt '){ch=dv.getUint16(at+10,true);assert.equal(dv.getUint32(at+12,true),RATE,'the WAV must be 48 kHz')}
  if(id==='data'){
   const frames=Math.floor(Math.min(n,b.length-at-8)/2/ch),out=[...Array(ch)].map(()=>new Float32Array(frames))
   for(let i=0;i<frames;i++)for(let c=0;c<ch;c++)out[c][i]=dv.getInt16(at+8+(i*ch+c)*2,true)/32768
   return out
  }
  at+=8+n+(n&1)
 }
 throw new Error('no sound in '+path)
}
