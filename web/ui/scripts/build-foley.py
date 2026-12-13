"""Pack Kenney CC0 audio for the table. See docs/sound-effects.md for inputs."""
import json
import struct
import subprocess
import sys
from pathlib import Path

import numpy as np
from scipy import signal

RATE = 24000
ROOT = Path(__file__).resolve().parents[1]
SOURCES = {p.stem: p for p in Path(sys.argv[1]).rglob('*.ogg')}
rng = np.random.default_rng(2375)
clips = {}


def read(name):
    data = subprocess.check_output(['ffmpeg', '-loglevel', 'error', '-i', SOURCES[name],
                                    '-ac', '1', '-ar', str(RATE), '-f', 'f32le', '-'])
    return np.frombuffer(data, dtype='<f4').astype(float)


def band(x, low=50, high=10500):
    sos = signal.butter(2, [low, high], btype='bandpass', fs=RATE, output='sos')
    return signal.sosfiltfilt(sos, x)


def add(name, x):
    # Retain the transient, with a short lead for interpolating across the cut.
    x = x / np.max(np.abs(x))
    audible = np.flatnonzero(abs(x) > .009)
    x = x[max(0, audible[0]-100):audible[-1]+320]
    x[:24] *= np.linspace(0, 1, 24)
    x[-240:] *= np.linspace(1, 0, 240)
    anchor = np.argmax(signal.fftconvolve(x*x, np.ones(120), mode='same'))
    clips[name] = (x, int(anchor))


def bloom(name, source, seconds, low, high):
    # Spread a real texture through a cloud of overlapping grains with
    # randomized phase. These are continuous beds for motion and resonances.
    x = band(clips[source][0], low, high)
    n = round(RATE * seconds)
    size = min(4096, len(x) // 2 * 2)
    hop = size // 5
    cloud = np.zeros(n+2*size)
    win = np.hanning(size)
    for i in range(0, n+size, hop):
        pos = round((len(x)-size) * i / (n+size))
        spectrum = np.abs(np.fft.rfft(win*x[pos:pos+size]))
        phase = np.exp(2j*np.pi*rng.random(len(spectrum)))
        grain = np.fft.irfft(spectrum*phase)
        cloud[i:i+size] += win*grain / (np.std(grain)+1e-7)
    add(name, cloud[size:size+n] * np.sin(np.linspace(0, np.pi, n))**1.7)


def family(name, key, count, start=1):
    for i in range(count):
        add(name+str(i), band(read(key.format(i+start))))


family('slide', 'cardSlide{}', 8)
family('place', 'cardPlace{}', 4)
family('push', 'cardShove{}', 4)
family('page', 'bookFlip{}', 3)
family('fabric', 'cloth{}', 4)
family('book', 'bookPlace{}', 3)
family('chip', 'chipLay{}', 3)
family('dice', 'diceThrow{}', 3)
family('creak', 'creak{}', 3)
family('ring', 'metalPot{}', 3)
add('cut0', band(read('knifeSlice')))
add('cut1', band(read('knifeSlice2')))
for name, key in [('leather', 'dropLeather'), ('fold', 'handleSmallLeather'), ('snap', 'handleSmallLeather2'),
                  ('fan', 'cardFan1'), ('pack', 'cardTakeOutPackage1'), ('rip', 'cardOpenPackage1'),
                  ('coin', 'handleCoins'), ('latch', 'metalLatch'), ('close', 'bookClose'), ('open', 'bookOpen')]:
    add(name, band(read(key)))
for name, key in [('wood', 'impact_wood_medium'), ('stick', 'impact_wood_light'),
                  ('plank', 'impact_plank_medium'), ('punch', 'impact_punch_heavy'),
                  ('thud', 'impact_soft_heavy'), ('glass', 'impact_glass_light'),
                  ('bell', 'impact_bell_heavy'), ('steel', 'impact_metal_medium'),
                  ('plate', 'impact_plate_heavy'), ('rock', 'impact_mining'),
                  ('grit', 'footstep_snow'), ('step', 'footstep_carpet')]:
    family(name, key+'_{:03d}', 2, 0)
bloom('silk', 'pack', .37, 450, 6300)
bloom('air', 'fabric3', .54, 150, 3900)
bloom('dust', 'page1', .44, 2100, 9900)
bloom('rumble', 'leather', .63, 70, 510)
bloom('breeze', 'grit0', 1.3, 240, 6400)
bloom('shine', 'glass0', .95, 500, 5100)
bloom('bronze', 'bell0', 1.55, 150, 3500)
bloom('growl', 'creak2', .73, 180, 1800)
# Little-endian, mono signed PCM16. The manifest records length and peak frame.
manifest = json.dumps({k: [len(x), peak] for k, (x, peak) in clips.items()}, separators=(',', ':')).encode()
if len(manifest) % 2:
    manifest += b' '
with (ROOT / 'src/lib/audio/foley.bin').open('wb') as out:
    out.write(struct.pack('<I', len(manifest)))
    out.write(manifest)
    for x, _ in clips.values():
        out.write(np.round(x*32760).astype('<i2').tobytes())
    print(len(clips), 'clips,', out.tell(), 'bytes')
