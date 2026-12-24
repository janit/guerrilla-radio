# Guerrilla Radio

Hide a message in a song **without changing the song**, and read it back by playing the song to a microphone.

**Try it: [crickets.256.fi/guerrilla-radio](https://crickets.256.fi/guerrilla-radio/)**

Two pages show it:

- **[Catch a broadcast on Guerrilla Radio](https://crickets.256.fi/guerrilla-radio/)** — play *Guerrilla Radio* by Rage Against the Machine from any source (YouTube, Spotify, a CD, a phone speaker across the room), press **Receive the broadcast**, and the text hidden in the page's encoder types itself in as the song plays. Its secret key is `testing123`.
- **[A message from the thrift shop](https://crickets.256.fi/thriftshop/)** — a message that is not text: a little program, a scroller with its own tune, hidden in Macklemore & Ryan Lewis's *Thrift Shop*. Its bytes come in over 8 pieces, and once every piece is in, the program runs in their place.

**Everything runs in the browser.** Listening happens on your own device: the codec is WebAssembly and the secret key goes through the browser's own Web Crypto. Nothing is sent to a server, there are no accounts, and once loaded the pages work offline (they are installable web apps). Making a broadcast runs locally too, with `muzak.js` in a browser or in Node: see [the API](docs/api.md) and the tools below.

## How it works, in short

Most audio steganography adds something to the sound. Here nothing is added: the song stays exactly as it was released. What carries the message is a small file, the **encoder** (about 150 KB), made from the song and the message together. It tells a listener how to read the message out of the song's own sound.

To get the message you need three things: **the encoder**, **the secret key** and **the song itself**, playing.

- The listener follows how the loudness of 20 narrow bands between 400 Hz and 7.4 kHz rises and falls from one 43 ms step to the next. Any copy of the song shares that pattern, whether it comes from a file, a stream or a loudspeaker in a room.
- The encoder records, for every band of every step, how to read that movement as a bit of the message. When the song plays, its own movements spell the message out.
- The message travels in **frames** of 12.4 s, each carrying up to 63 bytes with a sync word, error correction (a convolutional code read with Viterbi decoding) and a CRC. Pieces repeat round and round through the song, so a piece missed once comes round again.
- Each frame is scrambled with a key **only the song can give**: answers to questions such as "is this band louder here than there?". The encoder holds the questions, not the answers.
- On top of that the whole encoder is **sealed with the secret key**: AES-256-GCM, with a key made by PBKDF2-SHA-256 (400 000 rounds) and HKDF.
- A fingerprint of the song's first 10 seconds lets the page say **CARRIER FOUND** within about two seconds of the song starting.

The full story is in [docs/how-it-works.md](docs/how-it-works.md).

## Using the pages

**Receiving.** On the Guerrilla Radio page, press *Receive the broadcast* and allow the microphone. Play the song from its start, loud and near the microphone. The signal meter shows what the listener hears:

| Meter | Meaning |
|---|---|
| tuning in… | how well the sound matches the song's opening |
| CARRIER FOUND | the song's opening was recognised |
| searching | how often the sound looks like the start of a frame |
| locked on the song | how cleanly each step matches what the encoder expects |
| TRANSMISSION COMPLETE | every piece is in and the message checks out |

Pieces appear as they are heard. The first piece comes about 22 seconds into the song.

**Sending.** Make your own broadcast with `tools/makestream.mjs` (below), or with `Encoder.makeSet()` from `muzak.js` in a page of your own: it runs in the browser as well as in Node, so the song and the message never need to leave your computer. A 3.5-minute song carries up to about 940 characters, or about 430 if every piece is to come round at least twice, which is what makes it robust in a room.

## What works best

Busy, loud, steady music (rock, hip hop, dance) carries a message well; quiet or sparse music (ballads, solo piano) poorly. The listener tolerates the song playing up to 6 % fast or slow, a phone speaker, a cheap microphone and some room noise. It needs to hear each 12-second frame whole, so a late start or an interruption costs the piece it falls in until that piece comes round again.

## Running it yourself

You need [Rust](https://rustup.rs/) with the WebAssembly target and Node 20 or later.

```sh
rustup target add wasm32-unknown-unknown
./build.sh          # codec/ -> muzak.wasm
npm test            # the JavaScript tests (Node)
cd codec && cargo test --release   # the codec's own tests
npm start           # serves the pages at http://127.0.0.1:8000/
./tools/bundle.sh   # dist/guerrilla-radio/ and dist/thriftshop/, each a folder ready for any web server
```

The microphone and the encryption need a secure context: `http://127.0.0.1` is one, a LAN address is not (use HTTPS there).

### Making a broadcast on the command line

```sh
ffmpeg -i song.mp3 -ac 1 -ar 48000 song.wav       # the tools read 16-bit 48 kHz WAV
node tools/makestream.mjs song.wav out.muzak.wasm "the message" secretkey [pieces]
node test/hear.mjs out.muzak.wasm recording.wav secretkey   # read it back from a recording
```

`tools/room.py` (Python with NumPy and SciPy) simulates a loudspeaker, a room and a microphone, for testing how well an encoder survives.

### The pages' encoders

- `guerrilla-radio/guerrilla-radio.muzak.wasm` was made with `tools/makestream.mjs` from the song, the text shown when it is received, the key `testing123` and 7 pieces.
- `thriftshop/thriftshop.muzak.wasm` carries a cracktro (`tro.js`: the text on a sine over black, with its tune), packed to 485 bytes, as a closed note in 8 pieces, each sent at least twice, sealed with the key the page carries. It was made with `Encoder.makeSet()` (`tools/makeset.mjs` makes such encoders from a message and a tune).

The songs themselves are not in this repository.

## Repository

| Path | What it is |
|---|---|
| `codec/src/lib.rs` | The codec, in Rust: making scores, listening, reading frames |
| `codec/examples/cli.rs` | A command line for the codec on WAV files |
| `muzak.js` | Drives the codec from JavaScript: encoder files, sealing, listening |
| `pack.js` | A small text packer for messages |
| `tro.js`, `art.js` | Cracktros: tiny WebAssembly programs that scroll a message to a tune, and their backgrounds |
| `muzak.wasm` | The built codec (`./build.sh`) |
| `index.html` | A landing page for the two pages |
| `guerrilla-radio/` | The Guerrilla Radio page, its encoder, and what it needs offline and as an app |
| `thriftshop/` | The Thrift Shop page, likewise |
| `tools/` | Making encoders, bundling the pages, simulating a room |
| `test/` | Tests for Node |
| `docs/` | How it works, the file format, the API |

The pages load the shared code from the folder above them. `tools/bundle.sh` copies it in next to each page for hosting.

## Documentation

- [How it works](docs/how-it-works.md): the listening, the frames, the keys, the carrier, the limits
- [The encoder file format](docs/format.md): the WebAssembly file, its settings and its score
- [The API](docs/api.md): `muzak.js` and the codec's WebAssembly exports

## License

The code is under the [MIT license](LICENSE).

The cover images and the icons made from them (`guerrilla-radio/guerrilla-radio-cover.jpg`, a photograph of the *Guerrilla Radio* CD single, and `thriftshop/thriftshop-cover.jpg`, the *Thrift Shop* single's artwork) belong to their owners and are not covered by the MIT license. No part of any song is in this repository.
