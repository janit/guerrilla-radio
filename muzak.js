// Drives the codec (muzak.wasm): makes an encoder for a song and a message, opens encoder files, listens.
// No page in here, so the tests run it in Node as it is.
//
// The song is never changed. An encoder file is the codec with one more section at its end, named "muzak":
// the settings as JSON, and in them the score, which is the message folded against the way the song moves.
// To read the message one needs the encoder file, the keyword, and the song itself playing.
export const RATE=48000
import {pack,unpack} from './pack.js'
const SECTION='muzak'
const text=new TextEncoder(),untext=new TextDecoder()

export const SPEEDS={
 dense:{label:'Dense',about:'for a file, a cable or a loudspeaker right next to the microphone',seg:2048,pat:4,sync:12,body:69},
 fast:{label:'Fast',about:'for a quiet room or a cable',seg:2048,pat:3,sync:12,body:40},
 normal:{label:'Normal',about:'for a loudspeaker and a microphone in the same room',seg:4096,pat:2,sync:12,body:28},
 sturdy:{label:'Sturdy',about:'for a big, noisy or echoing room',seg:8192,pat:2,sync:12,body:20},
}

const hex=bytes=>[...bytes].map(b=>b.toString(16).padStart(2,'0')).join('')
const toBase64=bytes=>{let s='';for(let i=0;i<bytes.length;i+=0x8000)s+=String.fromCharCode(...bytes.subarray(i,i+0x8000));return btoa(s)}
const fromBase64=s=>Uint8Array.from(atob(s),c=>c.charCodeAt(0))

// The sections of a WebAssembly file: [{id, name, start, end, body}]
function sections(bytes){
 if(bytes.length<8||bytes[0]!==0||bytes[1]!==0x61||bytes[2]!==0x73||bytes[3]!==0x6d)throw new Error('this is not an encoder file')
 const leb=at=>{let v=0,shift=0,b;do{b=bytes[at++];v|=(b&127)<<shift;shift+=7}while(b&128&&at<bytes.length);return[v>>>0,at]}
 const out=[]
 let at=8
 while(at<bytes.length){
  const start=at,id=bytes[at]
  let size;[size,at]=leb(at+1)
  const end=at+size
  if(end>bytes.length)throw new Error('the encoder file is cut short')
  let name='',body=at
  if(id===0){let n;[n,body]=leb(at);name=untext.decode(bytes.subarray(body,body+n));body+=n}
  out.push({id,name,start,end,body})
  at=end
 }
 return out
}
function lebBytes(v){const out=[];do{let b=v&127;v>>>=7;if(v)b|=128;out.push(b)}while(v);return out}

// The codec alone, and the settings found in the file (null when it is the bare codec)
export function splitEncoder(bytes){
 const all=sections(bytes),mine=all.filter(s=>s.id===0&&s.name===SECTION)
 let settings=null
 if(mine.length){
  try{settings=JSON.parse(untext.decode(bytes.subarray(mine[mine.length-1].body,mine[mine.length-1].end)))}catch(e){throw new Error('the settings in the encoder file cannot be read')}
 }
 const keep=all.filter(s=>!(s.id===0&&s.name===SECTION))
 const codec=new Uint8Array(8+keep.reduce((n,s)=>n+s.end-s.start,0))
 codec.set(bytes.subarray(0,8))
 let at=8
 for(const s of keep){codec.set(bytes.subarray(s.start,s.end),at);at+=s.end-s.start}
 return{codec,settings}
}
// The codec with these settings at its end: the file to hand to whoever should be able to listen
export function encoderFile(codec,settings){
 const name=text.encode(SECTION),json=text.encode(JSON.stringify(settings))
 const inner=new Uint8Array([...lebBytes(name.length),...name,...json]),size=lebBytes(inner.length)
 const base=splitEncoder(codec).codec
 const out=new Uint8Array(base.length+1+size.length+inner.length)
 out.set(base);out.set([0,...size],base.length);out.set(inner,base.length+1+size.length)
 return out
}

async function load(codec,settings){
 let instance
 try{instance=(await WebAssembly.instantiate(codec,{})).instance}catch(e){throw new Error('the encoder file does not load: '+e.message)}
 const f=instance.exports
 for(const name of ['memory','version','configure','make_score','score_room','listen','hear','found'])if(!(name in f))throw new Error('this WebAssembly file is not a muzak encoder')
 if(![2,3,4,5,6].includes(f.version()))throw new Error('this encoder is of another kind than this page knows')
 const e=new Encoder()
 e.codec=codec;e.settings=settings;e.f=f
 const seed=String(settings.seed||'')
 if(!/^[0-9a-f]{16}$/.test(seed))throw new Error('the seed in the encoder file is not 16 hex digits')
 if(f.configure(settings.seg|0,settings.pat|0,settings.sync|0,settings.body|0,+settings.lo,+settings.hi,parseInt(seed.slice(0,8),16),parseInt(seed.slice(8),16))!==0)throw new Error('the encoder file has settings the codec refuses: '+e.error())
 return e
}

// Turns sound at `from` samples a second into sound at `to`, a block at a time, for a browser that will not
// record at the codec's rate. Straight lines between samples: the bands the codec listens to are far below either rate.
export function resampler(from,to){
 if(from===to)return block=>block
 const step=from/to
 let t=0,last=0
 return block=>{
  const n=block.length,out=new Float32Array(Math.max(0,Math.ceil((n-t)/step)))
  // position p counts from the sample before this block (`last`), so p=1 is block[0]
  let k=0,p=t
  for(;p<n&&k<out.length;p+=step,k++){
   const i=Math.floor(p),f=p-i,a=i===0?last:block[i-1],b=block[i]
   out[k]=a+(b-a)*f
  }
  t=p-n;if(n)last=block[n-1]
  return k===out.length?out:out.subarray(0,k)
 }
}

const place0=f=>f.heard(7)>=0?0:-1

export class Encoder{
 // Opens an encoder file
 static async open(bytes){
  const {codec,settings}=splitEncoder(bytes)
  if(!settings)throw new Error('this file is the bare codec: it has no song and no message in it. Make an encoder from it first.')
  if(typeof settings.score!=='string'&&typeof settings.sealed!=='string')throw new Error('the encoder file has no score')
  const e=await load(codec,settings)
  if(typeof settings.sealed==='string')return e
  e.score=fromBase64(settings.score)
  e.listener()
  return e
 }
 // Whether the score is still under its seal: nothing can be heard until unlock() has opened it
 get sealed(){return!this.score}
 // The codec's format: 4 and up scramble with keys the song gives
 get version(){return this.f.version()}
 // Opens the seal with the keyword. Returns whether it was the right one. Files without a seal need no unlocking.
 async unlock(keyword){
  if(typeof this.settings.sealed!=='string')return true
  const score=await unseal(fromBase64(this.settings.sealed),keyword,this.settings.seed)
  if(!score)return false
  this.score=score
  this.listener()
  return true
 }
 // How much of a song a message needs with this speed: {frames, parts, times, seconds, frameSeconds}
 static async room(codec,speed,samples,noteBytes){
  const e=await load(splitEncoder(codec).codec,{...SPEEDS[speed],lo:400,hi:8000,seed:'0'.repeat(16)})
  const frames=e.f.frames_in(Math.min(samples,2**31-1)),parts=Math.ceil((noteBytes+4)/e.frameData)
  return{frames,parts,times:Math.floor(frames/parts),seconds:parts*e.frameSeconds,frameSeconds:e.frameSeconds}
 }
 // Makes an encoder for this song and this message. mono: the song as a Float32Array at 48 kHz.
 // message: {text} or {name, bytes}. keyword: empty for an open message.
 static async make(codec,settings,mono,message,keyword){return Encoder.makeSet(codec,settings,[mono],message,keyword)}
 // Makes one encoder for several songs (codecs from version 5 on): the message is cut into `pieces` parts (more
 // when it needs more) and the parts dealt out among the songs, so every song is needed to hear it whole.
 // open: each piece can be read as soon as it is heard (codecs from version 5 on; the note is then not packed)
 static async makeSet(codec,{name,speed='normal',lo=400,hi=8000,open=false},monos,message,keyword,pieces=0){
  const s=SPEEDS[speed]
  if(!s)throw new Error('unknown speed')
  const settings={v:3,name:String(name||'encoder').slice(0,60),speed,seg:s.seg,pat:s.pat,sync:s.sync,body:s.body,lo:+lo,hi:+hi,
   seed:hex(crypto.getRandomValues(new Uint8Array(8))),locked:!!keyword}
  const e=await load(splitEncoder(codec).codec,settings),f=e.f
  // where in the song the first frame is: older codecs began at the start
  settings.start=f.lead_seconds?f.lead_seconds():0
  if(open&&!f.open_parts)throw new Error('this codec cannot make an encoder read piece by piece')
  const {note,flags}=await wrap(message,{plain:open})
  // ask for the room first: the memory may move when it grows
  if(monos.length>1&&!f.make_set_score)throw new Error('this codec makes encoders for one song only')
  for(const mono of monos){
   const at=f.song_room(mono.length)
   new Float32Array(f.memory.buffer,at,mono.length).set(mono)
   if(f.make_set_score)f.song_done()
  }
  const at=f.note_room(note.length)
  new Uint8Array(f.memory.buffer,at,note.length).set(note)
  const size=f.make_set_score?f.make_set_score(flags,pieces,open?1:0):f.make_score(flags)
  if(size<0)throw new Error(e.error())
  e.score=new Uint8Array(f.memory.buffer,f.score(),size).slice()
  if(keyword)settings.sealed=toBase64(await seal(e.score,keyword,settings.seed))
  else settings.score=toBase64(e.score)
  return e
 }
 error(){return untext.decode(new Uint8Array(this.f.memory.buffer,this.f.error(),this.f.error_len()))}
 file(){return encoderFile(this.codec,this.settings)}
 get frameSeconds(){return this.f.frame_seconds()}
 // Seconds into the song where the first frame begins
 get start(){return+this.settings.start||0}
 get frameData(){return this.f.frame_data()}
 get parts(){return this.score?this.score[0]:0}
 get frames(){return this.score?this.score[2]|this.score[3]<<8:0}
 // A short mark of the encoder, to compare two files by eye
 async mark(){
  const {name,...rest}=this.settings
  return hex(new Uint8Array(await crypto.subtle.digest('SHA-256',text.encode(JSON.stringify(Object.keys(rest).sort().map(k=>[k,rest[k]]))))).slice(0,4))
 }

 // Starts listening. feed(mono Float32Array) returns the state after it.
 listener(){
  const f=this.f
  let at=f.score_room(this.score.length)
  new Uint8Array(f.memory.buffer,at,this.score.length).set(this.score)
  if(f.listen()!==0)throw new Error(this.error())
  // which song carries each part, the songs counted from 0 (one song before version 5)
  this.songs=f.songs?f.songs():1
  this.partSongs=Array.from({length:this.parts},(_,i)=>f.part_song?f.part_song(i):0)
  return{
   feed:mono=>{
    at=f.heard_room(mono.length)
    new Float32Array(f.memory.buffer,at,mono.length).set(mono)
    const good=f.hear(),count=f.heard(2)
    const state={good,level:f.heard(0),best:f.heard(6),have:f.heard(1),count,flags:f.heard(3),misheard:f.heard(5),place:f.heard(7),frames:f.heard(8),speed:f.version()>=3?f.heard(9):1,flips:f.version()>=4?f.heard(10):0,song:f.version()>=5?f.heard(11):place0(f),
     // how well the song lines up with the score lately (0 to 1, -1 when its place is not known), how much stood out as the start of
     // a frame over the last three seconds (0 to 1), frames found that did not open: codecs that have them
     signal:f.signal?f.signal():-1,ping:f.version()>=6?f.heard(12):-1,pinged:f.version()>=6&&f.heard(13)>0,searching:f.searching?f.searching():0,garbled:f.garbled?f.garbled():0,
     parts:Array.from({length:count},(_,i)=>!!f.part_here(i)),
     live:Array.from(new Int8Array(f.memory.buffer,f.live(),f.live_len())),note:null}
    if(f.heard(4))state.note=new Uint8Array(f.memory.buffer,f.found(),f.found_len()).slice()
    return state
   },
   // Each piece of the note as it was, once heard, or null (encoders made open; null for others). The last piece ends
   // in the note's CRC-32, 4 bytes.
   pieces:()=>{
    if(!f.open_parts||!f.open_parts())return null
    return Array.from({length:f.heard(2)},(_,i)=>{const n=f.part_len(i);return n<0?null:new Uint8Array(f.memory.buffer,f.part(i),n).slice()})
   },
   // the bytes of every part heard so far, as they travel (null for a part not here); a closed note's parts are
   // its packed bytes, which mean something only together, but show how much has come
   bytes(){
    return Array.from({length:f.heard(2)},(_,i)=>{const n=f.part_len(i);return n<0?null:new Uint8Array(f.memory.buffer,f.part(i),n).slice()})
   },
   // What has been heard of the note, to keep and give back to a later listener (codecs from version 4 on;
   // older ones keep nothing)
   keep:()=>{
    if(!f.keep)return null
    const n=f.keep()
    return n?new Uint8Array(f.memory.buffer,f.kept(),n).slice():null
   },
   restore:bytes=>{
    if(!f.restore||!bytes||!bytes.length)return false
    const at=f.kept_room(bytes.length)
    new Uint8Array(f.memory.buffer,at,bytes.length).set(bytes)
    return f.restore()===1
   },
  }
 }
}

// ---------------------------------------------------------------- the message
// A note is a kind letter and the payload: "t" and text, "w" and a WebAssembly program for the page's screen
// (the original project scrolled it as a cracktro), or "f", the file's name, a zero byte and the file.
// It is packed (pack.js: the note is then "z" and the packed note) or deflated (flag 0x40) when that makes it smaller.
//
// The lock is on the encoder's score, not on the note: without the keyword there is nothing to listen with. The
// keyword and the encoder's seed go through PBKDF2 (SHA-256, 400 000 rounds) and HKDF into an AES-256-GCM key. Every
// encoder has a seed of its own, so a key is used once and the nonce can be zeros. A wrong keyword fails the tag.
// Files of version 2 have an open score and a locked note (flag 0x80); unwrap() still reads those.
export const LOCKED=0x80,DEFLATED=0x40

const squeeze=async(data,how)=>new Uint8Array(await new Response(new Blob([data]).stream().pipeThrough(new how('deflate-raw'))).arrayBuffer())

async function keys(keyword,seed){
 const raw=await crypto.subtle.importKey('raw',text.encode(keyword.normalize('NFC')),'PBKDF2',false,['deriveBits'])
 const bits=new Uint8Array(await crypto.subtle.deriveBits({name:'PBKDF2',hash:'SHA-256',salt:text.encode('cricket-muzak/2/'+seed),iterations:200000},raw,512))
 return{
  aes:await crypto.subtle.importKey('raw',bits.slice(0,32),'AES-CTR',false,['encrypt','decrypt']),
  mac:await crypto.subtle.importKey('raw',bits.slice(32),{name:'HMAC',hash:'SHA-256'},false,['sign']),
 }
}
const counter=check=>{const c=new Uint8Array(16);c.set(check);return c}

async function sealKey(keyword,seed){
 const typed=await crypto.subtle.importKey('raw',text.encode(keyword.normalize('NFC')),'PBKDF2',false,['deriveBits'])
 const root=await crypto.subtle.deriveBits({name:'PBKDF2',hash:'SHA-256',salt:text.encode('cricket-muzak/3/'+seed),iterations:400000},typed,256)
 return crypto.subtle.deriveKey({name:'HKDF',hash:'SHA-256',salt:new Uint8Array(0),info:text.encode('score')},await crypto.subtle.importKey('raw',root,'HKDF',false,['deriveKey']),{name:'AES-GCM',length:256},false,['encrypt','decrypt'])
}
async function seal(score,keyword,seed){
 return new Uint8Array(await crypto.subtle.encrypt({name:'AES-GCM',iv:new Uint8Array(12)},await sealKey(keyword,seed),score))
}
// The score, or null when the keyword is wrong
async function unseal(sealed,keyword,seed){
 if(!keyword)return null
 const key=await sealKey(keyword,seed)
 try{return new Uint8Array(await crypto.subtle.decrypt({name:'AES-GCM',iv:new Uint8Array(12)},key,sealed))}catch(e){return null}
}

// message: {text} or {program} or {name, bytes}. Returns {note, flags}.
export async function wrap(message,{plain=false}={}){
 const note=message.program?new Uint8Array([0x77,...message.program]):message.bytes?new Uint8Array([...text.encode('f'+message.name.replace(/\0/g,'')),0,...message.bytes]):text.encode('t'+message.text)
 // a note read piece by piece as it is heard is left as it is: a piece of a packed note means nothing alone
 if(plain)return{note,flags:0}
 const small=await squeeze(note,CompressionStream),tight=note.length<=16384?new Uint8Array([0x7a,...pack(note)]):note
 if(tight.length<Math.min(note.length,small.length))return{note:tight,flags:0}
 return small.length<note.length?{note:small,flags:DEFLATED}:{note,flags:0}
}

// Returns {text} or {program} or {name, bytes}, or {locked:true} when the keyword does not open it
export async function unwrap(note,flags,keyword,settings){
 if(flags&LOCKED){
  if(!keyword||note.length<6)return{locked:true}
  const k=await keys(keyword,settings.seed),check=note.slice(0,6)
  const plain=new Uint8Array(await crypto.subtle.decrypt({name:'AES-CTR',counter:counter(check),length:64},k.aes,note.slice(6)))
  const sum=new Uint8Array(await crypto.subtle.sign('HMAC',k.mac,plain))
  if(check.some((b,i)=>b!==sum[i]))return{locked:true}
  note=plain
 }
 if(flags&DEFLATED)note=await squeeze(note,DecompressionStream)
 if(note[0]===0x7a)note=unpack(note.subarray(1))
 if(note[0]===0x66){
  const zero=note.indexOf(0)
  return{name:untext.decode(note.subarray(1,zero))||'file',bytes:note.slice(zero+1)}
 }
 if(note[0]===0x77)return{program:note.slice(1)}
 return{text:untext.decode(note.subarray(1))}
}

export function mixDown(channels){
 const mono=new Float32Array(channels[0].length)
 for(const c of channels)for(let i=0;i<mono.length;i++)mono[i]+=c[i]/channels.length
 return mono
}
