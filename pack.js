// A small, slow, strong packer for things that travel in a song, where a byte takes a quarter of a second. It
// guesses every bit from what came before it: a dozen models each look at another part of the past, a mixer
// weighs them by how well they have done, and an arithmetic coder writes down only the surprise. The unpacker is
// here in the page, so its size costs the song nothing.
//
// packed: the length (7 bits a byte, low first), the stride, the far stride, the coder's bytes. A stride is a
// distance at which the data is alike: the near one is, say, the height of a picture's column, and the far one, in
// fours, a whole picture, when the next is the same figure in another pose. The packer tries the likely ones.
//
// Both ends must come to the very same guesses, so there is nothing here that browsers may round differently:
// only + - * / on numbers, and tables made with those.

// squash(x)=65536/(1+e^-x) for x in 1/256 steps from -12 to 12, and its inverse; e^x by halving and squaring
const exp=x=>{let y=x/1024,r=1+y*(1+y/2*(1+y/3*(1+y/4)));for(let i=0;i<10;i++)r*=r;return r}
const SPAN=12*256
const SQUASH=Float64Array.from({length:2*SPAN+1},(_,i)=>1/(1+exp((SPAN-i)/256)))
const squash=x=>{const i=Math.floor(x*256+0.5)+SPAN;return SQUASH[i<0?0:i>2*SPAN?2*SPAN:i]}
const STRETCH=(()=>{const t=new Float64Array(4096);let i=0;for(let k=0;k<4096;k++){const p=(k+0.5)/4096;while(i<2*SPAN&&SQUASH[i]<p)i++;t[k]=(i-SPAN)/256}return t})()
const stretch=p=>STRETCH[Math.min(4095,Math.floor(p*4096))]

export const TUNING={rate:0.012,first:0.2,limit:9,start:0.55,sure:0,other:0.008,trust:2}

// What each model looks at: back(n) is the byte n places ago, s the stride
const MODELS=[
 ()=>0,
 b=>b(1),
 b=>b(1)|b(2)<<8,
 b=>b(1)|b(2)<<8|b(3)<<16,
 b=>(b(1)|b(2)<<8|b(3)<<16)+b(4)*0x1000193,
 b=>b(2)|1<<24,
 b=>b(3)|2<<24,
 b=>b(2)|b(3)<<8|3<<24,
 b=>b(1)|b(3)<<8|4<<24,
 (b,s)=>b(s)|5<<24,
 (b,s)=>b(s)|b(1)<<8|6<<24,
 (b,s)=>b(s)|b(1)<<8|b(s-1)<<16|7<<24,
 (b,s)=>b(s)|b(1)<<8|b(s+1)<<16|8<<24,
 (b,s,f)=>f?b(f)|b(1)<<8|9<<24:0,
 (b,s,f)=>f?b(f)|b(f-1)<<8|b(1)<<16|10<<24:0,
 (b,s,f)=>f?b(f)|b(1)<<8|b(s)<<16|11<<24:0,
]

function guesser(stride,far,T){
 const N=MODELS.length+1,past=[],back=n=>past[past.length-n]||0
 const seen=MODELS.map(()=>new Map()),weights=new Map(),others=new Map(),x=new Float64Array(N),slots=new Array(N-1)
 let keys=[],bits=1,w=null,o=null,one=0.5,two=0.5,match=0
 const begin=()=>{
  keys=MODELS.map(m=>m(back,stride,far))
  // the longest earlier stretch that ends as the past ends: the byte after it is likely to come again
  if(match&&past[match]===past[past.length-1])match++
  else match=0
  if(!match){
   const n=past.length
   for(let i=n-1;i>=3;i--)if(past[i-1]===past[n-1]&&past[i-2]===past[n-2]&&past[i-3]===past[n-3]){match=i;break}
  }
 }
 begin()
 return{
  guess(){
   let sum=0,known=0
   for(let i=0;i<N-1;i++){
    const key=keys[i]*256+bits
    let s=seen[i].get(key)
    if(!s)seen[i].set(key,s=[0.5,0])
    slots[i]=s
    if(s[1])known=i
    // a model that has seen this before speaks up the more often it has
    x[i]=s[1]?stretch(s[0])*(1+T.sure*(s[1]<4?s[1]:4)/4):0
   }
   x[N-1]=0
   if(match){
    const next=past[match]|256
    let len=0
    while(len<16&&match-len>0&&past[match-1-len]===past[past.length-1-len])len++
    if(next>>(8-(31-Math.clz32(bits)))===bits)x[N-1]=((next>>(7-(31-Math.clz32(bits))))&1?1:-1)*(len<16?len:16)/T.trust
   }
   w=weights.get(known)
   if(!w)weights.set(known,w=new Float64Array(N).fill(T.start/4))
   // a second opinion, from weights that go by the place in the byte
   o=others.get(bits)
   if(!o)others.set(bits,o=new Float64Array(N).fill(T.start/4))
   let also=0
   for(let i=0;i<N;i++){sum+=w[i]*x[i];also+=o[i]*x[i]}
   one=squash(sum);two=squash(also)
   const guess=squash((sum+also)/2)
   return guess<1/4096?1/4096:guess>4095/4096?4095/4096:guess
  },
  learn(bit){
   const err=(bit-one)*T.rate,too=(bit-two)*T.other
   for(let i=0;i<N;i++){w[i]+=err*x[i];o[i]+=too*x[i]}
   for(const s of slots){s[1]++;s[0]+=(bit-s[0])/(s[1]<T.limit?s[1]+T.first:T.limit)}
   bits=bits<<1|bit
   if(bits>255){past.push(bits&255);bits=1;begin()}
  },
 }
}

function encode(bytes,stride,far,T){
 const g=guesser(stride,far,T),out=[]
 let lo=0,hi=0xffffffff
 for(const byte of bytes)for(let i=7;i>=0;i--){
  const bit=byte>>i&1,mid=lo+Math.floor((hi-lo)*g.guess())
  if(bit)hi=mid;else lo=mid+1
  g.learn(bit)
  while(Math.floor(lo/0x1000000)===Math.floor(hi/0x1000000)){out.push(Math.floor(hi/0x1000000));lo=lo%0x1000000*256;hi=hi%0x1000000*256+255}
 }
 // the fewest bytes that land between lo and hi; the unpacker reads zeros after the end
 for(let n=0;n<=4;n++){
  const unit=2**(32-8*n),v=Math.ceil(lo/unit)*unit
  if(v<=hi){for(let k=0;k<n;k++)out.push(Math.floor(v/2**(24-8*k))%256);break}
 }
 while(out.length&&out[out.length-1]===0)out.pop()
 return out
}

// The strides worth trying: where most bytes are as they were that far back
function likely(bytes,all,most){
 const same=all.map(d=>{let n=0;for(let k=d;k<bytes.length;k++)if(bytes[k]===bytes[k-d]&&bytes[k])n++;return[n,d]})
 return same.sort((a,b)=>b[0]-a[0]).slice(0,most).map(v=>v[1])
}

export function pack(bytes,T=TUNING){
 let best=null
 const attempt=(s,f)=>{const out=encode(bytes,s,f,T);if(!best||out.length<best.out.length)best={s,f,out}}
 for(const s of new Set([12,16,...likely(bytes,Array.from({length:32},(_,i)=>i+1),4)]))attempt(s,0)
 const near=best.s
 for(const f of likely(bytes,Array.from({length:120},(_,i)=>(i+8)*4),6))attempt(near,f)
 const size=[];let n=bytes.length
 do{size.push(n&127|(n>127?128:0));n>>=7}while(n)
 return new Uint8Array([...size,best.s,best.f/4,...best.out])
}

export function unpack(packed,T=TUNING){
 let at=0,n=0,shift=0,b
 do{b=packed[at++];n|=(b&127)<<shift;shift+=7}while(b&128&&shift<21)
 const near=packed[at++],far=packed[at++]*4,g=guesser(near,far,T),out=new Uint8Array(n),next=()=>at<packed.length?packed[at++]:(at++,0)
 let lo=0,hi=0xffffffff,v=0
 for(let i=0;i<4;i++)v=v*256+next()
 for(let k=0;k<n;k++){
  let byte=0
  for(let i=0;i<8;i++){
   const mid=lo+Math.floor((hi-lo)*g.guess()),bit=v<=mid?1:0
   if(bit)hi=mid;else lo=mid+1
   g.learn(bit);byte=byte<<1|bit
   while(Math.floor(lo/0x1000000)===Math.floor(hi/0x1000000)){lo=lo%0x1000000*256;hi=hi%0x1000000*256+255;v=v%0x1000000*256+next()}
  }
  out[k]=byte
  // broken data must not keep the page busy
  if(at>packed.length+8)throw new Error('the packed data ends too soon')
 }
 return out
}
