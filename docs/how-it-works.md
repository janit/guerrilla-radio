# How it works

## The idea

Audio steganography usually adds a faint signal to a sound, or changes it in ways the ear will not notice. Guerrilla Radio does neither: **the song is never changed**. Instead, an encoder file is made for one song and one message. It describes how to read the message out of the song as it already is.

A listener needs:

1. **the encoder** — a WebAssembly file of about 150 KB, the same codec for every broadcast with one song's and one message's data attached;
2. **the secret key** — the encoder's data is sealed with it;
3. **the song**, playing, from any source.

Everything — making an encoder and listening to one — runs in the browser (or in Node). There is no server involved.

## Listening to a song

The codec listens to mono sound at 48 kHz. It cuts it into **symbols** of 2048 samples (42.7 ms). For each symbol it takes the spectrum of each half (a Hann-windowed FFT), and in each of 20 bands between 400 Hz and about 7.4 kHz the log loudness of the first half minus that of the second half: whether the band got louder or quieter, and by how much. The bands are grouped four ways (band *b* is in group *b* mod 4), and each group's mean is taken out.

These rises and falls are what any copy of a song keeps: a different volume, an MP3, a phone loudspeaker or a room change how loud a band is, but much less whether it is rising or falling from one 21 ms half to the next. Working on log loudness also makes the listener independent of the volume.

## Writing a message into the score

A message is first made into a **note**: a kind byte (`t` for text) and the text, with a CRC-32 at the end. It is cut into **parts** of up to 63 bytes.

Each part goes into a **frame** of 291 symbols (12.4 s of song):

- a header of 4 bytes (the part's size and flags, its index, the part count, and an id of the note), the part, and a CRC-16 — 69 bytes in all;
- scrambled with a stream that only the song can give (below);
- coded with a rate-½ convolutional code (constraint length 7, polynomials 171 and 133 octal) and spread over the frame;
- after a **sync word** of 12 symbols that marks where the frame starts.

Every symbol carries 4 bits, one per group of bands. The encoder does not change the sound: it writes, for every band of every symbol, **how to read the band's movement as the bit it should carry** — "rising means 1" or "rising means 0" — and whether the band moves more than most in that symbol (those count fully; the rest count less). That table, two bits per band per symbol, is the **score**.

When the song plays, the listener folds what each band does against the score, adds up each group's bands into a soft bit, finds the sync word, and decodes the frame with a Viterbi decoder. The CRC tells whether the frame came through.

Frames follow one another from 10 seconds into the song to at least 10 seconds before its end. The parts go round and round, so each part comes several times; the first part is sent twice in a row at the start, because it is the one most often missed (a late start, an advert, a moment's noise). A 3.5-minute song has 15 frames.

### Open notes: reading as it comes

A broadcast is made **open**: each part can be read on its own as soon as its frame has been heard, and the page types it in where it belongs. (The codec can also make closed notes, where nothing can be read until every part is in; the page does not use them.)

## The song is part of the key

Each frame's 69 bytes are scrambled with a key derived from the song. For each frame the encoder picks comparisons that the song answers clearly — "is band *b* louder in this 0.65-second stretch than in that one?" — 12 to 240 of them. It keeps the **questions** in the score; the **answers** come only from hearing the song. The frame's key is SHA-256 over the answers, the encoder's seed and the frame's number, and the frame's bytes are XORed with a stream made from it.

A listener who misjudges an answer or two tries turning the least certain ones round until the frame's CRC checks out. Without the song there are no answers, and the score is just a table of noise.

For closed notes the parts are also scrambled with a key made from all the frames' keys together, so that no part can be read until every one has been heard.

## The secret key

The whole score is sealed with the secret key before it goes into the encoder file:

- the key and the encoder's random 64-bit seed go through **PBKDF2-SHA-256 with 400 000 rounds**, then **HKDF-SHA-256**, into an **AES-256-GCM** key;
- the score is encrypted with it. Every encoder has its own seed and so its own key, so the nonce can be fixed;
- a wrong key fails GCM's tag: nothing can be listened to. The slow key derivation makes guessing keys expensive.

Choose a long, random key: the encoder's safety rests on it.

## The carrier

The encoder also keeps a fingerprint of the song's first 10 seconds — before the message starts — in the same form as the score: for every band of every symbol, which way it moves and whether it moves more than most. It carries nothing of the message.

The listener compares each symbol it hears against every symbol of that opening, and follows each run of matches that goes on as the song does. A run that matches well for a couple of seconds is the song: the page shows **CARRIER FOUND**. In tests the song is found within 2 seconds, and five other songs never reached half the threshold.

## Finding the song in a recording

The listener does not know where in the song the sound starts, how its symbols line up with the recording, or how fast the song is playing. So it:

- listens at 8 places within each symbol;
- at 13 speeds from 6 % slow to 6 % fast (a song played faster sounds higher, so the bands move with the speed), and once a sync word stands out, closely around it;
- tries every place that stands out as the start of every frame of the score.

Once a frame has been read, the listener knows where in the song it is, and checks each following symbol against the score: that is the signal meter's **locked** reading.

## The signal meter

| State | What it measures |
|---|---|
| tuning in… | how well the sound matches the song's opening fingerprint |
| CARRIER FOUND | the opening was recognised |
| filling the ear | a countdown: a frame has to be heard whole before it can be read |
| searching | how many places in the last 3 seconds looked like the start of a frame (the right song gives many, other sound almost none) |
| locked on the song | how well each symbol heard lines up with what the score expects there, averaged over the last second: 0 is chance, 1 a clean copy |
| TRANSMISSION COMPLETE | every part is in and the note's CRC-32 checks out |

## Limits

- **The music matters.** Busy, loud, steady music — rock, hip hop, dance — has many bands moving clearly all the time. Quiet or sparse music gives the listener little to read.
- **A frame must be heard whole.** 12.4 seconds of the song without a break. A late start or an interruption costs the part in that frame until it comes round again.
- **Room noise and echo** blur the movements. A loudspeaker near the microphone and a quiet room work best.
- **Speed**: up to 6 % fast or slow. Pitch-shifting or heavy re-mastering of the song changes what the listener hears.
- **Capacity**: 63 bytes per 12.4 s frame: about 940 characters in a 3.5-minute song once round, or about 430 to come round twice.

## What the encoder reveals

The encoder file holds the codec, a random seed, the settings, and the sealed score. Without the key, the score cannot be read at all. With the key but without the song, it is a table saying how to read movements of a sound one does not have, and questions without answers. The fingerprint of the song's opening is part of the sealed score too. Someone with the key can still find out which song an encoder is for by playing candidate songs to it, so the key, not the choice of song, is what keeps a broadcast private.
