//! A command line for trying the codec on WAV files (16-bit, 48 kHz):
//!   cli make song.wav score.bin "message" [key=value ...]
//!   cli read recording.wav score.bin [key=value ...]
//! Keys: seg pat sync body lo hi seed. The message goes in as it is, without the page's lock.
use muzak::{make, Config, Reader, RATE};
use std::fs;

fn read_wav(path: &str) -> Vec<Vec<f32>> {
    let b = fs::read(path).expect("cannot read the file");
    let (mut at, mut ch, mut rate) = (12, 1usize, 0usize);
    while at + 8 <= b.len() {
        let n = u32::from_le_bytes(b[at + 4..at + 8].try_into().unwrap()) as usize;
        match &b[at..at + 4] {
            b"fmt " => {
                ch = u16::from_le_bytes(b[at + 10..at + 12].try_into().unwrap()) as usize;
                rate = u32::from_le_bytes(b[at + 12..at + 16].try_into().unwrap()) as usize;
            }
            b"data" => {
                assert_eq!(rate, RATE, "the sound must be 48 kHz");
                let data = &b[at + 8..(at + 8 + n).min(b.len())];
                let frames = data.len() / 2 / ch;
                return (0..ch).map(|c| (0..frames).map(|i| i16::from_le_bytes([data[(i * ch + c) * 2], data[(i * ch + c) * 2 + 1]]) as f32 / 32768.0).collect()).collect();
            }
            _ => {}
        }
        at += 8 + n + (n & 1);
    }
    panic!("no sound in {path}")
}

fn main() {
    let all: Vec<String> = std::env::args().skip(1).collect();
    let (keys, args): (Vec<&String>, Vec<&String>) = all.iter().partition(|a| a.split_once('=').is_some_and(|(k, _)| k.chars().all(|c| c.is_ascii_lowercase())));
    let mut c = Config::default();
    for kv in keys {
        let (k, v) = kv.split_once('=').unwrap();
        let f: f64 = v.parse().expect("a number");
        match k {
            "seg" => c.seg = f as usize,
            "pat" => c.pat = f as usize,
            "sync" => c.sync_syms = f as usize,
            "body" => c.body = f as usize,
            "lo" => c.lo = f,
            "hi" => c.hi = f,
            "seed" => c.seed = f as u64,
            _ => panic!("unknown key {k}"),
        }
    }
    let mono = |path: &str| -> Vec<f32> {
        let ch = read_wav(path);
        (0..ch[0].len()).map(|i| ch.iter().map(|c| c[i]).sum::<f32>() / ch.len() as f32).collect()
    };
    match args[0].as_str() {
        "make" => {
            let score = make(&c, &mono(args[1]), args[3].as_bytes(), 0).unwrap_or_else(|e| panic!("{e}"));
            println!("score {} bytes: {} frames of {:.1} s, {} parts, {} bands", score.len(), score[2] as usize | (score[3] as usize) << 8, c.frame_samples() as f64 / RATE as f64, score[0], score[1]);
            fs::write(args[2], score).expect("cannot write the score");
        }
        "read" => {
            let score = fs::read(args[2]).expect("cannot read the score");
            let mut r = Reader::new(&c, &score).unwrap_or_else(|e| panic!("{e}"));
            let mut when = None;
            for (k, chunk) in mono(args[1]).chunks(RATE / 4).enumerate() {
                r.feed(chunk);
                if when.is_none() && r.whole().is_some() {
                    when = Some(k / 4 + 1);
                }
            }
            let have = r.current.map_or(0, |i| r.notes[i].have());
            match r.whole() {
                Some(n) => println!("WHOLE at {} s: good frames {}, best {:.2}, speed {:+.2} %, misheard {}: {}", when.unwrap(), r.good, r.best, (r.speed - 1.0) * 100.0, r.misheard, String::from_utf8_lossy(n.whole.as_ref().unwrap())),
                None => println!("not whole: good frames {}, parts {}, best {:.2}, speed {:+.2} %, misheard {}", r.good, have, r.best, (r.speed - 1.0) * 100.0, r.misheard),
            }
        }
        _ => panic!("make or read"),
    }
}
