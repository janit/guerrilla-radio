// Makes an encoder for a song and a locked message, exports it, opens the exported file as a listener would
// and reads the message from the song.
import fs from 'node:fs'
import assert from 'node:assert/strict'
import {Encoder,encoderFile,splitEncoder,wrap,unwrap,mixDown,RATE} from '../muzak.js'
import {codec,song,heard,secret,listen} from './common.mjs'

// the maker has the song, the message and the keyword
const room=await Encoder.room(codec,'normal',song.length,(await wrap({text:secret})).note.length)
assert.equal(room.times>=1,true,'the message fits the song')
const maker=await Encoder.make(codec,{name:'test',speed:'normal'},song,{text:secret},'hunter2')
const file=maker.file()
assert.deepEqual(splitEncoder(file).settings,maker.settings)
assert.deepEqual(encoderFile(file,maker.settings),file,'exporting an exported file changes nothing')
assert.equal(new TextDecoder('latin1').decode(file).includes('systeemia'),false,'the message is not in the file as text')
console.log(`encoder file: ${file.length} bytes, of them ${file.length-splitEncoder(file).codec.length} for this song and message; ${maker.parts} pieces of ${maker.frameSeconds.toFixed(0)} s`)

// the listener has the file and the keyword, and hears the song as 16-bit samples, starting somewhere in it
const listener=await Encoder.open(file)
assert.equal(await listener.mark(),await maker.mark())
assert.equal(listener.sealed,true,'without the keyword there is nothing to listen with')
assert.throws(()=>listener.listener())
assert.deepEqual(await listen(listener,heard,'wrong'),{locked:true},'a wrong keyword opens nothing')
assert.deepEqual(await listen(listener,heard,''),{locked:true},'no keyword opens nothing')
const got=await listen(listener,heard,'hunter2')
assert.equal(got&&got.text,secret)
console.log(`heard after ${got.seconds} s: ${got.text}`)
if(room.times>1){
 const late=await listen(listener,heard.subarray(RATE*7+1234),'hunter2')
 assert.equal(late&&late.text,secret,'the listener may come in anywhere')
}
