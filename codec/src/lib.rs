//! Muzak: makes an encoder for one song and one message, and reads the message back when the song is heard.
//!
//! The song is not changed. The encoder's maker listens to the song and writes down, symbol by symbol and band
//! by band, which way the song's own spectrum moves; the message is folded against that. Whoever hears the same
//! song through the same encoder gets the message back; any other sound gives nothing.
//!
//! A symbol is `seg` samples long. The ear takes the log-loudness of every band between `lo` and `hi` Hz in the
//! first half of the symbol and in the second half, and subtracts one from the other, so the level, the
//! loudspeaker's colour and a held note fall away. The bands are dealt into `pat` groups and each group carries
//! one bit. For each band of each symbol the encoder holds one bit of its own, the score: whether the band's
//! movement, next to its group's mean, counts for the bit that is wanted there as it is or upside down.
//!
//! A frame is a sync word, then a header (flags and length, part, parts, note id), the data and a CRC-16,
//! under a rate 1/2 convolutional code, spread over the frame. A note is cut into parts, one per frame, and
//! ends in a CRC-32. The parts go round and round for as long as the song lasts.
//!
//! Every frame is scrambled with a key of its own that the song gives: the encoder holds which bands of the
//! frame to weigh against each other at which moments, never which one is the louder. The note as a whole is
//! scrambled too, with a key that needs the answers of every part. Without the song the score leaves only
//! scrambled bits.
//!
//! All sound is 48 kHz. The page fills buffers in this module's memory and calls the functions at the end.
use std::f64::consts::PI;

pub const RATE: usize = 48000;
const HEAD: usize = 4;
const CONV_K: usize = 7;
const CONV_G: [u32; 2] = [0o171, 0o133];
const STATES: usize = 1 << (CONV_K - 1);
/// the listener looks at this many places inside a symbol
const HOPS: usize = 8;
/// the listener tries the song this many per cent slow and fast, a per cent apart, each with its own bands...
const GEARS: i32 = 6;
/// ...and round each, this many steps of FINE_STEP slower and faster
const FINE: i32 = 10;
const FINE_STEP: f64 = 0.0005;
/// how far the best of those speeds must stand above their mean
const PEAK_LEAST: f64 = 1.15;
const SYNC_LEAST: f64 = 0.45;
const SCORE_HEAD: usize = 4;
/// The message keeps this many seconds clear of the song's start and of its end: intros and fade-outs are quiet,
/// and quiet is where a room has the say, and they are where a listener most often comes in late or stops early
/// The message starts this far into a song; until then the song's own opening tells a listener it is there
pub const LEAD_SECONDS: usize = 10;
const LEAD: usize = LEAD_SECONDS * RATE;
/// and ends at least this far before the song does
const TAIL: usize = 10 * RATE;
/// The opening's fingerprint is matched along a run of symbols that fades by this much a symbol (about 2.5 s)
const PING_FADE: f64 = 1.0 / 60.0;
/// how well a run has to match it, from 0 (chance) to 1 (the same sound), to count as found
const PING_LEAST: f64 = 0.3;
/// what a band that moves little counts for next to one that moves much
const WEAK: f64 = 0.3;
/// The song's key for a frame: the comparisons the song answers by at least this much (log-loudness), and the
/// clearest this many whatever they are...
const KEY_CLEAR: f64 = 0.7;
const KEY_LEAST: usize = 12;
/// ...but no more than this many
const KEY_MOST: usize = 240;
/// A stretch takes part only when the song there is no quieter than this much under its middle (log-loudness, so
/// 2.3 is 10 dB), and the band no quieter than this much under its own middle: where the song is quiet, a room's
/// noise has the say
const KEY_QUIET: f64 = 1.6;
const KEY_QUIET_BAND: f64 = 2.3;
/// ...of a band's loudness over two stretches of this many seconds...
const KEY_SECONDS: f64 = 0.65;
/// ...starting this many halves into the frame...
const KEY_SKIP: usize = 4;
/// ...and the listener tries flipping the least sure of them, as many as the place in this list, among this many least sure
const FLIPS: [usize; 5] = [0, 24, 24, 16, 14];

/// What makes one encoder different from another. The same values must be used to make and to read.
#[derive(Clone, Copy, Debug)]
pub struct Config {
    /// samples in a symbol, a power of two
    pub seg: usize,
    /// bits in a symbol: 1 to 4
    pub pat: usize,
    /// symbols of sync at the head of a frame
    pub sync_syms: usize,
    /// bytes in a frame: 4 of header, the data, 2 of CRC
    pub body: usize,
    /// the band used, Hz
    pub lo: f64,
    pub hi: f64,
    /// turns the sync word and the spreading into this encoder's own
    pub seed: u64,
}

impl Default for Config {
    fn default() -> Self {
        Config { seg: 4096, pat: 2, sync_syms: 12, body: 28, lo: 400.0, hi: 8000.0, seed: 0 }
    }
}

impl Config {
    pub fn check(&self) -> Result<(), &'static str> {
        if !self.seg.is_power_of_two() || self.seg < 1024 || self.seg > 32768 {
            return Err("the symbol must be a power of two between 1024 and 32768 samples");
        }
        if self.pat < 1 || self.pat > 4 {
            return Err("a symbol carries 1 to 4 bits");
        }
        if self.body < HEAD + 3 || self.body > HEAD + 2 + 63 {
            return Err("a frame is 7 to 69 bytes");
        }
        if self.sync_syms * self.pat < 16 || self.sync_syms > 64 {
            return Err("the sync word must be at least 16 bits and at most 64 symbols");
        }
        if !(self.lo >= 100.0 && self.hi <= 20000.0 && self.hi >= self.lo * 2.0) {
            return Err("the band must lie between 100 and 20000 Hz and span at least an octave");
        }
        let bands = self.bands();
        if bands < 4 * self.pat || bands > 255 {
            return Err("the band is too narrow for this symbol length and this many bits");
        }
        if self.keys() < 48 || self.key_wins() > 255 {
            return Err("a frame is too short to hold the song's key");
        }
        Ok(())
    }
    pub fn data(&self) -> usize {
        self.body - HEAD - 2
    }
    fn coded(&self) -> usize {
        2 * (self.body * 8 + CONV_K - 1)
    }
    /// symbols in a frame
    pub fn syms(&self) -> usize {
        self.sync_syms + (self.coded() + self.pat - 1) / self.pat
    }
    pub fn frame_samples(&self) -> usize {
        self.syms() * self.seg
    }
    fn half(&self) -> usize {
        self.seg / 2
    }
    pub fn bands(&self) -> usize {
        band_edges(self).len() - 1
    }
    /// halves in a stretch of the key, and stretches in a frame
    fn key_win(&self) -> usize {
        ((KEY_SECONDS * RATE as f64 / self.half() as f64).round() as usize).max(4)
    }
    fn key_wins(&self) -> usize {
        (2 * self.syms()).saturating_sub(KEY_SKIP + 16) / self.key_win()
    }
    /// the most comparisons in a frame's key: each stretch of each band takes part in one at most
    pub fn keys(&self) -> usize {
        self.bands() * (self.key_wins() / 2)
    }
}

const SHA_K: [u32; 64] = [
    0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3,
    0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
    0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13,
    0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
    0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3, 0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208,
    0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
];

/// SHA-256
pub fn sha256(data: &[u8]) -> [u8; 32] {
    let mut h: [u32; 8] = [0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19];
    let mut m = data.to_vec();
    m.push(0x80);
    while m.len() % 64 != 56 {
        m.push(0);
    }
    m.extend((data.len() as u64 * 8).to_be_bytes());
    for block in m.chunks(64) {
        let mut w = [0u32; 64];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([block[4 * i], block[4 * i + 1], block[4 * i + 2], block[4 * i + 3]]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16].wrapping_add(s0).wrapping_add(w[i - 7]).wrapping_add(s1);
        }
        let mut v = h;
        for i in 0..64 {
            let s1 = v[4].rotate_right(6) ^ v[4].rotate_right(11) ^ v[4].rotate_right(25);
            let ch = (v[4] & v[5]) ^ (!v[4] & v[6]);
            let t1 = v[7].wrapping_add(s1).wrapping_add(ch).wrapping_add(SHA_K[i]).wrapping_add(w[i]);
            let s0 = v[0].rotate_right(2) ^ v[0].rotate_right(13) ^ v[0].rotate_right(22);
            let maj = (v[0] & v[1]) ^ (v[0] & v[2]) ^ (v[1] & v[2]);
            v = [t1.wrapping_add(s0.wrapping_add(maj)), v[0], v[1], v[2], v[3].wrapping_add(t1), v[4], v[5], v[6]];
        }
        for i in 0..8 {
            h[i] = h[i].wrapping_add(v[i]);
        }
    }
    let mut out = [0u8; 32];
    for i in 0..8 {
        out[4 * i..4 * i + 4].copy_from_slice(&h[i].to_be_bytes());
    }
    out
}

/// A key drawn from the answers the song gives to frame `k`'s comparisons, for one use
fn song_key(c: &Config, what: &[u8], k: usize, answers: &[bool]) -> [u8; 32] {
    let mut key = b"muzak/4 ".to_vec();
    key.extend(what);
    key.extend(c.seed.to_le_bytes());
    key.extend((k as u32).to_le_bytes());
    let mut packed = vec![0u8; (answers.len() + 7) / 8];
    for (i, &a) in answers.iter().enumerate() {
        packed[i / 8] |= (a as u8) << (i % 8);
    }
    key.extend(packed);
    sha256(&key)
}

/// `n` bytes of stream from a key
fn stream(key: &[u8; 32], n: usize) -> Vec<u8> {
    let mut out = Vec::with_capacity(n + 32);
    let mut j = 0u32;
    while out.len() < n {
        let mut block = key.to_vec();
        block.extend(j.to_le_bytes());
        out.extend(sha256(&block));
        j += 1;
    }
    out.truncate(n);
    out
}

/// What scrambles frame `k`
fn scramble(c: &Config, k: usize, answers: &[bool]) -> Vec<u8> {
    stream(&song_key(c, b"frame", k, answers), c.body)
}

/// The note's key: one share from each part, each share from the answers of the frame that first carries it
fn note_key(c: &Config, shares: &[[u8; 32]]) -> [u8; 32] {
    let mut key = b"muzak/4 note".to_vec();
    key.extend(c.seed.to_le_bytes());
    for s in shares {
        key.extend(s);
    }
    sha256(&key)
}

fn xor32(a: &[u8; 32], b: &[u8; 32]) -> [u8; 32] {
    let mut out = [0u8; 32];
    for i in 0..32 {
        out[i] = a[i] ^ b[i];
    }
    out
}

struct Rng(u64);
impl Rng {
    fn new(seed: u64, stream: u64) -> Rng {
        let mut r = Rng(seed ^ stream.wrapping_mul(0x9e3779b97f4a7c15) ^ 0x2545f4914f6cdd1d);
        for _ in 0..8 {
            r.next();
        }
        r
    }
    fn next(&mut self) -> u64 {
        // splitmix64
        self.0 = self.0.wrapping_add(0x9e3779b97f4a7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d049bb133111eb);
        z ^ (z >> 31)
    }
    fn sign(&mut self) -> f64 {
        if self.next() >> 63 == 1 { 1.0 } else { -1.0 }
    }
}

/// Band edges in Hz: wide enough to hold a few bins of the ear's transform, and 8 % of their frequency higher
/// up; a multiple of `pat` bands
fn band_edges(c: &Config) -> Vec<f64> {
    let wide = 6.4 * RATE as f64 / c.half() as f64;
    let mut edges = vec![c.lo];
    loop {
        let f = *edges.last().unwrap();
        let next = f + wide.max(0.08 * f);
        if next > c.hi || edges.len() > 300 {
            break;
        }
        edges.push(next);
    }
    while (edges.len() - 1) % c.pat.max(1) != 0 {
        edges.pop();
    }
    edges
}

fn sync_word(c: &Config) -> Vec<f64> {
    let mut rng = Rng::new(c.seed, 2);
    (0..c.sync_syms * c.pat).map(|_| rng.sign()).collect()
}

/// Coded bits are spread over the frame so that a cough takes out bits far apart in the code
fn spread(c: &Config) -> Vec<usize> {
    let n = c.coded();
    let mut rng = Rng::new(c.seed, 3);
    let from = n * 3 / 10 + (rng.next() % (n as u64 / 5)) as usize;
    let step = (from..n).find(|&s| gcd(s, n) == 1).unwrap_or(1);
    (0..n).map(|i| (i * step) % n).collect()
}

fn gcd(mut a: usize, mut b: usize) -> usize {
    while b != 0 {
        (a, b) = (b, a % b);
    }
    a
}

struct Fft {
    n: usize,
    rev: Vec<usize>,
    cos: Vec<f64>,
    sin: Vec<f64>,
}

impl Fft {
    fn new(n: usize) -> Fft {
        let levels = n.trailing_zeros();
        Fft {
            n,
            rev: (0..n).map(|i| i.reverse_bits() >> (usize::BITS - levels)).collect(),
            cos: (0..n / 2).map(|i| (2.0 * PI * i as f64 / n as f64).cos()).collect(),
            sin: (0..n / 2).map(|i| (2.0 * PI * i as f64 / n as f64).sin()).collect(),
        }
    }
    fn run(&self, re: &mut [f64], im: &mut [f64]) {
        let n = self.n;
        for i in 0..n {
            let j = self.rev[i];
            if j > i {
                re.swap(i, j);
                im.swap(i, j);
            }
        }
        let mut size = 2;
        while size <= n {
            let half = size / 2;
            let step = n / size;
            let mut i = 0;
            while i < n {
                let mut k = 0;
                for j in i..i + half {
                    let (c, s) = (self.cos[k], self.sin[k]);
                    let tr = re[j + half] * c + im[j + half] * s;
                    let ti = -re[j + half] * s + im[j + half] * c;
                    re[j + half] = re[j] - tr;
                    im[j + half] = im[j] - ti;
                    re[j] += tr;
                    im[j] += ti;
                    k += step;
                }
                i += size;
            }
            size *= 2;
        }
    }
}

/// Listens to one symbol: for each band, the log-loudness of the first half minus that of the second half,
/// with the mean of the band's group taken out
struct Ear {
    c: Config,
    window: Vec<f64>,
    edges: Vec<usize>,
    fft: Fft,
    re: Vec<f64>,
    im: Vec<f64>,
}

impl Ear {
    fn new(c: &Config) -> Ear {
        let n = c.half();
        Ear {
            c: *c,
            window: (0..n).map(|i| 0.5 - 0.5 * (2.0 * PI * i as f64 / (n - 1) as f64).cos()).collect(),
            edges: band_edges(c).iter().map(|f| (f * n as f64 / RATE as f64).round() as usize).collect(),
            fft: Fft::new(n),
            re: vec![0.0; n],
            im: vec![0.0; n],
        }
    }
    fn bands(&self) -> usize {
        self.edges.len() - 1
    }
    /// The spectrum of half a symbol that starts at `start`
    fn spectrum(&mut self, mono: &[f32], start: usize) {
        self.im.fill(0.0);
        for n in 0..self.c.half() {
            self.re[n] = mono.get(start + n).map_or(0.0, |&v| v as f64 * self.window[n]);
        }
        self.fft.run(&mut self.re, &mut self.im);
    }
    /// The log-loudness of each band of the spectrum; `edges` are bins
    fn loudness(&self, edges: &[usize], out: &mut [f64]) {
        for b in 0..edges.len() - 1 {
            // a floor well under any sound worth the name, so that silence moves nowhere
            let mut e = 1e-7;
            for k in edges[b]..edges[b + 1] {
                e += self.re[k] * self.re[k] + self.im[k] * self.im[k];
            }
            out[b] = e.ln();
        }
    }
    /// `at`: where the symbol starts in `mono`. Sound outside `mono` counts as silence. `out`: one value a band.
    fn hear(&mut self, mono: &[f32], at: usize, out: &mut [f32]) {
        let (bands, pat) = (self.bands(), self.c.pat);
        let mut d = [0.0f64; 256];
        let mut loud = [0.0f64; 256];
        for h in 0..2 {
            self.spectrum(mono, at + h * self.c.half());
            self.loudness(&self.edges, &mut loud);
            for b in 0..bands {
                if h == 0 {
                    d[b] = loud[b]
                } else {
                    d[b] -= loud[b]
                }
            }
        }
        // band b is in group b % pat
        for j in 0..pat {
            let mean = (j..bands).step_by(pat).map(|b| d[b]).sum::<f64>() / (bands / pat) as f64;
            for b in (j..bands).step_by(pat) {
                out[b] = (d[b] - mean) as f32;
            }
        }
    }
}

fn crc16(data: &[u8]) -> u16 {
    let mut c: u16 = 0xffff;
    for &b in data {
        c ^= (b as u16) << 8;
        for _ in 0..8 {
            c = if c & 0x8000 != 0 { (c << 1) ^ 0x1021 } else { c << 1 };
        }
    }
    c
}

fn crc32(data: &[u8]) -> u32 {
    let mut c = 0xffffffffu32;
    for &b in data {
        c ^= b as u32;
        for _ in 0..8 {
            c = if c & 1 != 0 { 0xedb88320 ^ (c >> 1) } else { c >> 1 };
        }
    }
    !c
}

fn conv_encode(bits: &[u8]) -> Vec<u8> {
    let mut state = 0u32;
    let mut out = Vec::with_capacity(bits.len() * 2);
    for &b in bits {
        let reg = ((b as u32) << (CONV_K - 1)) | state;
        for g in CONV_G {
            out.push(((reg & g).count_ones() & 1) as u8);
        }
        state = reg >> 1;
    }
    out
}

fn viterbi(soft: &[f64]) -> Vec<u8> {
    let n = soft.len() / 2;
    let mut expect = [[[0.0f64; 2]; STATES]; 2];
    for b in 0..2 {
        for s in 0..STATES {
            let reg = ((b as u32) << (CONV_K - 1)) | s as u32;
            for (i, g) in CONV_G.iter().enumerate() {
                expect[b][s][i] = ((reg & g).count_ones() & 1) as f64 * 2.0 - 1.0;
            }
        }
    }
    let mut metric = [-1e18f64; STATES];
    metric[0] = 0.0;
    let mut back = vec![0u8; n * STATES];
    for t in 0..n {
        let (a, c) = (soft[2 * t], soft[2 * t + 1]);
        let mut next = [-1e18f64; STATES];
        for b in 0..2 {
            for s in 0..STATES {
                let cand = metric[s] + expect[b][s][0] * a + expect[b][s][1] * c;
                let to = ((b << (CONV_K - 1)) | s) >> 1;
                if cand > next[to] {
                    next[to] = cand;
                    back[t * STATES + to] = s as u8;
                }
            }
        }
        metric = next;
    }
    let mut bits = vec![0u8; n];
    let mut s = 0usize;
    for t in (0..n).rev() {
        // the newest bit of a state is its top bit
        bits[t] = (s >> (CONV_K - 2)) as u8 & 1;
        s = back[t * STATES + s] as usize;
    }
    bits
}

/// One frame as the signs wanted, sync first
fn frame_signs(c: &Config, data: &[u8], index: usize, count: usize, id: u8, flags: u8, scrambled: &[u8]) -> Vec<f64> {
    let mut body = vec![0u8; c.body];
    body[0] = (flags & 0xc0) | data.len() as u8;
    body[1] = index as u8;
    body[2] = count as u8;
    body[3] = id;
    body[HEAD..HEAD + data.len()].copy_from_slice(data);
    let sum = crc16(&body[..c.body - 2]);
    body[c.body - 2] = (sum >> 8) as u8;
    body[c.body - 1] = sum as u8;
    for (b, s) in body.iter_mut().zip(scrambled) {
        *b ^= s;
    }
    let mut raw: Vec<u8> = body.iter().flat_map(|b| (0..8).rev().map(move |i| (b >> i) & 1)).collect();
    raw.extend([0u8; CONV_K - 1]);
    let coded = conv_encode(&raw);
    let order = spread(c);
    let from = c.sync_syms * c.pat;
    let mut out = vec![0.0; c.syms() * c.pat];
    out[..from].copy_from_slice(&sync_word(c));
    for (i, &bit) in coded.iter().enumerate() {
        out[from + order[i]] = bit as f64 * 2.0 - 1.0;
    }
    for i in from + coded.len()..out.len() {
        out[i] = if i & 1 == 1 { 1.0 } else { -1.0 };
    }
    out
}

fn median(v: &mut [f64]) -> f64 {
    if v.is_empty() {
        return 0.0;
    }
    v.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let n = v.len();
    if n % 2 == 1 { v[n / 2] } else { (v[n / 2 - 1] + v[n / 2]) / 2.0 }
}

/// What was heard on one scale: typical size 1
fn normal(raw: &[f64]) -> Vec<f64> {
    let mut sizes: Vec<f64> = raw.iter().map(|v| v.abs()).collect();
    let s = median(&mut sizes) * 1.4826 + 1e-9;
    raw.iter().map(|v| (v / s).clamp(-4.0, 4.0)).collect()
}

// ---------------------------------------------------------------- making

/// The note cut into `n` parts with its CRC-32 at the end, scrambled with `key` when there is one. The parts
/// differ in length by a byte at most.
fn parts_of(note: &[u8], n: usize, key: Option<&[u8; 32]>) -> Vec<Vec<u8>> {
    let mut whole = note.to_vec();
    if let Some(key) = key {
        for (b, s) in whole.iter_mut().zip(stream(key, note.len())) {
            *b ^= s;
        }
    }
    whole.extend(crc32(note).to_be_bytes());
    let (size, more) = (whole.len() / n, whole.len() % n);
    let mut at = 0;
    (0..n)
        .map(|i| {
            let len = size + (i < more) as usize;
            at += len;
            whole[at - len..at].to_vec()
        })
        .collect()
}

/// The song's own loudness of each band next to its group's mean, over each stretch of frame `k` that the key
/// weighs, and the band's loudness as it is: [band * stretches + stretch] both
fn levels(c: &Config, ear: &mut Ear, mono: &[f32], k: usize) -> (Vec<f64>, Vec<f64>) {
    let (bands, pat, win, wins) = (ear.bands(), c.pat, c.key_win(), c.key_wins());
    let edges = ear.edges.clone();
    let mut loud = [0.0f64; 256];
    let mut out = vec![0.0; bands * wins];
    let mut plain = vec![0.0; bands * wins];
    for w in 0..wins {
        for h in 0..win {
            ear.spectrum(mono, LEAD + k * c.frame_samples() + (KEY_SKIP + w * win + h) * c.half());
            ear.loudness(&edges, &mut loud);
            for j in 0..pat {
                let mean = (j..bands).step_by(pat).map(|b| loud[b]).sum::<f64>() / (bands / pat) as f64;
                for b in (j..bands).step_by(pat) {
                    out[b * wins + w] += (loud[b] - mean) / win as f64;
                    plain[b * wins + w] += loud[b] / win as f64;
                }
            }
        }
    }
    (out, plain)
}

/// Which stretches of each band of every frame are loud enough to take part, from the bands' loudness as it is
/// over the whole song: [frame][band * stretches + stretch]
fn loud_enough(bands: usize, wins: usize, plain: &[Vec<f64>]) -> Vec<Vec<bool>> {
    let middle = |v: Vec<f64>| median(&mut v.clone());
    let song: Vec<f64> = plain.iter().flat_map(|p| (0..wins).map(move |w| (0..bands).map(|b| p[b * wins + w]).sum::<f64>() / bands as f64)).collect();
    let song_middle = middle(song);
    let band_middle: Vec<f64> = (0..bands).map(|b| middle(plain.iter().flat_map(|p| p[b * wins..(b + 1) * wins].to_vec()).collect())).collect();
    plain
        .iter()
        .map(|p| {
            (0..bands * wins)
                .map(|i| {
                    let (b, w) = (i / wins, i % wins);
                    let all = (0..bands).map(|j| p[j * wins + w]).sum::<f64>() / bands as f64;
                    all >= song_middle - KEY_QUIET && p[i] >= band_middle[b] - KEY_QUIET_BAND
                })
                .collect()
        })
        .collect()
}

/// Puts `v` in order, `before` saying which of two comes first; equals keep their order. A few hundred at most,
/// and a sort of this size keeps the codec small
fn order<T: Copy>(v: &mut [T], before: impl Fn(&T, &T) -> bool) {
    for i in 1..v.len() {
        let x = v[i];
        let mut j = i;
        while j > 0 && before(&x, &v[j - 1]) {
            v[j] = v[j - 1];
            j -= 1;
        }
        v[j] = x;
    }
}

/// The comparisons the song answers clearly in a frame, each stretch of a band in one at most: [band, stretch,
/// stretch]
fn comparisons(c: &Config, bands: usize, level: &[f64], loud: &[bool]) -> Vec<[u8; 3]> {
    let wins = c.key_wins();
    let mut all = Vec::new();
    for b in 0..bands {
        let mut pairs: Vec<(f64, usize, usize)> = Vec::new();
        for x in (0..wins).filter(|&x| loud[b * wins + x]) {
            for y in (x + 1..wins).filter(|&y| loud[b * wins + y]) {
                pairs.push(((level[b * wins + x] - level[b * wins + y]).abs(), x, y));
            }
        }
        order(&mut pairs, |p, q| p.0 > q.0);
        let mut used = vec![false; wins];
        for (gap, x, y) in pairs {
            if !used[x] && !used[y] {
                used[x] = true;
                used[y] = true;
                all.push((gap, [b as u8, x as u8, y as u8]));
            }
        }
    }
    order(&mut all, |p, q| p.0 > q.0);
    let mut chosen: Vec<[u8; 3]> = all.iter().enumerate().filter(|(i, p)| *i < KEY_LEAST || p.0 >= KEY_CLEAR).take(KEY_MOST).map(|(_, p)| p.1).collect();
    // kept in an order that says nothing of how clear each one is
    order(&mut chosen, |p, q| p < q);
    chosen
}

/// How many frames fit in this many samples
pub fn slots(c: &Config, samples: usize) -> usize {
    samples.saturating_sub(LEAD + TAIL) / c.frame_samples()
}

/// Listens to the song and makes the score for it alone: see `make_set`
pub fn make(c: &Config, mono: &[f32], note: &[u8], flags: u8) -> Result<Vec<u8>, &'static str> {
    make_set(c, &[mono], note, flags, 0, false)
}

/// Which parts each song carries: the parts dealt out in an order the seed picks, as evenly as they go
fn deal(c: &Config, parts: usize, songs: usize) -> Vec<Vec<u8>> {
    let mut all: Vec<u8> = (0..parts as u8).collect();
    if songs > 1 {
        let mut rng = Rng::new(c.seed, 0xdea1);
        for i in (1..parts).rev() {
            all.swap(i, (rng.next() % (i as u64 + 1)) as usize);
        }
    }
    let mut at = 0;
    (0..songs)
        .map(|j| {
            let n = parts / songs + (j < parts % songs) as usize;
            at += n;
            all[at - n..at].to_vec()
        })
        .collect()
}

/// Listens to the songs and makes one score for them all, the note cut into `pieces` parts (or as few as fit
/// when that is fewer) and the parts dealt out among the songs, each song carrying its own parts round and round:
/// the note's key needs a share from every part, so every song.
///
/// The score: [parts, bands, frames low, frames high], then two bits for each band of each symbol of each frame,
/// the songs' frames one after another; then for each frame the number of comparisons in its key and the
/// comparisons, three bytes each; then the number of songs, each song's frames (two bytes, low first) and the part
/// each frame carries; then for each frame that does not first carry its part 32 bytes that turn its share of the
/// note's key into that of the frame that does. flags: 0x80 locked, 0x40 compressed; they travel in every frame
/// and mean nothing to this module.
///
/// `open`: each part is only scrambled by its own frame's key, not by the note's as well, so that a listener can
/// read each part as soon as it is heard (the songs' count in the score then has 0x80 set). The song is still needed
/// for every part; what is lost is only that no part can be read before all are there.
pub fn make_set(c: &Config, songs: &[&[f32]], note: &[u8], flags: u8, pieces: usize, open: bool) -> Result<Vec<u8>, &'static str> {
    c.check()?;
    if songs.is_empty() || songs.len() > 127 {
        return Err("an encoder needs one song or more");
    }
    let least = (note.len() + 4 + c.data() - 1) / c.data();
    let count = least.max(pieces).max(songs.len());
    if count > 255 {
        return Err("the message is too long for this encoder");
    }
    if count > note.len() + 4 {
        return Err("the message is too short for so many parts");
    }
    let dealt = deal(c, count, songs.len());
    // each frame: its song, its place in the song and its part
    let mut plan: Vec<(usize, usize, u8)> = Vec::new();
    for (j, song) in songs.iter().enumerate() {
        let n = slots(c, song.len()).min(65535);
        if n < dealt[j].len() {
            return Err("a song is too short for this message");
        }
        // a single song starts with its first part twice over, so that it is not lost if the start of the song is:
        // the first frame is the one most missed (the song is often still quiet there, or started late)
        let twice = songs.len() == 1 && n > dealt[j].len();
        let order: Vec<u8> = if twice { [dealt[j][0]].into_iter().chain(dealt[j].iter().copied()).collect() } else { dealt[j].clone() };
        // after the first round the parts go round again from the last one backwards: the last part, which came only
        // once and late, gets the next frame, and the first, which came twice, waits the longest
        let back = |i: usize| dealt[j][dealt[j].len() - 1 - (i - order.len()) % dealt[j].len()];
        plan.extend((0..n).map(|i| (j, i, if twice && i >= order.len() { back(i) } else { order[i % order.len()] })));
    }
    let frames = plan.len();
    if frames > 65535 {
        return Err("the songs are too long together");
    }
    let id = crc32(note) as u8 ^ (crc32(note) >> 8) as u8;
    let mut ear = Ear::new(c);
    let (bands, pat, syms, wins) = (ear.bands(), c.pat, c.syms(), c.key_wins());
    // first what each song answers in each of its frames; what is quiet is judged within the song
    let mut heard = Vec::new();
    let mut loud = Vec::new();
    for (j, song) in songs.iter().enumerate() {
        let mine: Vec<(Vec<f64>, Vec<f64>)> = plan.iter().filter(|f| f.0 == j).map(|f| levels(c, &mut ear, song, f.1)).collect();
        loud.extend(loud_enough(bands, wins, &mine.iter().map(|h| h.1.clone()).collect::<Vec<_>>()));
        heard.extend(mine.into_iter().map(|h| h.0));
    }
    let (mut asked, mut shares) = (Vec::new(), Vec::new());
    for k in 0..frames {
        let level = &heard[k];
        let chosen = comparisons(c, bands, level, &loud[k]);
        let answers: Vec<bool> = chosen.iter().map(|&[b, x, y]| level[b as usize * wins + x as usize] > level[b as usize * wins + y as usize]).collect();
        shares.push(song_key(c, b"share", k, &answers));
        asked.push((chosen, answers));
    }
    // the frame that first carries each part
    let first: Vec<usize> = (0..count).map(|p| plan.iter().position(|f| f.2 as usize == p).unwrap()).collect();
    let key = note_key(c, &first.iter().map(|&k| shares[k]).collect::<Vec<_>>());
    let parts = parts_of(note, count, if open { None } else { Some(&key) });
    let table = SCORE_HEAD + (frames * syms * bands * 2 + 7) / 8;
    let mut score = vec![0u8; table];
    score[0] = count as u8;
    score[1] = bands as u8;
    score[2] = frames as u8;
    score[3] = (frames >> 8) as u8;
    let mut d = vec![0.0f32; bands];
    for (k, &(j, i, p)) in plan.iter().enumerate() {
        let p = p as usize;
        let want = frame_signs(c, &parts[p], p, count, id, flags, &scramble(c, k, &asked[k].1));
        for s in 0..syms {
            ear.hear(songs[j], LEAD + (i * syms + s) * c.seg, &mut d);
            // the bands that move most in this symbol are the ones a room leaves standing
            let mut sizes: Vec<f64> = d.iter().map(|v| v.abs() as f64).collect();
            let middle = median(&mut sizes) as f32;
            for b in 0..bands {
                let at = ((k * syms + s) * bands + b) * 2;
                // first bit: set when the band's movement counts for the bit as it is, clear when upside down
                if (d[b] >= 0.0) == (want[s * pat + b % pat] > 0.0) {
                    score[SCORE_HEAD + at / 8] |= 1 << (at % 8);
                }
                // second bit: set when the band moves more than most
                if d[b].abs() > middle {
                    score[SCORE_HEAD + (at + 1) / 8] |= 1 << ((at + 1) % 8);
                }
            }
        }
    }
    for (chosen, _) in &asked {
        score.push(chosen.len() as u8);
        score.extend(chosen.iter().flatten());
    }
    score.push(songs.len() as u8 | if open { 0x80 } else { 0 });
    for j in 0..songs.len() {
        let n = plan.iter().filter(|f| f.0 == j).count();
        score.extend([n as u8, (n >> 8) as u8]);
    }
    score.extend(plan.iter().map(|f| f.2));
    for (k, f) in plan.iter().enumerate() {
        let p = f.2 as usize;
        if first[p] != k {
            score.extend(xor32(&shares[k], &shares[first[p]]));
        }
    }
    // the opening of the first song, before its message starts: how each band moves in each symbol, and whether it
    // moves more than most. It carries nothing of the message; it only lets a listener know the song is playing.
    let n = (LEAD / c.seg).min(songs[0].len() / c.seg).min(65535);
    score.extend([n as u8, (n >> 8) as u8]);
    let mut bits = vec![0u8; (n * bands * 2 + 7) / 8];
    for s in 0..n {
        ear.hear(songs[0], s * c.seg, &mut d);
        let mut sizes: Vec<f64> = d.iter().map(|v| v.abs() as f64).collect();
        let middle = median(&mut sizes) as f32;
        for b in 0..bands {
            let at = (s * bands + b) * 2;
            if d[b] >= 0.0 {
                bits[at / 8] |= 1 << (at % 8);
            }
            if d[b].abs() > middle {
                bits[(at + 1) / 8] |= 1 << ((at + 1) % 8);
            }
        }
    }
    score.extend(bits);
    Ok(score)
}

// ---------------------------------------------------------------- reading

/// The song heard at one speed: the bands sit where that speed puts them
struct Gear {
    speed: f64,
    edges: Vec<usize>,
    /// the loudness of the last few halves, `bands` values each, waiting for the half that follows them
    loud: Vec<f64>,
    /// what the ear heard for a symbol starting at each hop, `bands` values each; hops before `gone` are dropped
    raw: Vec<f32>,
    gone: usize,
    tried: usize,
    /// hops a frame may take at this speed
    need: usize,
}

pub struct Note {
    pub id: u8,
    pub count: usize,
    pub flags: u8,
    pub parts: Vec<Option<Vec<u8>>>,
    /// each part's share of the note's key
    shares: Vec<[u8; 32]>,
    /// the note without its CRC-32, once every part is here and they add up
    pub whole: Option<Vec<u8>>,
}

impl Note {
    pub fn have(&self) -> usize {
        self.parts.iter().filter(|p| p.is_some()).count()
    }
}

/// Finds the song's frames in what the microphone hears. It does not know where in the song the sound is, how
/// the symbols lie or how fast the song is played, so it listens at eight places inside a symbol, at a row of
/// speeds, and tries every place it hears as the start of every frame of the score.
pub struct Reader {
    c: Config,
    /// the score as what each band of each symbol counts for: 1 or WEAK, as it is or upside down
    score: Vec<f32>,
    bands: usize,
    frames: usize,
    parts: usize,
    mono: Vec<f32>,
    /// samples dropped from the front of `mono`
    gone: usize,
    /// hops listened to
    hops: usize,
    gears: Vec<Gear>,
    ear: Ear,
    sync: Vec<f64>,
    order: Vec<usize>,
    pub notes: Vec<Note>,
    /// the note that got a part last
    pub current: Option<usize>,
    pub good: usize,
    /// how well the frame heard last matched the song (0 when none was heard lately), and the best match of all
    pub level: f64,
    pub best: f64,
    last: Option<(usize, f64)>,
    pull: f64,
    /// the frame of the song heard last, and its bits, for show
    pub place: Option<usize>,
    pub live: Vec<i8>,
    pub misheard: usize,
    /// how fast the song was playing in the frame heard last: 1 is as it was made
    pub speed: f64,
    /// each frame's comparisons, and the answers once the song has given them
    questions: Vec<Vec<[u8; 3]>>,
    /// what turns a frame's share into its part's
    bridges: Vec<[u8; 32]>,
    /// the part each frame carries, and how many frames each song has, the songs' frames one after another
    pub plan: Vec<u8>,
    pub song_frames: Vec<usize>,
    /// each part can be read as soon as it is heard: the note is not scrambled as a whole
    pub open: bool,
    answers: Vec<Option<Vec<bool>>>,
    /// the most answers that had to be turned round for a frame
    pub flips: usize,
    /// where the song is, from the frame read last: its gear, the hop it began at (counted from the start), its
    /// frame and speed; and the next symbol from there to check against the score
    lock: Option<(usize, usize, usize, f64)>,
    next_sym: usize,
    /// how well the last symbols checked line up with the score, 0 for chance and 1 for clean
    track: Vec<f64>,
    /// when (in samples) each start of a frame that stood out was found, over the last few seconds
    near: Vec<usize>,
    /// frames whose start was found but that did not open
    pub garbled: usize,
    /// the song's opening, `bands` weights a symbol (empty in encoders made before it was kept)
    ping: Vec<f32>,
    /// for the last HOPS hops, how well the sound up to there has matched the opening up to each of its symbols
    ping_runs: Vec<Vec<f64>>,
    /// the next hop of the gear at speed 1 to match against the opening
    ping_next: usize,
    /// how well the opening matched lately, to PING_LEAST, and whether it ever matched that well
    pub ping_level: f64,
    pub pinged: bool,
    ping_at: usize,
    /// frames found that did not open alone: what each said bit by bit with its scrambling taken off, the answers the
    /// song gave for it and how hard it pulled; the two best of each frame
    held: Vec<Vec<(Vec<f64>, Vec<bool>, f64)>>,
}

impl Reader {
    pub fn new(c: &Config, score: &[u8]) -> Result<Reader, &'static str> {
        c.check()?;
        let ear = Ear::new(c);
        if score.len() < SCORE_HEAD {
            return Err("the encoder has no score");
        }
        let (parts, bands, frames) = (score[0] as usize, score[1] as usize, score[2] as usize | (score[3] as usize) << 8);
        let table = SCORE_HEAD + (frames * c.syms() * bands * 2 + 7) / 8;
        let fits = Err("the encoder's score does not fit its settings");
        if bands != ear.bands() || parts == 0 || frames < parts || score.len() < table {
            return fits;
        }
        let (mut at, mut questions) = (table, Vec::new());
        for _ in 0..frames {
            let n = *score.get(at).ok_or("the encoder's score does not fit its settings")? as usize;
            if at + 1 + n * 3 > score.len() || score[at + 1..at + 1 + n * 3].chunks(3).any(|q| q[0] as usize >= bands || q[1] as usize >= c.key_wins() || q[2] as usize >= c.key_wins()) {
                return fits;
            }
            questions.push(score[at + 1..at + 1 + n * 3].chunks(3).map(|q| [q[0], q[1], q[2]]).collect());
            at += 1 + n * 3;
        }
        let songs = *score.get(at).ok_or("the encoder's score does not fit its settings")? as usize;
        let open = songs & 0x80 != 0;
        let songs = songs & 0x7f;
        if songs == 0 || score.len() < at + 1 + songs * 2 + frames {
            return fits;
        }
        let song_frames: Vec<usize> = (0..songs).map(|j| score[at + 1 + j * 2] as usize | (score[at + 2 + j * 2] as usize) << 8).collect();
        at += 1 + songs * 2;
        let plan: Vec<u8> = score[at..at + frames].to_vec();
        at += frames;
        if song_frames.iter().sum::<usize>() != frames || plan.iter().any(|&p| p as usize >= parts) || (0..parts).any(|p| !plan.contains(&(p as u8))) {
            return fits;
        }
        let ends = at + (frames - parts) * 32;
        if score.len() < ends {
            return fits;
        }
        // and the opening, if the encoder keeps it
        let mut ping = Vec::new();
        if score.len() > ends {
            if score.len() < ends + 2 {
                return fits;
            }
            let n = score[ends] as usize | (score[ends + 1] as usize) << 8;
            let bits = &score[ends + 2..];
            if bits.len() != (n * bands * 2 + 7) / 8 {
                return fits;
            }
            ping = (0..n * bands)
                .map(|i| {
                    let two = bits[i / 4] >> (i % 4 * 2);
                    let weight = if two & 2 != 0 { 1.0 } else { WEAK as f32 };
                    if two & 1 == 1 { weight } else { -weight }
                })
                .collect();
        }
        let mut more = score[at..ends].chunks(32);
        let bridges = (0..frames)
            .map(|k| {
                let mut v = [0u8; 32];
                if plan[..k].contains(&plan[k]) {
                    v.copy_from_slice(more.next().unwrap());
                }
                v
            })
            .collect();
        let top = (c.half() / 2 - 1) as f64;
        let gears = (-GEARS..=GEARS)
            .map(|g| {
                let speed = 1.0 + g as f64 / 100.0;
                let slowest = speed * (1.0 - (FINE + 2) as f64 * FINE_STEP);
                Gear {
                    speed,
                    // a song played faster sounds higher by as much
                    edges: band_edges(c).iter().map(|f| (f * speed * c.half() as f64 / RATE as f64).round().min(top) as usize).collect(),
                    loud: Vec::new(),
                    raw: Vec::new(),
                    gone: 0,
                    tried: 0,
                    need: ((c.syms() - 1) as f64 * HOPS as f64 / slowest).ceil() as usize + 2,
                }
            })
            .collect();
        Ok(Reader {
            c: *c,
            score: (0..frames * c.syms() * bands)
                .map(|i| {
                    let two = score[SCORE_HEAD + i / 4] >> (i % 4 * 2);
                    let weight = if two & 2 != 0 { 1.0 } else { WEAK as f32 };
                    if two & 1 == 1 { weight } else { -weight }
                })
                .collect(),
            bands,
            frames,
            parts,
            mono: Vec::new(),
            gone: 0,
            hops: 0,
            gears,
            ear,
            sync: sync_word(c),
            order: spread(c),
            notes: Vec::new(),
            current: None,
            good: 0,
            level: 0.0,
            best: 0.0,
            last: None,
            pull: 0.0,
            place: None,
            live: Vec::new(),
            misheard: 0,
            speed: 1.0,
            questions,
            bridges,
            plan,
            song_frames,
            open,
            answers: vec![None; frames],
            flips: 0,
            lock: None,
            next_sym: 0,
            track: Vec::new(),
            near: Vec::new(),
            garbled: 0,
            ping_runs: if ping.is_empty() { Vec::new() } else { vec![vec![0.0; ping.len() / bands]; HOPS] },
            ping,
            ping_next: 0,
            ping_level: 0.0,
            pinged: false,
            ping_at: 0,
            held: vec![Vec::new(); frames],
        })
    }
    /// What symbol `sym` of frame `k` says when it is heard as `d`: one value for each of its bits
    fn fold(&self, k: usize, sym: usize, d: &[f32], out: &mut [f64]) {
        let (bands, pat) = (self.bands, self.c.pat);
        let at = (k * self.c.syms() + sym) * bands;
        let mut sums = [0.0f32; 4];
        for (b, (w, v)) in self.score[at..at + bands].iter().zip(d).enumerate() {
            sums[b % pat] += w * v;
        }
        for j in 0..pat {
            out[j] = sums[j] as f64 / (bands / pat) as f64;
        }
    }
    /// Symbols `syms` of frame `k`, heard from hop `first` of gear `q` on with the song playing at `speed`
    fn fold_frame(&self, q: usize, first: usize, k: usize, syms: impl Iterator<Item = usize>, speed: f64, soft: &mut [f64]) {
        let (bands, pat) = (self.bands, self.c.pat);
        let raw = &self.gears[q].raw;
        for s in syms {
            let at = (first + (s as f64 * HOPS as f64 / speed).round() as usize) * bands;
            self.fold(k, s, &raw[at..at + bands], &mut soft[s * pat..(s + 1) * pat]);
        }
    }
    pub fn feed(&mut self, samples: &[f32]) {
        self.mono.extend_from_slice(samples);
        let until = self.gone + self.mono.len();
        let (bands, pat, half) = (self.bands, self.c.pat, self.c.half());
        let hop = self.c.seg / HOPS;
        let mut loud = [0.0f64; 256];
        // a symbol is two halves, and the second half of one is the first half of the symbol half a symbol on
        while self.hops * hop + half <= until {
            self.ear.spectrum(&self.mono, self.hops * hop - self.gone);
            for gear in &mut self.gears {
                self.ear.loudness(&gear.edges, &mut loud);
                gear.loud.extend_from_slice(&loud[..bands]);
                if gear.loud.len() > bands * HOPS / 2 {
                    let d: Vec<f64> = (0..bands).map(|b| gear.loud[b] - loud[b]).collect();
                    for b in 0..bands {
                        let mean = (b % pat..bands).step_by(pat).map(|i| d[i]).sum::<f64>() / (bands / pat) as f64;
                        gear.raw.push((d[b] - mean) as f32);
                    }
                    gear.loud.drain(..bands);
                }
            }
            self.hops += 1;
        }
        self.listen_for_opening(until);
        let keep = self.hops * hop;
        if keep > self.gone + RATE {
            self.mono.drain(..keep - self.gone);
            self.gone = keep;
        }
        for q in 0..self.gears.len() {
            while self.gears[q].tried + self.gears[q].need <= self.gears[q].gone + self.gears[q].raw.len() / bands {
                self.attempt(q);
                self.gears[q].tried += 1;
            }
            // hops that have been tried as a start can go
            let gear = &mut self.gears[q];
            let old = gear.tried - gear.gone;
            if old > 4096 {
                gear.raw.drain(..old * bands);
                gear.gone = gear.tried;
            }
        }
        self.follow();
        self.level = match self.last {
            Some((at, score)) if until - at < self.c.frame_samples() * 3 / 2 => score,
            _ => 0.0,
        };
    }
    /// Matches each symbol heard (at speed 1) against every symbol of the song's opening, and follows each run of
    /// them that goes on as the song does: a run that matches well for a couple of seconds is the song.
    fn listen_for_opening(&mut self, until: usize) {
        if self.ping.is_empty() {
            return;
        }
        let bands = self.bands;
        let n = self.ping.len() / bands;
        let gear = &self.gears[GEARS as usize];
        let rows = gear.gone + gear.raw.len() / bands;
        let mut best = 0.0f64;
        while self.ping_next < rows {
            let t = self.ping_next;
            self.ping_next += 1;
            if t < gear.gone {
                continue;
            }
            let d = &gear.raw[(t - gear.gone) * bands..(t - gear.gone + 1) * bands];
            let vv: f64 = d.iter().map(|&v| v as f64 * v as f64).sum();
            let run = &mut self.ping_runs[t % HOPS];
            for j in (0..n).rev() {
                let w = &self.ping[j * bands..(j + 1) * bands];
                let (mut dot, mut ww) = (0.0f64, 0.0f64);
                for b in 0..bands {
                    dot += w[b] as f64 * d[b] as f64;
                    ww += w[b] as f64 * w[b] as f64;
                }
                let here = if vv > 0.0 { dot / (ww * vv).sqrt() } else { 0.0 };
                run[j] = here + if j > 0 { (1.0 - PING_FADE) * run[j - 1] } else { 0.0 };
                best = best.max(run[j] * PING_FADE);
            }
        }
        // the best match of the last second or so
        if best >= self.ping_level || until > self.ping_at + RATE {
            self.ping_level = best;
            self.ping_at = until;
        }
        if self.ping_level >= PING_LEAST {
            self.pinged = true;
        }
    }
    /// Checks each symbol heard since the frame read last against the score, as if the song played on from there
    fn follow(&mut self) {
        let Some((q, start, k, speed)) = self.lock else { return };
        let (bands, pat, syms) = (self.bands, self.c.pat, self.c.syms());
        let per = bands / pat;
        // what a sound that has nothing to do with the score gives
        let chance = (2.0 / (std::f64::consts::PI * per as f64)).sqrt();
        loop {
            let n = self.next_sym;
            let frame = k + n / syms;
            // three frames on, or into the next song, the place is no longer sure
            if n >= syms * 4 || frame >= self.frames || self.song_of(frame) != self.song_of(k) {
                self.lock = None;
                self.track.clear();
                return;
            }
            let gear = &self.gears[q];
            let hop = start + (n as f64 * HOPS as f64 / speed).round() as usize;
            if hop < gear.gone {
                self.next_sym += 1;
                continue;
            }
            let at = (hop - gear.gone) * bands;
            if at + bands > gear.raw.len() {
                return;
            }
            let (d, row) = (&gear.raw[at..at + bands], (frame * syms + n % syms) * bands);
            let mut sum = 0.0;
            for j in 0..pat {
                let (mut dot, mut ww, mut vv) = (0.0f64, 0.0f64, 0.0f64);
                for b in (j..bands).step_by(pat) {
                    let (w, v) = (self.score[row + b] as f64, d[b] as f64);
                    dot += w * v;
                    ww += w * w;
                    vv += v * v;
                }
                sum += dot.abs() / (ww * vv).sqrt().max(1e-12);
            }
            self.track.push(((sum / pat as f64 - chance) / (1.0 - chance)).clamp(0.0, 1.0));
            if self.track.len() > 24 {
                self.track.remove(0);
            }
            self.next_sym += 1;
        }
    }
    /// How well the song lines up with the score lately: 0 to 1 while the place in the song is known, -1 when not
    pub fn signal(&self) -> f64 {
        if self.lock.is_none() || self.track.is_empty() {
            return -1.0;
        }
        self.track.iter().sum::<f64>() / self.track.len() as f64
    }
    /// How many places stood out as the start of a frame over the last three seconds, 0 to 1: about 0 for other
    /// sound, about 1 for the song heard clearly (from one a second to fifty, on a log scale)
    pub fn searching(&self) -> f64 {
        let now = self.gone + self.mono.len();
        let n = self.near.iter().filter(|&&t| now - t <= RATE * 3).count() as f64 / 3.0;
        ((n.max(1.0)).ln() / 50f64.ln()).clamp(0.0, 1.0)
    }
    /// Tries the hop at `tried` of this gear as the start of each frame of the song
    fn attempt(&mut self, q: usize) {
        let c = self.c;
        let (pat, syms) = (c.pat, c.syms());
        let first = self.gears[q].tried - self.gears[q].gone;
        let gear = self.gears[q].speed;
        let mut soft = vec![0.0f64; syms * pat];
        let mut best = vec![0.0f64; syms * pat];
        for k in 0..self.frames {
            // the sync word first: it is cheap, and nearly every try ends here
            self.fold_frame(q, first, k, 0..c.sync_syms, gear, &mut soft);
            if soft[..c.sync_syms * pat].iter().zip(&self.sync).map(|(a, b)| a * b).sum::<f64>() <= 0.0 {
                continue;
            }
            let sync = normal(&soft[..c.sync_syms * pat]);
            let score = sync.iter().zip(&self.sync).map(|(a, b)| a * b).sum::<f64>() / self.sync.len() as f64;
            if score < SYNC_LEAST {
                continue;
            }
            // the sync word is too short to tell the speed closely. The frame is long enough: at the right speed
            // the bands of a group pull the same way to the end of it
            // (every fourth symbol is enough to tell)
            let (mut most, mut speed, mut mean) = (-1.0, gear, 0.0);
            for j in -FINE..=FINE {
                let at = gear * (1.0 + j as f64 * FINE_STEP);
                self.fold_frame(q, first, k, (0..syms).step_by(4), at, &mut soft);
                let pull = (0..syms).step_by(4).map(|s| soft[s * pat..(s + 1) * pat].iter().map(|v| v.abs()).sum::<f64>()).sum::<f64>();
                mean += pull / (2 * FINE + 1) as f64;
                if pull > most {
                    (most, speed) = (pull, at);
                }
            }
            // a frame of the song stands out at its own speed; chance does not
            if most < PEAK_LEAST * mean {
                continue;
            }
            // this place may be the start of a frame: the right song gives many, at its own frames and near them
            let now = self.gone + self.mono.len();
            self.near.push(now);
            if self.near.len() > 4096 {
                self.near.drain(..2048);
            }
            // and now closely, with every symbol
            let (near, mut most) = (speed, -1.0);
            for j in -2..=2 {
                let at = near * (1.0 + j as f64 * FINE_STEP / 2.0);
                self.fold_frame(q, first, k, 0..syms, at, &mut soft);
                let pull = soft.iter().map(|v| v.abs()).sum::<f64>();
                if pull > most {
                    (most, speed) = (pull, at);
                    best.copy_from_slice(&soft);
                }
            }
            let all = normal(&best);
            let score = all[..self.sync.len()].iter().zip(&self.sync).map(|(a, b)| a * b).sum::<f64>() / self.sync.len() as f64;
            self.read(q, first, k, &all, score, speed, most);
        }
    }
    /// What the song says for each stretch of each band of frame `k`, heard from hop `first` of gear `q`. The ear
    /// heard how each band moved from one half to the next; added up from the start of the frame, those moves give
    /// its loudness, and whatever the ear misheard in one half falls away again in the next.
    fn heard_levels(&self, q: usize, first: usize, speed: f64) -> Option<Vec<f64>> {
        let (bands, win, wins) = (self.bands, self.c.key_win(), self.c.key_wins());
        let raw = &self.gears[q].raw;
        let last = ((KEY_SKIP + wins * win) as f64 / speed).round() as usize + 1;
        if (first + HOPS / 2 * last) * bands > raw.len() {
            return None;
        }
        let mut level = vec![0.0f64; (last + 1) * bands];
        for j in 0..last {
            for b in 0..bands {
                level[(j + 1) * bands + b] = level[j * bands + b] - raw[(first + HOPS / 2 * j) * bands + b] as f64;
            }
        }
        let mut out = vec![0.0; bands * wins];
        for w in 0..wins {
            for h in 0..win {
                let j = ((KEY_SKIP + w * win + h) as f64 / speed).round() as usize;
                for b in 0..bands {
                    out[b * wins + w] += level[j * bands + b] / win as f64;
                }
            }
        }
        Some(out)
    }
    /// The frame's bytes when these answers unscramble it, and it then adds up and is the frame the score has here
    fn opens(&self, k: usize, scrambled: &[u8], answers: &[bool]) -> Option<Vec<u8>> {
        let c = self.c;
        let body: Vec<u8> = scrambled.iter().zip(scramble(&c, k, answers)).map(|(a, b)| a ^ b).collect();
        if crc16(&body[..c.body - 2]) != (body[c.body - 2] as u16) << 8 | body[c.body - 1] as u16 {
            return None;
        }
        let (size, index, count) = ((body[0] & 63) as usize, body[1] as usize, body[2] as usize);
        if size == 0 || size > c.data() || count != self.parts || index != self.plan[k] as usize {
            return None;
        }
        Some(body)
    }
    /// Asks the song for frame `k`'s key and unscrambles it. The answers it is least sure of are turned round,
    /// a few at a time, until the frame adds up.
    fn unscramble(&mut self, q: usize, first: usize, k: usize, speed: f64, scrambled: &[u8]) -> Option<Vec<u8>> {
        if let Some(answers) = &self.answers[k] {
            return self.opens(k, scrambled, answers);
        }
        let level = self.heard_levels(q, first, speed)?;
        let wins = self.c.key_wins();
        let n = self.questions[k].len();
        let asked: Vec<f64> = self.questions[k].iter().map(|&[b, x, y]| level[b as usize * wins + x as usize] - level[b as usize * wins + y as usize]).collect();
        let mut answers: Vec<bool> = asked.iter().map(|&v| v > 0.0).collect();
        let mut unsure: Vec<usize> = (0..n).collect();
        order(&mut unsure, |&i, &j| asked[i].abs() < asked[j].abs());
        let mut found = None;
        let mut flips = 0;
        'all: for (many, &among) in FLIPS.iter().enumerate() {
            let among = among.min(n);
            if many > among {
                break;
            }
            let mut pick: Vec<usize> = (0..many).collect();
            loop {
                for &i in &pick {
                    answers[unsure[i]] ^= true;
                }
                let body = self.opens(k, scrambled, &answers);
                if body.is_some() {
                    found = body;
                    flips = many;
                    break 'all;
                }
                for &i in &pick {
                    answers[unsure[i]] ^= true;
                }
                // the next choice of `many` among `among`
                let mut i = many;
                loop {
                    if i == 0 {
                        continue 'all;
                    }
                    i -= 1;
                    if pick[i] < among - many + i {
                        break;
                    }
                }
                pick[i] += 1;
                for j in i + 1..many {
                    pick[j] = pick[j - 1] + 1;
                }
            }
        }
        if found.is_some() {
            self.answers[k] = Some(answers);
            self.flips = self.flips.max(flips);
        }
        found
    }
    /// A frame that did not open alone, read together with the other frames heard that carry the same part: each
    /// frame's scrambling is taken off what it said (the code is linear, so that is a turn of signs), and what they
    /// said is added up bit by bit before it is decoded. Noise that sank each of them alone often does not sink the sum.
    fn together(&mut self, q: usize, first: usize, k: usize, speed: f64, coded: &[f64], pull: f64) -> Option<Vec<u8>> {
        let c = self.c;
        let level = self.heard_levels(q, first, speed)?;
        let wins = c.key_wins();
        let answers: Vec<bool> = self.questions[k].iter().map(|&[b, x, y]| level[b as usize * wins + x as usize] > level[b as usize * wins + y as usize]).collect();
        let mut bits: Vec<u8> = scramble(&c, k, &answers).iter().flat_map(|b| (0..8).rev().map(move |i| (b >> i) & 1)).collect();
        bits.extend([0u8; CONV_K - 1]);
        let mine: Vec<f64> = coded.iter().zip(conv_encode(&bits)).map(|(v, s)| if s == 1 { -v } else { *v }).collect();
        let adds_up = |sum: &[f64]| -> Option<Vec<u8>> {
            let bits = viterbi(sum);
            let mut body = vec![0u8; c.body];
            for i in 0..c.body * 8 {
                body[i >> 3] |= bits[i] << (7 - (i & 7));
            }
            if crc16(&body[..c.body - 2]) != (body[c.body - 2] as u16) << 8 | body[c.body - 1] as u16 {
                return None;
            }
            let (size, index, count) = ((body[0] & 63) as usize, body[1] as usize, body[2] as usize);
            (size > 0 && size <= c.data() && count == self.parts && index == self.plan[k] as usize).then_some(body)
        };
        let others: Vec<usize> = (0..self.frames).filter(|&j| j != k && self.plan[j] == self.plan[k] && !self.held[j].is_empty()).collect();
        let mut found = None;
        // with each one of them, then with the best of every one
        'all: for &j in &others {
            for h in &self.held[j] {
                let sum: Vec<f64> = mine.iter().zip(&h.0).map(|(a, b)| a + b).collect();
                if let Some(body) = adds_up(&sum) {
                    found = Some((body, vec![(j, h.1.clone())]));
                    break 'all;
                }
            }
        }
        if found.is_none() && others.len() > 1 {
            let mut sum = mine.clone();
            for &j in &others {
                for (a, b) in sum.iter_mut().zip(&self.held[j][0].0) {
                    *a += b;
                }
            }
            if let Some(body) = adds_up(&sum) {
                found = Some((body, others.iter().map(|&j| (j, self.held[j][0].1.clone())).collect()));
            }
        }
        match found {
            Some((body, with)) => {
                // the frame added up, so the answers heard for each of them were the song's
                for (j, a) in with {
                    self.answers[j] = Some(a);
                    self.held[j].clear();
                }
                self.answers[k] = Some(answers);
                self.held[k].clear();
                Some(body)
            }
            None => {
                let held = &mut self.held[k];
                held.push((mine, answers, pull));
                held.sort_by(|a, b| b.2.total_cmp(&a.2));
                held.truncate(2);
                None
            }
        }
    }
    fn read(&mut self, q: usize, first: usize, k: usize, soft: &[f64], score: f64, speed: f64, pull: f64) {
        let c = self.c;
        let from = c.sync_syms * c.pat;
        let coded: Vec<f64> = (0..c.coded()).map(|i| soft[from + self.order[i]]).collect();
        let bits = viterbi(&coded);
        let mut scrambled = vec![0u8; c.body];
        for i in 0..c.body * 8 {
            scrambled[i >> 3] |= bits[i] << (7 - (i & 7));
        }
        // the frame must add up and be the one the score has at this place in the song
        let Some(body) = self.unscramble(q, first, k, speed, &scrambled).or_else(|| self.together(q, first, k, speed, &coded, pull)) else {
            if score >= SYNC_LEAST {
                self.garbled += 1;
            }
            return;
        };
        let (size, index, count, id, flags) = ((body[0] & 63) as usize, body[1] as usize, body[2] as usize, body[3], body[0] & 0xc0);
        let share = xor32(&song_key(&c, b"share", k, self.answers[k].as_ref().unwrap()), &self.bridges[k]);
        // the same frame is found at neighbouring hops and speeds: it counts once
        let now = self.gone + self.mono.len();
        let again = matches!(self.last, Some((at, _)) if self.place == Some(k) && now - at < c.frame_samples() / 2);
        if again && self.pull >= pull {
            return;
        }
        self.best = self.best.max(score);
        self.good += !again as usize;
        self.last = Some((now, score));
        self.place = Some(k);
        self.speed = speed;
        self.pull = pull;
        self.live = soft.iter().map(|v| (*v > 0.0) as i8).collect();
        let start = first + self.gears[q].gone;
        if self.lock.map_or(true, |l| l.2 != k || l.1 != start) {
            self.lock = Some((q, start, k, speed));
            self.next_sym = c.syms();
        }
        let at = match self.notes.iter().position(|n| n.id == id && n.flags == flags) {
            Some(at) => at,
            None => {
                self.notes.push(Note { id, count, flags, parts: vec![None; count], shares: vec![[0; 32]; count], whole: None });
                self.notes.len() - 1
            }
        };
        let note = &mut self.notes[at];
        self.current = Some(at);
        if note.whole.is_some() {
            return;
        }
        let data = body[HEAD..HEAD + size].to_vec();
        if note.parts[index].as_ref() == Some(&data) {
            return;
        }
        note.parts[index] = Some(data);
        note.shares[index] = share;
        self.finish(at);
    }
    /// Once every part of note `at` is here: unscrambles it and checks that it adds up
    fn finish(&mut self, at: usize) {
        let c = self.c;
        let note = &mut self.notes[at];
        if note.whole.is_some() || note.have() != note.count {
            return;
        }
        let mut all: Vec<u8> = note.parts.iter().flatten().flatten().cloned().collect();
        let n = all.len().saturating_sub(4);
        if !self.open {
            for (b, s) in all.iter_mut().zip(stream(&note_key(&c, &note.shares), n)) {
                *b ^= s;
            }
        }
        if all.len() >= 4 && crc32(&all[..n]).to_be_bytes() == all[n..] {
            note.whole = Some(all[..n].to_vec());
        } else {
            // one part was misheard: start this note again
            self.misheard += 1;
            note.parts = vec![None; note.count];
        }
    }
    /// The parts of the note that got a part last, to be kept and given back later with `restore`, so that a
    /// listener can gather a note over several listens: [id, count, flags], then for each part 0, or 1, its
    /// length, its bytes and its share of the note's key
    pub fn kept(&self) -> Vec<u8> {
        let Some(at) = self.current else { return Vec::new() };
        let note = &self.notes[at];
        let mut out = vec![note.id, note.count as u8, note.flags];
        for (part, share) in note.parts.iter().zip(&note.shares) {
            match part {
                None => out.push(0),
                Some(p) => {
                    out.push(1);
                    out.push(p.len() as u8);
                    out.extend(p);
                    out.extend(share);
                }
            }
        }
        out
    }
    /// Takes back what `kept` gave. Returns whether it fits this encoder.
    pub fn restore(&mut self, b: &[u8]) -> bool {
        if b.len() < 3 || b[1] as usize != self.parts {
            return false;
        }
        let (id, count, flags) = (b[0], b[1] as usize, b[2]);
        let mut note = Note { id, count, flags, parts: vec![None; count], shares: vec![[0; 32]; count], whole: None };
        let mut at = 3;
        for i in 0..count {
            match b.get(at) {
                Some(0) => at += 1,
                Some(1) => {
                    let Some(&n) = b.get(at + 1) else { return false };
                    let n = n as usize;
                    if n > self.c.data() || at + 2 + n + 32 > b.len() {
                        return false;
                    }
                    note.parts[i] = Some(b[at + 2..at + 2 + n].to_vec());
                    note.shares[i].copy_from_slice(&b[at + 2 + n..at + 2 + n + 32]);
                    at += 2 + n + 32;
                }
                _ => return false,
            }
        }
        if at != b.len() {
            return false;
        }
        self.notes.retain(|n| !(n.id == id && n.flags == flags));
        self.notes.push(note);
        self.current = Some(self.notes.len() - 1);
        self.finish(self.notes.len() - 1);
        true
    }
    /// The first note that is whole
    pub fn whole(&self) -> Option<&Note> {
        self.notes.iter().find(|n| n.whole.is_some())
    }
    pub fn frames(&self) -> usize {
        self.frames
    }
    /// The song frame `k` is in
    pub fn song_of(&self, k: usize) -> usize {
        let mut end = 0;
        for (j, n) in self.song_frames.iter().enumerate() {
            end += n;
            if k < end {
                return j;
            }
        }
        0
    }
}

// ---------------------------------------------------------------- the page's side
// One encoder and one reader at a time. The page writes into buffers it asks for here.

struct World {
    config: Config,
    error: &'static str,
    song: Vec<f32>,
    songs: Vec<Vec<f32>>,
    note: Vec<u8>,
    score: Vec<u8>,
    reader: Option<Reader>,
    heard: Vec<f32>,
    kept: Vec<u8>,
}

static mut WORLD: Option<World> = None;

fn world() -> &'static mut World {
    unsafe {
        let w = &mut *std::ptr::addr_of_mut!(WORLD);
        w.get_or_insert_with(|| World { config: Config::default(), error: "", song: Vec::new(), songs: Vec::new(), note: Vec::new(), score: Vec::new(), reader: None, heard: Vec::new(), kept: Vec::new() })
    }
}

fn fail(e: &'static str) -> i32 {
    world().error = e;
    -1
}

/// The format's version: a page can tell an encoder file it does not know how to drive. 6 keeps the song's opening
/// (its first 10 s, before the message starts), and has heard(12) and heard(13); 5 can carry a note in
/// several songs, and has heard(11) and the songs' exports; 4 scrambles every frame
/// and the note with keys the song gives, and has heard(10); 3 has heard(9) and follows a song played up to 6 % slow or fast;
/// 2 needed the speed exact
#[no_mangle]
pub extern "C" fn version() -> i32 {
    6
}

/// Sets the encoder up. Returns 0, or -1 with the reason in error().
#[no_mangle]
pub extern "C" fn configure(seg: i32, pat: i32, sync_syms: i32, body: i32, lo: f64, hi: f64, seed_hi: u32, seed_lo: u32) -> i32 {
    let c = Config {
        seg: seg.max(0) as usize,
        pat: pat.max(0) as usize,
        sync_syms: sync_syms.max(0) as usize,
        body: body.max(0) as usize,
        lo,
        hi,
        seed: (seed_hi as u64) << 32 | seed_lo as u64,
    };
    match c.check() {
        Ok(()) => {
            let w = world();
            w.config = c;
            w.reader = None;
            0
        }
        Err(e) => fail(e),
    }
}

#[no_mangle]
pub extern "C" fn error() -> *const u8 {
    world().error.as_ptr()
}
#[no_mangle]
pub extern "C" fn error_len() -> i32 {
    world().error.len() as i32
}

/// Bytes of data in a frame, seconds in a frame, and frames that fit in this many samples
#[no_mangle]
pub extern "C" fn frame_data() -> i32 {
    world().config.data() as i32
}
#[no_mangle]
pub extern "C" fn frame_seconds() -> f64 {
    world().config.frame_samples() as f64 / RATE as f64
}
#[no_mangle]
pub extern "C" fn frames_in(samples: i32) -> i32 {
    slots(&world().config, samples.max(0) as usize) as i32
}

/// Seconds from the song's start to its first frame, and kept clear at its end
#[no_mangle]
pub extern "C" fn lead_seconds() -> f64 {
    LEAD_SECONDS as f64
}

/// Room for the song, mono, to make an encoder for
#[no_mangle]
pub extern "C" fn song_room(samples: i32) -> *mut f32 {
    let w = world();
    w.song = vec![0.0f32; samples.max(0) as usize];
    w.song.as_mut_ptr()
}
/// Room for the note's bytes
#[no_mangle]
pub extern "C" fn note_room(len: i32) -> *mut u8 {
    let w = world();
    w.note = vec![0u8; len.max(0) as usize];
    w.note.as_mut_ptr()
}
/// Puts the song in song_room aside for make_set_score, which makes one encoder for several songs
#[no_mangle]
pub extern "C" fn song_done() {
    let w = world();
    w.songs.push(std::mem::take(&mut w.song));
}
/// Makes the score for the songs put aside and the note, cut into `pieces` parts (fewer when it needs more);
/// with `open` set each part can be read as soon as it is heard (see make_set).
/// Returns its length in bytes, or -1.
#[no_mangle]
pub extern "C" fn make_set_score(flags: i32, pieces: i32, open: i32) -> i32 {
    let w = world();
    let songs: Vec<&[f32]> = w.songs.iter().map(|s| s.as_slice()).collect();
    let made = make_set(&w.config, &songs, &w.note, flags as u8, pieces.max(0) as usize, open != 0);
    w.songs = Vec::new();
    match made {
        Ok(score) => {
            w.score = score;
            w.score.len() as i32
        }
        Err(e) => fail(e),
    }
}
/// The listener's songs, and which song carries each part
#[no_mangle]
pub extern "C" fn songs() -> i32 {
    world().reader.as_ref().map_or(0, |r| r.song_frames.len() as i32)
}
#[no_mangle]
pub extern "C" fn part_song(index: i32) -> i32 {
    let Some(r) = &world().reader else { return -1 };
    r.plan.iter().position(|&p| p as i32 == index).map_or(-1, |k| r.song_of(k) as i32)
}
/// Makes the score for the song and the note. Returns its length in bytes, or -1.
#[no_mangle]
pub extern "C" fn make_score(flags: i32) -> i32 {
    let w = world();
    match make(&w.config, &w.song, &w.note, flags as u8) {
        Ok(score) => {
            w.score = score;
            w.song = Vec::new();
            w.score.len() as i32
        }
        Err(e) => fail(e),
    }
}
/// Room for a score to listen with; make_score leaves its result in the same place
#[no_mangle]
pub extern "C" fn score_room(len: i32) -> *mut u8 {
    let w = world();
    w.score = vec![0u8; len.max(0) as usize];
    w.score.as_mut_ptr()
}
#[no_mangle]
pub extern "C" fn score() -> *const u8 {
    world().score.as_ptr()
}

/// Starts listening afresh with the score in score_room
#[no_mangle]
pub extern "C" fn listen() -> i32 {
    let w = world();
    match Reader::new(&w.config, &w.score) {
        Ok(r) => {
            w.reader = Some(r);
            0
        }
        Err(e) => fail(e),
    }
}
/// Room for the next stretch of mono sound
#[no_mangle]
pub extern "C" fn heard_room(samples: i32) -> *mut f32 {
    let w = world();
    w.heard = vec![0.0f32; samples.max(0) as usize];
    w.heard.as_mut_ptr()
}
/// Takes in what was put in heard_room. Returns the number of good frames so far.
#[no_mangle]
pub extern "C" fn hear() -> i32 {
    let w = world();
    let Some(r) = &mut w.reader else { return fail("not listening") };
    r.feed(&w.heard);
    r.good as i32
}
/// 0 how well the frame heard last matched the song (1 is a clean match, 0 when none was heard lately), 1 parts of the note here, 2 its parts in all,
/// 3 its flags, 4 whether the note is whole, 5 times the note had to start again, 6 the best match so far,
/// 7 the frame of the song heard last (-1 for none), 8 frames in the song, 9 how fast the song was playing in that
/// frame (1 is as it was made), 10 the most answers of the song's key that had to be turned round for a frame,
/// 11 the song the frame heard last is in (-1 for none), 12 how well the song's opening matches lately, 0 to 1 at
/// enough (-1 when the encoder keeps no opening), 13 whether the opening has been heard
#[no_mangle]
pub extern "C" fn heard(what: i32) -> f64 {
    let Some(r) = &world().reader else { return 0.0 };
    let current = r.current.map(|i| &r.notes[i]);
    match what {
        0 => r.level,
        1 => current.map_or(0, |n| n.have()) as f64,
        2 => r.parts as f64,
        3 => r.whole().or(current).map_or(0, |n| n.flags) as f64,
        4 => r.whole().is_some() as i32 as f64,
        5 => r.misheard as f64,
        6 => r.best,
        7 => r.place.map_or(-1.0, |k| k as f64),
        8 => r.frames as f64,
        9 => r.speed,
        10 => r.flips as f64,
        11 => r.place.map_or(-1.0, |k| r.song_of(k) as f64),
        12 => if r.ping.is_empty() { -1.0 } else { (r.ping_level / PING_LEAST).min(1.0) },
        13 => r.pinged as i32 as f64,
        _ => 0.0,
    }
}
/// Makes what the reader has of its note ready to keep; returns its length. kept() is where it is.
#[no_mangle]
pub extern "C" fn keep() -> i32 {
    let w = world();
    w.kept = w.reader.as_ref().map_or(Vec::new(), |r| r.kept());
    w.kept.len() as i32
}
#[no_mangle]
pub extern "C" fn kept() -> *const u8 {
    world().kept.as_ptr()
}
/// Room for what was kept, and restore() hands it to the reader. Returns 1 when it fitted.
#[no_mangle]
pub extern "C" fn kept_room(len: i32) -> *mut u8 {
    let w = world();
    w.kept = vec![0u8; len.max(0) as usize];
    w.kept.as_mut_ptr()
}
#[no_mangle]
pub extern "C" fn restore() -> i32 {
    let w = world();
    let Some(r) = &mut w.reader else { return 0 };
    r.restore(&w.kept) as i32
}

/// How well the song lines up with the score lately, 0 to 1, or -1 when the place in the song is not known; how much
/// stood out as the start of a frame over the last three seconds, 0 to 1; and frames found that did not open
#[no_mangle]
pub extern "C" fn signal() -> f64 {
    world().reader.as_ref().map_or(-1.0, |r| r.signal())
}
#[no_mangle]
pub extern "C" fn searching() -> f64 {
    world().reader.as_ref().map_or(0.0, |r| r.searching())
}
#[no_mangle]
pub extern "C" fn garbled() -> i32 {
    world().reader.as_ref().map_or(0, |r| r.garbled as i32)
}

/// The bits of the frame heard last as 0 and 1, for show
#[no_mangle]
pub extern "C" fn live() -> *const i8 {
    world().reader.as_ref().map_or(std::ptr::null(), |r| r.live.as_ptr())
}
#[no_mangle]
pub extern "C" fn live_len() -> i32 {
    world().reader.as_ref().map_or(0, |r| r.live.len() as i32)
}
/// Whether each part can be read as soon as it is heard; and a part's bytes, as they were in the note, once it is
/// here (part_len -1 while it is not). The last part ends in the note's CRC-32, 4 bytes.
#[no_mangle]
pub extern "C" fn open_parts() -> i32 {
    world().reader.as_ref().map_or(0, |r| r.open as i32)
}
#[no_mangle]
pub extern "C" fn part_len(index: i32) -> i32 {
    let Some(r) = &world().reader else { return -1 };
    r.current.and_then(|i| r.notes[i].parts.get(index as usize)).and_then(|p| p.as_ref()).map_or(-1, |p| p.len() as i32)
}
#[no_mangle]
pub extern "C" fn part(index: i32) -> *const u8 {
    let Some(r) = &world().reader else { return std::ptr::null() };
    r.current.and_then(|i| r.notes[i].parts.get(index as usize)).and_then(|p| p.as_ref()).map_or(std::ptr::null(), |p| p.as_ptr())
}
/// Whether this part of the note is here
#[no_mangle]
pub extern "C" fn part_here(index: i32) -> i32 {
    let Some(r) = &world().reader else { return 0 };
    r.current.map_or(0, |i| r.notes[i].parts.get(index as usize).map_or(0, |p| (p.is_some() || r.notes[i].whole.is_some()) as i32))
}
/// The whole note's bytes
#[no_mangle]
pub extern "C" fn found() -> *const u8 {
    world().reader.as_ref().and_then(|r| r.whole()).and_then(|n| n.whole.as_ref()).map_or(std::ptr::null(), |v| v.as_ptr())
}
#[no_mangle]
pub extern "C" fn found_len() -> i32 {
    world().reader.as_ref().and_then(|r| r.whole()).and_then(|n| n.whole.as_ref()).map_or(0, |v| v.len() as i32)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sha() {
        let hex = |v: [u8; 32]| v.iter().map(|b| format!("{b:02x}")).collect::<String>();
        assert_eq!(hex(sha256(b"abc")), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
        assert_eq!(hex(sha256(&[b'a'; 1000])), "41edece42d63e8d9bf515a9ba6932e1c20cbc9f5a5d134645adb5db1b9737ea3");
    }

    /// A minute and a half of something with notes, noise and beats in it, as the page's tests make
    fn song(key: u32) -> Vec<f32> {
        let mut seed = key;
        let mut rnd = || {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            seed as f64 / 4294967296.0 - 0.5
        };
        let scale = [220.0, 247.0, 277.0, 330.0, 370.0, 392.0, 440.0, 494.0];
        let tune: Vec<f64> = (0..64).map(|_| scale[((rnd() + 0.5) * 8.0) as usize % 8]).collect();
        let mut noise = 0.0;
        (0..RATE * 95)
            .map(|i| {
                let t = i as f64 / RATE as f64;
                let beat = (t * 2.0) % 1.0;
                let note = tune[(t * 2.0) as usize % 64];
                noise = 0.7 * noise + 0.3 * rnd();
                let v: f64 = (1..=12).map(|h| (2.0 * PI * note * h as f64 * t).sin() / h as f64).sum();
                (0.12 * v * (-2.0 * beat).exp() + 0.25 * noise * (-12.0 * beat).exp() + 0.05 * rnd()) as f32
            })
            .collect()
    }

    fn hears(c: &Config, score: &[u8], sound: &[f32]) -> Option<Vec<u8>> {
        let mut r = Reader::new(c, score).unwrap();
        for chunk in sound.chunks(RATE / 4) {
            r.feed(chunk);
        }
        r.whole().and_then(|n| n.whole.clone())
    }

    #[test]
    fn the_song_holds_the_key() {
        let c = Config { seed: 77, ..Config::default() };
        let tune = song(1);
        let note = b"the song holds the key to this, and nothing else does";
        let score = make(&c, &tune, note, 0).unwrap();
        assert_eq!(hears(&c, &score, &tune).as_deref(), Some(&note[..]), "the song itself opens it");
        // the same score with every comparison the other way round: what the song answers no longer fits
        let table = SCORE_HEAD + (score[2] as usize * c.syms() * score[1] as usize * 2 + 7) / 8;
        let mut turned = score.clone();
        let mut at = table;
        for _ in 0..score[2] {
            let n = turned[at] as usize;
            for q in turned[at + 1..at + 1 + n * 3].chunks_mut(3) {
                q.swap(1, 2);
            }
            at += 1 + n * 3;
        }
        assert_eq!(hears(&c, &turned, &tune), None, "turned round, the key is wrong");
        // and another song through the right score gives nothing
        assert_eq!(hears(&c, &score, &song(2)), None);
        // heard in two halves by two listeners, with what the first kept given to the second
        // the first hears the first two frames, the second the third
        let half = LEAD + c.frame_samples() * 2 + c.frame_samples() / 8;
        let mut first = Reader::new(&c, &score).unwrap();
        for chunk in tune[..half].chunks(RATE / 4) {
            first.feed(chunk);
        }
        assert!(first.whole().is_none() && first.kept().len() > 3, "half the song holds some parts, not all");
        let mut second = Reader::new(&c, &score).unwrap();
        assert!(second.restore(&first.kept()));
        for chunk in tune[half - c.frame_samples() / 4..].chunks(RATE / 4) {
            second.feed(chunk);
        }
        assert_eq!(second.whole().and_then(|n| n.whole.clone()).as_deref(), Some(&note[..]), "the parts add up over two listens");
    }

    #[test]
    fn a_note_in_two_songs() {
        let c = Config { seed: 78, ..Config::default() };
        let (a, b) = (song(1), song(3));
        let note = b"half of this is in one song and half in the other";
        let score = make_set(&c, &[&a, &b], note, 0, 4, false).unwrap();
        assert_eq!(score[0], 4);
        // each song carries two of the four parts, the same two round and round
        let mut r = Reader::new(&c, &score).unwrap();
        let carried = |r: &Reader, j: usize| -> Vec<u8> {
            let from: usize = r.song_frames[..j].iter().sum();
            let mut v: Vec<u8> = r.plan[from..from + r.song_frames[j]].to_vec();
            v.sort();
            v.dedup();
            v
        };
        assert_eq!((carried(&r, 0).len(), carried(&r, 1).len()), (2, 2));
        for chunk in a.chunks(RATE / 4) {
            r.feed(chunk);
        }
        assert!(r.whole().is_none(), "one song is not enough");
        let note_a = &r.notes[r.current.unwrap()];
        let have: Vec<u8> = (0..4u8).filter(|&p| note_a.parts[p as usize].is_some()).collect();
        assert_eq!(have, carried(&r, 0), "the first song brings its own parts");
        // the other song, heard later by another listener that was given what the first kept
        let mut second = Reader::new(&c, &score).unwrap();
        assert!(second.restore(&r.kept()));
        for chunk in b.chunks(RATE / 4) {
            second.feed(chunk);
        }
        assert_eq!(second.whole().and_then(|n| n.whole.clone()).as_deref(), Some(&note[..]), "both songs open it");
        // the second song alone does not
        assert_eq!(hears(&c, &score, &b), None);
    }

    #[test]
    fn open_parts_read_as_they_come() {
        let c = Config { seed: 79, ..Config::default() };
        let tune = song(4);
        let note = b"tread as soon as it is heard";
        let score = make_set(&c, &[&tune], note, 0, 0, true).unwrap();
        let mut r = Reader::new(&c, &score).unwrap();
        assert!(r.open);
        // after the first frame alone: its part is the note's first bytes, as they are
        let first = LEAD + c.frame_samples() + c.frame_samples() / 8;
        for chunk in tune[..first].chunks(RATE / 4) {
            r.feed(chunk);
        }
        let n = &r.notes[r.current.expect("the first frame is heard")];
        let p = n.parts[0].as_ref().expect("its part is here");
        assert_eq!(&p[..], &note[..p.len()]);
        for chunk in tune[first..].chunks(RATE / 4) {
            r.feed(chunk);
        }
        assert_eq!(r.whole().and_then(|n| n.whole.clone()).as_deref(), Some(&note[..]));
        // and nothing reads without the song
        assert_eq!(hears(&c, &score, &song(5)), None);
    }
}
