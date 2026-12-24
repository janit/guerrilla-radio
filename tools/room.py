"""room.py in.(mp3|wav) out.wav [rt60=0.4] [drr_db=0] [snr_db=20] [ppm=60] [skip=0] [seed=1] [lo=150] [hi=12000]
A rough speaker -> room -> microphone: band limit, soft clip, reverb, noise, clock drift, start part way in. 48 kHz mono out."""
import subprocess, sys, tempfile, os
import numpy as np
from scipy.io import wavfile
from scipy import signal

def read(path):
    with tempfile.TemporaryDirectory() as td:
        w = os.path.join(td, "d.wav")
        subprocess.run(["ffmpeg", "-v", "error", "-y", "-i", path, "-ar", "48000", "-ac", "1", w], check=True)
        sr, x = wavfile.read(w)
    return x.astype(np.float64) / 32768

def main():
    a = dict(rt60=0.4, drr_db=0.0, snr_db=20.0, ppm=60.0, skip=0.0, seed=1, lo=150.0, hi=12000.0)
    for kv in sys.argv[3:]:
        k, v = kv.split("="); a[k] = float(v)
    sr = 48000
    rng = np.random.default_rng(int(a["seed"]))
    x = read(sys.argv[1])[int(a["skip"] * sr):]
    sos = signal.butter(2, [a["lo"], a["hi"]], "bandpass", fs=sr, output="sos")
    x = signal.sosfilt(sos, x)
    # a small speaker: uneven response, a few resonances
    for f0, g, q in ((900, 5, 4), (2600, -6, 3), (5200, 4, 5)):
        b, c = signal.iirpeak(f0, q, fs=sr)
        x = x + (10 ** (g / 20) - 1) * signal.lfilter(b, c, x)
    x = np.tanh(1.5 * x / (np.max(np.abs(x)) + 1e-9)) / 1.5
    if a["rt60"] > 0:
        n = int(a["rt60"] * sr * 1.2)
        tail = rng.standard_normal(n) * np.exp(-6.908 * np.arange(n) / (a["rt60"] * sr))
        tail[: int(0.003 * sr)] = 0
        # a few strong early reflections (desk, wall)
        for ms, g in ((0.9, 0.5), (1.7, -0.35), (4.3, 0.3), (11.0, 0.25)):
            tail[int(ms * sr / 1000)] += g * np.sqrt(np.sum(tail ** 2)) * 0  # placed below, scaled with the direct sound
        tail *= 10 ** (-a["drr_db"] / 20) / np.sqrt(np.sum(tail ** 2))
        h = tail.copy(); h[0] = 1.0
        for ms, g in ((0.9, 0.5), (1.7, -0.35), (4.3, 0.3), (11.0, 0.25)):
            h[int(ms * sr / 1000)] += g
        x = signal.fftconvolve(x, h)[: len(x)]
    if a["ppm"]:
        n = len(x); t = np.arange(int(n / (1 + a["ppm"] * 1e-6))) * (1 + a["ppm"] * 1e-6)
        x = np.interp(t, np.arange(n), x)
    p = np.mean(x ** 2)
    noise = rng.standard_normal(len(x))
    noise = signal.lfilter([1], [1, -0.95], noise)  # low-heavy room noise
    noise *= np.sqrt(p / np.mean(noise ** 2)) * 10 ** (-a["snr_db"] / 20)
    x = x + noise
    x = x / np.max(np.abs(x)) * 0.5
    wavfile.write(sys.argv[2], sr, (x * 32767).astype(np.int16))

main()
