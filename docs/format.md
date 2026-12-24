# The encoder file format

An encoder file (`*.muzak.wasm`) is a valid WebAssembly module: the codec, compiled from `codec/src/lib.rs`, with one extra **custom section** at its end named `muzak`. Browsers and WebAssembly runtimes ignore custom sections when running a module, so the same file both is the codec and carries one broadcast.

`muzak.js` reads it with `splitEncoder()`: it walks the module's sections, takes the last custom section named `muzak` as the settings, and rebuilds the module without it to run the codec. `encoderFile()` does the reverse.

## The settings

The section's payload is JSON:

```json
{
  "v": 3,
  "name": "broadcast",
  "speed": "dense",
  "seg": 2048, "pat": 4, "sync": 12, "body": 69,
  "lo": 400, "hi": 8000,
  "seed": "e51b40a2a9bde60e",
  "locked": true,
  "start": 10,
  "sealed": "…base64…"
}
```

| Field | Meaning |
|---|---|
| `v` | settings version (3: the score is sealed as a whole) |
| `name` | a label; does not name the song |
| `speed` | the preset the encoder was made with (`dense` for broadcasts) |
| `seg` | samples in a symbol at 48 kHz (a power of two) |
| `pat` | bits in a symbol (one per group of bands) |
| `sync` | symbols in a frame's sync word |
| `body` | bytes in a frame: 4 of header, the data, 2 of CRC-16 |
| `lo`, `hi` | the band the listener reads, in Hz |
| `seed` | 64 random bits, as 16 hex digits: picks the sync word and the spreading, and salts every key |
| `locked` | whether a secret key seals the score |
| `start` | seconds into the song where the first frame begins |
| `sealed` | the score, encrypted with the secret key (base64) |
| `score` | instead of `sealed`, the score in the clear, for an encoder made without a key |

### Sealing

`sealed` is AES-256-GCM over the score with a 12-byte zero nonce. The key: PBKDF2-SHA-256 over the secret key (NFC-normalised UTF-8), salt `cricket-muzak/3/` + `seed`, 400 000 iterations, 256 bits; then HKDF-SHA-256 with empty salt and info `score`. Each encoder's seed is random, so each key encrypts one score only.

## The score

All integers are little-endian unless noted. *F* is the number of frames, *S* the symbols in a frame, *B* the number of bands, *P* the number of parts.

| Bytes | Content |
|---|---|
| 1 | *P*, the parts the note is cut into |
| 1 | *B*, the bands |
| 2 | *F*, the frames |
| ⌈F·S·B·2 / 8⌉ | the **table**: for each frame, symbol and band, two bits (low bit first): bit 0 set when the band rising reads as the bit as it is (clear: upside down), bit 1 set when the band moves more than the median of its symbol |
| per frame | the frame's **questions**: a count *n*, then *n* × 3 bytes `[band, stretch x, stretch y]`: "is the band louder in stretch x than in stretch y?" |
| 1 | the number of songs, with bit 7 set when the note is **open** (each part readable on its own) |
| 2 per song | the frames each song has |
| *F* | the **plan**: the part each frame carries |
| 32 per repeat | a **bridge** for every frame that is not the first to carry its part: XOR of its own key share and the share of that first frame |
| 2 | (codec version 6) *N*, the symbols of the song's **opening** kept as a fingerprint |
| ⌈N·B·2 / 8⌉ | the opening, two bits per band per symbol as in the table: the direction the band moved, and whether it moved more than most |

### A frame

Inside a frame, the 69 bytes before scrambling are:

| Byte | Content |
|---|---|
| 0 | the part's length in bits 0–5, the note's flags in bits 6–7 |
| 1 | the part's index |
| 2 | the number of parts |
| 3 | an id of the note (from its CRC-32) |
| 4… | the part's bytes |
| last 2 | CRC-16 of the bytes before, big-endian |

They are XORed with a stream from the frame's **song key** (SHA-256 over `muzak/4 frame`, the seed, the frame's number and the answers to its questions), coded with a rate-½ convolutional code (K = 7, polynomials 171 and 133 octal), and spread over the frame's symbols after the sync word.

## The note

The message travels as a **note**: one kind byte, then the payload, then a CRC-32 (across the parts, at the end of the last one).

| Kind | Payload |
|---|---|
| `t` | UTF-8 text |
| `f` | a file name, a zero byte, the file's bytes |
| `w` | a WebAssembly program (from the original project) |
| `z` | a packed note (`pack.js`) |

Closed notes may be packed or deflated (flag `0x40`) when that makes them smaller. Open notes are left as they are, so each part can be read alone. Files of settings version 2 had an open score and an encrypted note (flag `0x80`); `unwrap()` still reads them.
