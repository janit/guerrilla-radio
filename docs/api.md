# The API

Two layers: `muzak.js`, which most code should use, and the codec's own WebAssembly exports underneath it. `muzak.js` runs the same in browsers and in Node 20+ (it needs `WebAssembly`, Web Crypto and `CompressionStream`).

## muzak.js

```js
import {Encoder, RATE, SPEEDS, resampler, mixDown, wrap, unwrap, splitEncoder, encoderFile} from './muzak.js'
```

### Receiving

```js
const encoder = await Encoder.open(bytes)          // an encoder file, Uint8Array
if (!await encoder.unlock('the secret key')) throw new Error('wrong key')
const ear = encoder.listener()
// feed mono sound at 48 kHz (RATE), in blocks of any size, as it comes
const state = ear.feed(block)                       // Float32Array
```

`state` after each block:

| Field | Meaning |
|---|---|
| `have`, `count` | parts of the message heard, and in all |
| `parts` | for each part, whether it is here |
| `place` | the frame of the song heard last (−1 for none yet) |
| `frames` | frames in the song |
| `level`, `best` | how well the frame heard last matched (0 when none lately), and the best so far |
| `speed` | how fast the song is playing, 1 as made |
| `signal` | 0 to 1, how well the sound lines up with the song lately; −1 when its place is not known |
| `searching` | 0 to 1, how much of the last 3 seconds looked like the start of a frame |
| `ping`, `pinged` | how well the song's opening matches (0 to 1; −1 when the encoder keeps none), and whether it was recognised |
| `garbled` | frames whose start was found but that did not open |
| `note`, `flags` | the whole note, once every part is in and it checks out (`null` until then) |

Then `await unwrap(state.note, state.flags, key, encoder.settings)` gives `{text}`, `{name, bytes}` or `{program}`.

For an **open** encoder (each part readable as it is heard), `ear.pieces()` returns each part's bytes as they were in the note, or `null` while a part is missing. The first part starts with the note's kind byte (`t` for text); the last ends in the note's 4-byte CRC-32.

`ear.bytes()` returns the bytes of every part heard so far, for any encoder (`null` for a part not here). A closed note's parts are its packed bytes: they mean something only together, but show how much has come.

`ear.keep()` returns what has been heard so far as bytes, and `ear.restore(bytes)` gives it to a new listener, so listening can go on over several plays of the song.

Browsers record at their own rate: `resampler(ctx.sampleRate, RATE)` returns a function that converts block by block. `mixDown(channels)` averages channels to mono.

### Sending

```js
const room = await Encoder.room(codecBytes, 'dense', song.length, noteBytes)
// {frames, parts, times, seconds, frameSeconds}

const e = await Encoder.makeSet(codecBytes,
  {name: 'broadcast', speed: 'dense', open: true},
  [song],                       // the song: mono Float32Array at 48 kHz
  {text: 'the message'},        // or {name, bytes} for a file, {program} for a program
  'the secret key',             // '' for an encoder anyone can open
  0)                            // parts to cut into; 0: as few as fit
const file = e.file()           // the encoder file, Uint8Array
```

`codecBytes` can be the bare codec (`muzak.wasm`) or any encoder file: only its codec is used. With several songs in the array, the parts are dealt out among them and every song is needed to hear the message whole.

`SPEEDS` lists the presets: `dense` (4 bits a symbol, 63 bytes in 12.4 s), `fast`, `normal` and `sturdy` (fewer bits a symbol and longer symbols, for noisier rooms, at a lower capacity).

Other members: `e.parts`, `e.frames`, `e.frameSeconds`, `e.start` (seconds to the first frame), `e.settings`, `await e.mark()` (8 hex digits to tell encoders apart), `e.sealed`, `e.version`.

### Files

`splitEncoder(bytes)` returns `{codec, settings}`; `encoderFile(codec, settings)` puts them back together. `wrap(message, {plain})` makes the note and its flags. See [format.md](format.md).

## The codec's exports

The codec is plain WebAssembly with no imports. Memory is shared by pointer: functions named `*_room(n)` return a pointer where the caller writes `n` items before the next call.

| Export | What it does |
|---|---|
| `version()` | the format: 6 keeps the song's opening and has `heard(12)`, `heard(13)` |
| `configure(seg, pat, sync, body, lo, hi, seed_hi, seed_lo)` | sets the encoder up; 0, or −1 with `error()` |
| `error()`, `error_len()` | the last error as UTF-8 |
| `frame_data()`, `frame_seconds()`, `frames_in(samples)`, `lead_seconds()` | a frame's bytes and length, how many fit, where the first starts |
| `song_room(samples)`, `song_done()` | a song to make an encoder for; `song_done` puts it aside to add another |
| `note_room(len)` | the note's bytes |
| `make_set_score(flags, pieces, open)` | makes the score for the songs and the note; its length, or −1 |
| `make_score(flags)` | the same for one song (older form) |
| `score_room(len)`, `score()` | a score to listen with; where a made score is |
| `listen()` | starts listening afresh with the score in `score_room` |
| `heard_room(samples)`, `hear()` | the next block of sound, and taking it in; returns the good frames so far |
| `heard(what)` | the listener's state, by number: 0 level, 1 parts here, 2 parts in all, 3 flags, 4 whole, 5 restarts, 6 best level, 7 place, 8 frames, 9 speed, 10 answers turned round, 11 song, 12 opening match, 13 opening heard |
| `signal()`, `searching()`, `garbled()` | the meter's readings |
| `open_parts()`, `part_len(i)`, `part(i)`, `part_here(i)` | the parts of an open note as they come |
| `found()`, `found_len()` | the whole note |
| `keep()`, `kept()`, `kept_room(len)`, `restore()` | what has been heard, to keep and give back |
| `songs()`, `part_song(i)` | the songs of a several-song encoder, and which carries each part |
| `live()`, `live_len()` | the bits of the frame heard last, for show |

## The command line

```sh
node tools/makestream.mjs song.wav out.muzak.wasm "text" [key] [pieces]     # an open text broadcast
node tools/make.mjs song.wav out.muzak.wasm "message" [key] [speed] [tro]   # a closed note; tro: as a cracktro
node tools/makeset.mjs out.muzak.wasm pieces "message" key [tune] [back] -- one.wav two.wav ...   # a cracktro over several songs
node test/hear.mjs encoder.muzak.wasm recording.wav [key]                   # read a recording
python3 tools/room.py in.wav out.wav [rt60=0.4] [snr_db=20] ...             # a loudspeaker, a room and a microphone
cd codec && cargo run --release --example cli -- make song.wav score.bin "message"   # the codec alone, no sealing
```

The tools read 16-bit 48 kHz WAV: `ffmpeg -i song.mp3 -ac 1 -ar 48000 song.wav`.
