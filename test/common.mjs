// What the tests share: a made-up song, and a listener that takes it in as the page does
import fs from 'node:fs'
import {Encoder,unwrap,RATE} from '../muzak.js'

export const codec=new Uint8Array(fs.readFileSync(new URL('../muzak.wasm',import.meta.url)))

// Something with notes, noise and beats in it
export function madeUp(seconds,key){
 const n=RATE*seconds,x=new Float32Array(n)
 let seed=key,noise=0
 const rnd=()=>{seed=(seed*1664525+1013904223)>>>0;return seed/2**32-0.5}
 const tune=Array.from({length:64},()=>[220,247,277,330,370,392,440,494][Math.floor((rnd()+0.5)*8)])
 for(let i=0;i<n;i++){
  const t=i/RATE,beat=t*2%1,note=tune[Math.floor(t*2)%64]
  noise=0.7*noise+0.3*rnd()
  let v=0
  for(let h=1;h<=12;h++)v+=Math.sin(2*Math.PI*note*h*t)/h
  x[i]=0.12*v*Math.exp(-2*beat)+0.25*noise*Math.exp(-12*beat)+0.05*rnd()
 }
 return x
}
export async function listen(encoder,mono,keyword){
 if(!await encoder.unlock(keyword))return{locked:true}
 const ear=encoder.listener()
 for(let at=0;at<mono.length;at+=RATE/4){
  const state=ear.feed(mono.subarray(at,at+RATE/4))
  if(state.note)return{seconds:(at+RATE/4)/RATE,...await unwrap(state.note,state.flags,keyword,encoder.settings)}
 }
 return null
}

export const song=madeUp(120,1)
export const heard=song.map(v=>Math.round(v*32767)/32767)
export const secret='Kaikki on systeemia. Meet at the old pier at midnight. Åäö € 🦫'
