// A cracktro as a WebAssembly program small enough to travel in a song: the text going past on a sine across
// the middle of a black screen, with the few letters it needs inside it, a tune if it is given one, and a
// moving background if it is given one (art.js). cracktro(text, tune, back) writes the program;
// runnable(bytes) checks that a program is one the page's screen can run.
//
// What the screen asks of a program: no imports; an export "m", a memory, and an export "f", a function of the
// time in milliseconds that leaves a picture of 320 by 256 pixels, four bytes each (red, green, blue, alpha),
// at byte 1024 of the memory. A program with a tune also exports "a", a function of the time in milliseconds
// that gives the pitch to sound at that moment in Hz, or 0 for none; the screen sounds it as a buzzer would.
import {VALUES,FACTOR,COLOURS} from './art.js'
export const WIDE=320,HIGH=256,PICTURE=1024

// 3 by 5 letters, rows from the top, '#' is ink
const FONT={
 A:'.#.#.#####.##.#',B:'##.#.###.#.###.',C:'.###..#..#...##',D:'##.#.##.##.###.',E:'####..##.#..###',F:'####..##.#..#..',
 G:'.###..#.##.#.##',H:'#.##.#####.##.#',I:'###.#..#..#.###',J:'..#..#..##.#.#.',K:'#.##.###.#.##.#',L:'#..#..#..#..###',
 M:'#.#####.##.##.#',N:'##.#.##.##.##.#',O:'.#.#.##.##.#.#.',P:'##.#.###.#..#..',Q:'.#.#.##.####.##',R:'##.#.###.#.##.#',
 S:'.###...#...###.',T:'###.#..#..#..#.',U:'#.##.##.##.####',V:'#.##.##.##.#.#.',W:'#.##.##.#####.#',X:'#.##.#.#.#.##.#',
 Y:'#.##.#.#..#..#.',Z:'###..#.#.#..###',0:'####.##.##.####',1:'.#.##..#..#.###',2:'##...#.#.#..###',3:'##...#.#...###.',
 4:'#.##.####..#..#',5:'####..##...###.',6:'.###..####.####',7:'###..#.#..#..#.',8:'####.#####.####',9:'####.####..###.',
 '.':'.............#.','!':'.#..#..#.....#.','?':'##...#.#.....#.',',':'..........#.#..','-':'......###......','*':'...#.#.#.#.#...',
 ':':'....#.....#....',"'":'.#..#..........','+':'....#.###.#....','/':'..#..#.#.#..#..',
}
// letters this font cannot draw become ones it can
const plain=text=>text.toUpperCase().replace(/[ÅÄ]/g,'A').replace(/Ö/g,'O').replace(/[^\S\n]+/g,' ')

const leb=n=>{const out=[];do{let b=n&127;n>>>=7;if(n)b|=128;out.push(b)}while(n);return out}
const sleb=n=>{const out=[];for(;;){const b=n&127;n>>=7;if((n===0&&!(b&64))||(n===-1&&b&64)){out.push(b);return out}out.push(b|128)}}
const section=(id,body)=>[id,...leb(body.length),...body]
const name=s=>[s.length,...[...s].map(c=>c.charCodeAt(0))]
const I32=0x7f
// the instructions used
const c=n=>[0x41,...sleb(n)],get=i=>[0x20,i],set=i=>[0x21,i],tee=i=>[0x22,i],call=i=>[0x10,i]
const add=0x6a,sub=0x6b,mul=0x6c,divu=0x6e,and=0x71,or=0x72,shl=0x74,shrs=0x75,shru=0x76,remu=0x70,eqz=0x45,ltu=0x49,lts=0x48,gts=0x4a,select=0x1b,end=0x0b
const low=n=>[...c(n),and],down=n=>[...c(n),shru],downs=n=>[...c(n),shrs],times=n=>[...c(n),mul],over=n=>[...c(n),divu],rest=n=>[...c(n),remu]
const divs=0x6d,loop=[0x03,0x40],when=[0x04,0x40],again=d=>[0x0d,d]

// how many pixels a dot of a letter is across, and where the top of the line of text lies when it is at rest
const DOT=6,TOP=(HIGH-7*DOT)>>1
// n squared times this, shifted down by SHIFT, has two low bits that look random and seldom stay from one n to the next
const STEP=969,SHIFT=11
// everything the program knows lies after the picture
const DATA=PICTURE+WIDE*HIGH*4
const load8=at=>[0x2d,0,...leb(DATA+at)]

// A tune as text, "784:265 880:265 0:530": pitch in Hz (0 is a rest) and milliseconds, note after note
export function tuneOf(words){
 const notes=String(words||'').trim().split(/[\s,]+/).filter(Boolean).map(w=>{
  const [hz,ms]=w.split(':').map(Number)
  if(!(hz>=0&&hz<=20000&&ms>=5&&ms<=1275))throw new Error(`"${w}" is not a note: write pitch:milliseconds, as in 784:265`)
  return{hz:Math.round(hz),ms:Math.round(ms/5)*5}
 })
 if(notes.length>600)throw new Error('the tune is too long')
 return notes
}

// A tune on a grid: its steps, a byte each: twice a small whole number that stands for the pitch, plus one in the
// last step of a note, which ends in a gap. Pitches that belong together are near small ratios, so whole numbers
// times `factor` come within a few cents of them; the whole tune may sit up to a third of a semitone off.
// Returns {unit, factor, steps}.
function grid(tune){
 const slots=tune.map(n=>n.ms*1.15),shortest=Math.min(...slots)
 let unit=0
 for(let d=1;d<=8&&!unit;d++){
  const u=shortest/d
  if(slots.every(s=>Math.abs(s/u-Math.round(s/u))<0.12))unit=u
 }
 if(!unit)unit=shortest/8
 const count=slots.map(s=>Math.max(1,Math.round(s/unit)))
 // the length of the whole is what must be right
 unit=Math.max(1,Math.round(slots.reduce((a,b)=>a+b,0)/count.reduce((a,b)=>a+b,0)))
 const pitches=[...new Set(tune.map(n=>n.hz))].filter(Boolean)
 let best={worst:1e9,factor:1}
 for(let factor=200;factor>=1;factor--){
  if(pitches.some(hz=>hz/factor>127.4))break
  const cents=pitches.map(hz=>1200*Math.log2(Math.max(1,Math.round(hz/factor))*factor/hz))
  const spread=pitches.length?Math.max(...cents)-Math.min(...cents):0
  if(cents.every(v=>Math.abs(v)<35)&&spread<best.worst-0.5)best={worst:spread,factor}
  // near enough: smaller numbers pack better
  if(best.worst<12)break
 }
 return{unit,factor:best.factor,steps:tune.flatMap((n,i)=>Array.from({length:count[i]},(_,k)=>Math.min(127,Math.round(n.hz/best.factor))*2+(k===count[i]-1?1:0)))}
}

// ---- the frame's locals: 0 the time, 1 four times the pixel's number, 2 x, 3 y, 4 the colour, 5 to 9 spare
const t=get(0),x=get(2),y=get(3)
// The wall: pictures side by side without end, each row three on from the one above, so that any three by three
// of them are all nine. A cell is 4096 units. The camera flies along it and in and out; it passes over the middle
// of a picture whenever it is nearest. 5 across, in cells, 6 down, in cells, 7 the column of the art.
const wall=(b,A0,colour,beat=0)=>{
 const n=b.size,count=beat?b.count/2:b.count,wide=n*4096
 return[
  // units to a pixel: near when small
  ...c(n*32),...t,...down(4),...call(0),sub,...set(7),
  ...y,...c(HIGH/2),sub,...get(7),mul,...c(wide*3.5),add,...down(12),...set(6),
  // all of it sways, as a flag does
  ...x,...c(WIDE/2+20),sub,...get(7),mul,...t,...times(n*2),add,...t,...down(2),...get(6),...times(4),add,...call(0),...times(32),add,...down(12),
  ...get(6),...over(n),...times(n*3),add,...rest(n*count),...tee(7),
  ...(beat?[...set(8),...get(7),...over(n),...step(beat),...posed(n,[...get(7),...over(n)],[...get(8),...rest(n)])]:[]),
  ...times(n),...get(6),...rest(n),add,...load8(A0),
  ...colour(n)]
}
// Three rows of figures. 7 the row, 5 units to a pixel, 6 down in cells. hop: how many cells up they are now, or
// null for swaying (those who hop stand clear of the text: the nearest row is in front of it); column: turns the cell across into the art's column
const rows=(b,A0,hop,column)=>[
 ...y,...down(1),...c(16),shl,...set(4),...c(0),...set(7),
 ...loop,
  ...c(3),...get(7),sub,...times(320),...set(5),
  ...y,...(hop?[...get(7),...get(7),mul,...times(35),sub,...c(6),sub]:[...get(7),...times(14),sub,...c(24),sub]),...get(5),mul,...downs(12),...(hop?[...hop,add]:[]),...tee(6),...c(b.size),ltu,...when,
   ...x,...t,...get(7),...c(1),add,mul,...down(6),add,...get(5),mul,...(hop?[]:[...t,...down(2),...get(6),...times(4),add,...call(0),...times(32),add]),...down(12),
   ...column,...times(b.size),...get(6),add,...load8(A0),...tee(8),...when,
    ...get(8),...times(FACTOR),...low(0xfcfcfc),...c(2),...get(7),sub,shru,...set(4),
   end,
  end,
  ...get(7),...c(1),add,...tee(7),...c(3),lts,...again(0),
 end]
// Two poses a picture, and each may be seen in a mirror. step: from a figure's number to what it does on this beat,
// at random and seldom the same twice running, into 9: the low bit is the pose and the next one the mirror. posed:
// the art's column for a figure and a cell across it
const step=(beat,time=t)=>[...times(5),...time,...over(beat),add,...tee(9),...get(9),mul,...times(STEP),...down(SHIFT),...set(9)]
const posed=(n,figure,across)=>[...figure,...times(2),...get(9),...low(1),add,...times(n),...c(n-1),...across,sub,...across,...get(9),...low(2),select,add]
const hopping=(beat,height,time=t)=>[...time,...rest(beat),...tee(8),...c(beat),...get(8),sub,mul,...over(beat*beat/(4*height)|0)]
const own=beat=>[...t,...get(7),...times(beat/3|0),add]
const rgb=(r,g,b)=>r|g<<8|b<<16
const WAYS={
 // a singer between two dancers, 6 pixels a cell, in front of windows that move half as far as they do when the
 // camera swings, over a floor that lights up in patches on the beat. 5 across, 6 down, 7 the figure
 stage:(b,A0,beat)=>[
  ...x,...t,...down(5),...call(0),...tee(8),...downs(5),add,...c(107),add,...tee(5),...rest(107),...c(53),sub,...set(6),
  // the floor
  ...c(rgb(226,178,182)),...c(rgb(146,120,176)),...get(5),...down(4),...t,...over(beat),add,...y,...down(3),mul,...low(3),select,
  // hills outside, so far away that they stand still while the windows slide past them
  ...c(rgb(164,132,214)),...c(rgb(210,184,242)),
  ...y,...x,...call(0),...downs(3),...x,...times(3),...call(0),...downs(4),add,...c(112),add,gts,select,
  // a window's panes, between the bars, under a pointed arch
  ...c(rgb(114,94,164)),
  ...get(6),...get(6),mul,...tee(7),...y,...times(32),lts,...get(7),...c(2100),lts,and,...get(6),...low(15),...c(1),gts,and,...y,...low(15),...c(1),gts,and,...y,...c(168),lts,and,select,
  ...y,...c(204),gts,select,...set(4),
  // the figures, 120 pixels apart, each drifting on its own and a third of a beat behind the next; the singer,
  // number 3 in the middle, is on the beat
  ...x,...get(8),...downs(4),add,...c(260),add,...tee(5),...over(120),...tee(7),...step(beat,own(beat)),
  ...get(5),...rest(120),...c(6),sub,...t,...down(3),...get(7),...times(85),add,...call(0),...downs(5),sub,...over(6),...set(5),
  ...y,...c(HIGH-b.tall*6-8),sub,...hopping(beat,6,own(beat)),add,...tee(6),...c(b.tall*6),ltu,...get(5),...c(b.size),ltu,and,...when,
   ...posed(b.size,[...get(7),...low(1)],get(5)),...times(b.tall),...get(6),...over(6),add,...load8(A0),...tee(8),...when,
    ...get(8),0x28,0,...leb(DATA+A0+b.cells.length-4),...set(4),
   end,
  end],
 // the wall with everyone in it dancing
 alive:(b,A0,beat)=>wall(b,A0,WAYS.wallColour,beat),
 // behind the figures: stripes that stay with the screen, far away, in a colour of the picture's own
 wall:(b,A0)=>wall(b,A0,WAYS.wallColour),
 wallColour:n=>[
  ...times(FACTOR),...tee(5),...get(7),...over(n),...c(3),add,...times(0x241c34),...x,...y,add,...down(4),...low(1),shru,...low(0x5c3c7c),...get(5),select,...set(4)],
 // two tones a picture; the tones go round
 posters:(b,A0)=>wall(b,A0,n=>[
  ...set(5),...c(0xe0e0e0),...c(0x3c1c3c),...get(5),select,...get(7),...over(n),...t,...down(10),add,...times(0x35711d),and,...get(5),...times(0x606060/VALUES.a),or,...set(4)]),
 // rows of dancers, the far ones small, dark and slow, swaying
 crowd:(b,A0)=>rows(b,A0,null,[...get(7),...times(b.size),add,...rest(b.size*b.count)]),
 // the same rows with steps instead of swaying, and a hop from each step to the next
 dancers:(b,A0,beat)=>rows(b,A0,
  hopping(beat,2.5),
  [...tee(8),...down(4),...get(7),add,...step(beat),
   ...posed(b.size,[...get(8),...down(4),...get(7),add,...rest(b.count/2)],[...get(8),...low(b.size-1)])]),
}

// text: its lines go past one after the other. tune: [{hz, ms}], played round and round as a buzzer plays it:
// each note is followed by a short gap. back: one of BACKS in art.js, or nothing for a black screen.
export function cracktro(text,tune=[],back=null){
 const lines=plain(String(text)).split('\n').map(l=>l.trim()).filter(Boolean)
 if(!lines.length)throw new Error('a cracktro needs some text')
 const scroll=[...lines.join(' ')+' '].map(ch=>FONT[ch]?ch:' ')
 // the letters in use, each as it turns up: four bytes, one a column, the last of them the gap; the lowest bit is
 // the dot over the letter's top
 const used=[...new Set(scroll)]
 const glyphs=used.flatMap(ch=>[0,1,2,3].map(k=>ch===' '||k>2?0:[0,1,2,3,4].reduce((n,r)=>n|(FONT[ch][r*3+k]==='#'?2<<r:0),0)))
 const words=scroll.map(ch=>used.indexOf(ch)*4),wide=used.length>64
 if(wide)throw new Error('too many different letters')
 // a tune is notes, or a grid already made ({unit, factor, steps}, as grid() makes it)
 const sings=tune.steps?tune.steps.length>0:tune.length>0,g=sings?(tune.steps?tune:grid(tune)):{steps:[]}
 const S0=glyphs.length,N0=S0+words.length,A0=N0+g.steps.length
 const data=[...glyphs,...words,...g.steps,...(back?back.cells:[]),...(back&&back.tall?Object.values(COLOURS).flatMap(v=>[...v,0]):[])]

 // s(a): a sine of sorts, period 256, -197 to 197: a cubic through its three zeros. 0xc0 makes a signed byte.
 const sine=[1,1,I32,...get(0),0xc0,...tee(1),...c(16384),...get(1),...get(1),mul,sub,mul,...downs(12),end]
 // f(t): draws; what it returns means nothing, but so all three functions are of one type
 const frame=[1,9,I32,
  ...loop,
   ...get(1),...down(2),...rest(WIDE),...set(2),
   ...get(1),...over(WIDE*4),...set(3),
   ...(back?WAYS[back.way](back,A0,sings?g.unit*4:512):[...c(0),...set(4)]),
   // the text on a black ribbon across the middle, on a sine. 5 the row of dots, 6 the column
   ...y,...x,...t,...down(2),add,...call(0),...downs(back&&back.calm?5:4),sub,...c(back&&back.top||TOP),sub,...over(DOT),...tee(5),...c(7),ltu,...when,
    ...x,...t,...down(3),add,...over(DOT),...tee(6),...down(2),...rest(words.length),...load8(S0),...get(6),...low(3),add,...load8(0),...get(5),shru,...low(1),
    ...(back&&back.ink?[...c(back.ink),mul,...c(0x2e1a1a),or]:[...get(5),...times(40),...c(0xffff00),or,mul]),...set(4),
   end,
   ...get(1),...get(4),...c(-16777216),or,0x36,0,...leb(PICTURE),
   ...get(1),...c(4),add,...tee(1),...c(WIDE*HIGH*4),lts,...again(0),
  end,...get(0),end]
 // a(t): the pitch at this moment
 const pitch=sings?[1,1,I32,
  ...get(0),...over(g.unit),...rest(g.steps.length),...load8(S0+words.length),...tee(1),...down(1),...times(g.factor),
  ...get(1),...low(1),eqz,...get(0),...rest(g.unit),...c(g.unit*0.8|0),ltu,or,mul,end]:[]
 const body=f=>[...leb(f.length),...f]
 return new Uint8Array([0,0x61,0x73,0x6d,1,0,0,0,
  ...section(1,[1,0x60,1,I32,1,I32]),
  ...section(3,sings?[3,0,0,0]:[2,0,0]),
  ...section(5,[1,0,...leb(Math.ceil((DATA+data.length)/65536))]),
  ...section(7,sings?[3,...name('m'),2,0,...name('f'),0,1,...name('a'),0,2]:[2,...name('m'),2,0,...name('f'),0,1]),
  ...section(10,sings?[3,...body(sine),...body(frame),...body(pitch)]:[2,...body(sine),...body(frame)]),
  ...section(11,[1,0,...c(DATA),end,...leb(data.length),...data]),
 ])
}

// A program the screen can run: {memory, frame, pitch} (pitch only if it has a tune), or an Error saying what is
// wrong with it
export function runnable(bytes){
 let module
 try{module=new WebAssembly.Module(bytes)}catch(e){return new Error('the program is not WebAssembly: '+e.message)}
 if(WebAssembly.Module.imports(module).length)return new Error('the program asks for things the screen does not give')
 const kinds=Object.fromEntries(WebAssembly.Module.exports(module).map(e=>[e.name,e.kind]))
 if(kinds.m!=='memory'||kinds.f!=='function')return new Error('the program is not one for this screen')
 const {m,f,a}=new WebAssembly.Instance(module,{}).exports
 if(m.buffer.byteLength<PICTURE+WIDE*HIGH*4)return new Error('the program has no room for a picture')
 return{memory:m,frame:f,pitch:kinds.a==='function'?a:null}
}

// Shows a program on a canvas and sounds its tune until stop() is called. Browsers keep a page silent until it
// has been clicked or typed in: the sound starts then.
export function show(run,canvas){
 const g=canvas.getContext('2d'),from=performance.now()
 let on=true,ctx=null,osc=null,gain=null,now=-1
 if(run.pitch){
  ctx=new AudioContext()
  osc=new OscillatorNode(ctx,{type:'square',frequency:440});gain=new GainNode(ctx,{gain:0})
  osc.connect(gain).connect(ctx.destination);osc.start()
 }
 const wake=()=>{if(ctx&&ctx.state==='suspended')ctx.resume()}
 addEventListener('pointerdown',wake);addEventListener('keydown',wake)
 requestAnimationFrame(function frame(t){
  if(!on)return
  const ms=Math.max(0,t-from)|0
  try{
   run.frame(ms)
   g.putImageData(new ImageData(new Uint8ClampedArray(run.memory.buffer,PICTURE,WIDE*HIGH*4),WIDE,HIGH),0,0)
   if(osc){
    const hz=Math.min(20000,Math.max(0,run.pitch(ms)|0))
    if(hz!==now){
     now=hz
     if(hz)osc.frequency.setValueAtTime(hz,ctx.currentTime)
     gain.gain.setTargetAtTime(hz?0.06:0,ctx.currentTime,0.004)
    }
   }
  }catch(e){return stop()}
  requestAnimationFrame(frame)
 })
 const stop=()=>{on=false;removeEventListener('pointerdown',wake);removeEventListener('keydown',wake);if(ctx)ctx.close()}
 return{stop,silent:()=>!!ctx&&ctx.state==='suspended'}
}
