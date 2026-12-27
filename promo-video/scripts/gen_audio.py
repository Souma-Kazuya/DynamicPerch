#!/usr/bin/env python3
"""Synthesize a crisp 32-second ambient-tech soundtrack + UI SFX for Dynamic Perch promo."""
import math
import os
import random
import struct
import wave

SR = 48000
DUR = 32.0
N = int(SR * DUR)

random.seed(42)

# Buffers (left, right)
L = [0.0] * N
R = [0.0] * N


def add_sample(idx: int, l: float, r: float):
    if 0 <= idx < N:
        L[idx] += l
        R[idx] += r


def add_pad_chord(t0: float, dur: float, freqs: list[float], amp: float = 0.085):
    i0 = int(t0 * SR)
    count = int(dur * SR)
    attack = int(0.45 * SR)
    release = int(0.8 * SR)
    for k in range(count):
        if i0 + k >= N:
            break
        env = 1.0
        if k < attack:
            env = (k / attack) ** 1.5
        elif k > count - release:
            env = max(0.0, (count - k) / release) ** 1.5
        t = k / SR
        sl = 0.0
        sr = 0.0
        for j, f in enumerate(freqs):
            det = 1.0 + (0.0025 if j % 2 == 0 else -0.0025)
            p1 = math.sin(2 * math.pi * f * t)
            p2 = 0.5 * math.sin(2 * math.pi * (f * det) * t + 0.6)
            p3 = 0.22 * math.sin(2 * math.pi * (f * 2.0) * t)
            pan = 0.35 + 0.3 * (j / max(1, len(freqs) - 1))
            val = (p1 + p2 + p3) * 0.45
            sl += val * (1.0 - pan * 0.4)
            sr += val * (0.6 + pan * 0.4)
        add_sample(i0 + k, sl * amp * env, sr * amp * env)


def add_kick(t0: float, amp: float = 0.26):
    i0 = int(t0 * SR)
    count = int(0.18 * SR)
    phase = 0.0
    for k in range(count):
        if i0 + k >= N:
            break
        t = k / SR
        freq = 44.0 + 115.0 * math.exp(-t * 36.0)
        phase += 2 * math.pi * freq / SR
        env = math.exp(-t * 18.0)
        s = math.sin(phase) * env * amp
        add_sample(i0 + k, s, s)


def add_hat(t0: float, amp: float = 0.045, open_hat: bool = False):
    i0 = int(t0 * SR)
    dur = 0.09 if open_hat else 0.032
    decay = 28.0 if open_hat else 95.0
    count = int(dur * SR)
    prev = 0.0
    for k in range(count):
        if i0 + k >= N:
            break
        t = k / SR
        n = random.uniform(-1.0, 1.0)
        # simple high-pass flavor
        hp = n - 0.75 * prev
        prev = n
        env = math.exp(-t * decay)
        s = hp * env * amp
        add_sample(i0 + k, s * 0.9, s * 1.1)


def add_pluck(t0: float, freq: float, amp: float = 0.09, pan: float = 0.5):
    i0 = int(t0 * SR)
    count = int(0.38 * SR)
    for k in range(count):
        if i0 + k >= N:
            break
        t = k / SR
        env = math.exp(-t * 9.5) * min(1.0, t * 250.0)
        s = (
            math.sin(2 * math.pi * freq * t)
            + 0.45 * math.sin(4 * math.pi * freq * t) * math.exp(-t * 18.0)
        ) * env * amp
        add_sample(i0 + k, s * (1.2 - pan), s * (0.2 + pan))


def add_chime(t0: float, freqs: list[float], step: float = 0.06, amp: float = 0.13):
    for idx, f in enumerate(freqs):
        add_pluck(t0 + idx * step, f, amp=amp, pan=0.35 + 0.3 * (idx % 2))


def add_whoosh(t0: float, dur: float = 0.28, amp: float = 0.09):
    i0 = int(t0 * SR)
    count = int(dur * SR)
    lp = 0.0
    for k in range(count):
        if i0 + k >= N:
            break
        u = k / count
        env = math.sin(math.pi * u) ** 1.4
        alpha = 0.04 + 0.35 * math.sin(math.pi * u)
        n = random.uniform(-1.0, 1.0)
        lp = lp + alpha * (n - lp)
        s = lp * env * amp
        add_sample(i0 + k, s, s)


# Harmony progression (F minor 9 -> Db maj7 -> Ab maj7 -> Eb6, 4s per chord)
chords = [
    [174.61, 207.65, 261.63, 311.13, 392.00],  # Fm9
    [138.59, 174.61, 207.65, 261.63, 349.23],  # Dbmaj7
    [207.65, 261.63, 311.13, 392.00],          # Abmaj7
    [155.56, 196.00, 233.08, 261.63, 349.23],  # Eb6/9
]

for bar in range(8):
    t_bar = bar * 4.0
    ch = chords[bar % len(chords)]
    add_pad_chord(t_bar, 4.15, ch, amp=0.078)
    # Subtle arpeggio plucks
    for step in range(8):
        t_note = t_bar + step * 0.5
        if 1.0 <= t_note <= 30.2:
            f = ch[(step + bar) % len(ch)] * (2.0 if step % 3 == 0 else 1.0)
            add_pluck(t_note, f, amp=0.042, pan=0.25 + 0.5 * ((step % 4) / 3.0))

# Gentle electronic beat (120 BPM = 0.5s quarter notes)
for beat in range(1, 61):
    t_b = beat * 0.5
    if t_b > 29.8:
        break
    if beat % 2 == 0:
        add_kick(t_b, amp=0.22 if t_b > 4.0 else 0.14)
    add_hat(t_b + 0.25, amp=0.036, open_hat=(beat % 4 == 3))
    if beat >= 8:
        add_hat(t_b, amp=0.022)

# Synced UI SFX aligned with storyboard timestamps
add_chime(0.35, [523.25, 659.25, 783.99, 1046.50], step=0.065, amp=0.11)  # Intro notch drop
add_whoosh(4.05, dur=0.30, amp=0.08)   # Transition 1->2
add_pluck(5.05, 880.0, amp=0.11)       # Volume pop
add_whoosh(6.10, dur=0.24, amp=0.07)   # Music expand
add_chime(8.05, [783.99, 987.77, 783.99, 987.77], step=0.14, amp=0.09)  # Incoming call ring
add_whoosh(9.55, dur=0.30, amp=0.08)   # Transition 2->3
add_pluck(11.00, 698.46, amp=0.08)     # Tab switch 1
add_pluck(12.50, 783.99, amp=0.08)     # Tab switch 2
add_pluck(14.00, 932.33, amp=0.08)     # Tab switch 3
add_whoosh(15.55, dur=0.30, amp=0.08)  # Transition 3->4
add_chime(16.25, [587.33, 880.0], step=0.07, amp=0.12)  # AI Agent alert
add_chime(19.25, [523.25, 659.25, 1046.50], step=0.055, amp=0.13)  # Allow approved
add_whoosh(20.90, dur=0.30, amp=0.08)  # Transition 4->5
for k, tm in enumerate([21.8, 22.7, 23.6, 24.5]):
    add_pluck(tm, 523.25 * (1.12 ** k), amp=0.085)  # Theme switches
add_whoosh(26.20, dur=0.32, amp=0.08)  # Transition 5->6
add_chime(26.85, [523.25, 659.25, 783.99, 1046.50, 1318.5], step=0.06, amp=0.11)  # Finale swell

# Master fade in/out + soft limiter
fade_in = int(0.25 * SR)
fade_out_start = int(30.2 * SR)
out_dir = os.path.join(os.path.dirname(__file__), "..", "public")
os.makedirs(out_dir, exist_ok=True)
wav_path = os.path.join(out_dir, "soundtrack.wav")

with wave.open(wav_path, "wb") as wf:
    wf.setnchannels(2)
    wf.setsampwidth(2)
    wf.setframerate(SR)
    frames = bytearray()
    for i in range(N):
        gain = 1.0
        if i < fade_in:
            gain = i / fade_in
        elif i > fade_out_start:
            gain = max(0.0, (N - i) / (N - fade_out_start))
        l = math.tanh(L[i] * gain * 1.15) * 0.92
        r = math.tanh(R[i] * gain * 1.15) * 0.92
        frames += struct.pack("<hh", int(l * 32767), int(r * 32767))
    wf.writeframes(frames)

print("Generated", wav_path)
