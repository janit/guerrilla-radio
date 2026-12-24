# AGENTS.md — making a broadcasting site

This file is for coding agents (and people) who want to put up a site like [Catch a broadcast on Guerrilla Radio](https://crickets.256.fi/guerrilla-radio/): a page that reads a hidden text out of a song as the visitor plays it. Read [README.md](README.md) and [docs/how-it-works.md](docs/how-it-works.md) first; this is the recipe.

A broadcasting site is one folder: a page, its **encoder** (made from one song and one message), the shared code, and what it needs offline. `guerrilla-radio/` is the template.

## Ground rules

- **Never put the song on the site or in the repository.** The visitor plays it from wherever they have it (YouTube, a streaming service, a CD). Only the encoder is published. Link to a legitimate copy of the song.
- The song is never changed, and the encoder does not name it: the page tells the visitor which song to play.
- The secret key is in the page (the page unlocks its own encoder). It keeps the encoder unreadable to anyone who has only the file. For a private broadcast, make a page that asks for the key instead of carrying it.
- Everything runs in the browser. Do not add a server-side step.

## What you need

- Rust with `wasm32-unknown-unknown`, Node 20+, ffmpeg. Optional: Python with NumPy and SciPy for `tools/room.py`.
- **The song as a file**, supplied by whoever runs the site, for making the encoder only. Convert it to what the tools read:

  ```sh
  ffmpeg -i song.mp3 -ac 1 -ar 48000 -c:a pcm_s16le song.wav
  ```

- **The message**: plain text.
- **A secret key.**

## 1. Check that the song suits

Busy, loud, steady music (rock, hip hop, dance) works; quiet, sparse music (ballads, solo piano) works poorly. The first frame starts 10 s in, and frames of 12.4 s run to at least 10 s before the end.

Capacity, for `dense` (the setting pages use): **63 bytes per frame**, less 5 for the note's kind byte and CRC. A 3.5-minute song has 15 frames.

- Most the song can carry once: `frames × 63 − 5` bytes (UTF-8; about 940 characters for 15 frames).
- For a page meant for a loudspeaker in a room, keep every piece coming round at least twice: `⌊(frames − 1) / 2⌋ × 63 − 5` bytes (about 430). The first piece is sent twice at the start, which is the `− 1`.

`tools/makestream.mjs` prints the frames, the pieces and how many times round when it makes an encoder: aim for **2 times round or more**.

## 2. Make the encoder

```sh
./build.sh                       # muzak.wasm, if not built yet
node tools/makestream.mjs song.wav mysite/mysite.muzak.wasm "the message" "the secret key" [pieces]
```

`pieces` may be left out (as few as fit). Asking for more pieces than needed makes each shorter, so the text fills in more evenly; the page shows up to about 62 characters per piece.

The encoder carries its own copy of the codec, so it keeps working whatever later happens to `muzak.wasm`.

## 3. Check that it reads

```sh
node test/hear.mjs mysite/mysite.muzak.wasm song.wav "the secret key"            # the clean song
python3 tools/room.py song.wav room.wav rt60=0.4 snr_db=20                         # a loudspeaker in a room
node test/hear.mjs mysite/mysite.muzak.wasm room.wav "the secret key"
```

The clean song must give the whole message. The room simulation should give it too. If it does not, choose a busier song or a shorter message. Also check that a wrong key does not open it, and that another song gives nothing.

## 4. Make the page

Copy the template and rename its files:

```sh
cp -r guerrilla-radio mysite
cd mysite
mv guerrilla-radio-sw.js mysite-sw.js
mv guerrilla-radio.webmanifest mysite.webmanifest
rm guerrilla-radio.muzak.wasm guerrilla-radio-cover.jpg guerrilla-radio-icon-*.png guerrilla-radio-qr.svg
```

Then change, in `mysite/index.html`:

| What | Where |
|---|---|
| `FILE` and `KEYWORD` | the line `const FILE='…',KEYWORD='…'` in the script |
| the title | `<title>`, `<h1>`, and `apple-mobile-web-app-title` |
| the manifest and touch icon | `<link rel="manifest">`, `<link rel="apple-touch-icon">` |
| the text that tells the visitor which song to play, with a link to it | `<section id="story">` |
| the cover image and its `alt` text | `<img id="cover">` |
| the card's heading | `<div class="head">` inside `#card` |
| the service worker's name | `navigator.serviceWorker.register('…')` at the end |
| the three steps, with the song's link and QR code | `<ol class="steps">` |
| "How does this work?" | links to `docs/how-it-works.md` on GitHub; point it at your own copy if you fork |

In `mysite-sw.js`: give `CACHE` a new name (`mysite-1`; **raise the number on every change you publish**, or visitors keep the old copy), and list the page's own files in `FILES`. In `mysite.webmanifest`: `name`, `short_name` and the icon file names.

A QR code for the song's link (add it to `FILES` in the service worker too):

```sh
uv run --no-project --with segno python -c "import segno; segno.make('https://www.youtube.com/watch?v=…', error='m').save('mysite-qr.svg', scale=4, border=2, dark='#15181c')"
```

Images: a cover the site has the right to show, and icons of 192 and 512 pixels made from it:

```sh
for n in 192 512; do ffmpeg -i cover.jpg -vf "crop='min(iw,ih)':'min(iw,ih)',scale=$n:$n" mysite-icon-$n.png; done
```

To include the new page in `tools/bundle.sh`, add its folder to the `for page in …` list.

## 5. Try it

```sh
npm start                         # http://127.0.0.1:8000/mysite/
```

Open it, press the receive button, allow the microphone and play the song from its start. Within about 2 seconds the meter should show **CARRIER FOUND**; the first piece comes about 22 seconds in. The microphone needs a secure context: `http://127.0.0.1` is one, a LAN address is not.

## 6. Publish

```sh
./tools/bundle.sh                 # dist/mysite/: the page with the shared code next to it
```

Put `dist/mysite/` on any static web server **over HTTPS**. Serve `.wasm` as `application/wasm`, and send `Cache-Control: no-cache` (the service worker does the caching). Publishing again: raise `CACHE` in the service worker first.

## Messages that are more than text

`thriftshop/` shows a message that is a small program, a cracktro (`tro.js`, `art.js`), sent as a closed note: packed small, in pieces whose bytes the page shows as they come, and run in their place when complete. Make one with `tools/makeset.mjs` (see [docs/api.md](docs/api.md)). Closed notes cannot be read piece by piece, so a page for them shows progress instead of text.

## When changing the codec

- `codec/src/lib.rs` is the codec; `./build.sh` rebuilds `muzak.wasm`. Run `cd codec && cargo test --release` and `npm test`.
- Encoders already made keep their own codec, so they keep working. A change to the format raises `version()` in the codec, and `muzak.js` must list the new version among those it accepts.
- New encoders are needed to get a codec change into a page: remake them with the tools.
