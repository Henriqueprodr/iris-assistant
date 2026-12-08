#!/bin/sh
# Generates Iris's UI sounds from scratch with ffmpeg (sine tones and filtered noise), into
# src-tauri/resources/sounds/. Every sound is synthesised here, so the files carry no third-party
# audio. Run from app/: sh scripts/make-sounds.sh
set -e
cd "$(dirname "$0")/.."
command -v ffmpeg >/dev/null || { echo "make-sounds: needs ffmpeg (brew install ffmpeg)"; exit 1; }
OUT=src-tauri/resources/sounds
mkdir -p "$OUT"

# fade_at <seconds> <fade>: when the closing fade starts
fade_at() { awk -v d="$1" -v f="$2" 'BEGIN { printf "%.3f", d - f }'; }
# tone <file> <seconds> <expression in t>: a mono expression rendered to 48 kHz stereo 16-bit
tone() {
  end=$(fade_at "$2" 0.02)
  ffmpeg -loglevel error -y -f lavfi -i "aevalsrc='$3':s=48000:d=$2" \
    -af "afade=t=in:d=0.004,afade=t=out:st=$end:d=0.02,alimiter=limit=0.9" \
    -ac 2 -c:a pcm_s16le "$OUT/$1"
}
# noise <file> <seconds> <filters>: shaped pink noise (whooshes, pen and marker strokes)
noise() {
  end=$(fade_at "$2" 0.03)
  ffmpeg -loglevel error -y -f lavfi -i "anoisesrc=color=pink:amplitude=0.6:d=$2:r=48000:seed=7" \
    -af "$3,afade=t=in:d=0.005,afade=t=out:st=$end:d=0.03,alimiter=limit=0.9" \
    -ac 2 -c:a pcm_s16le "$OUT/$1"
}

# bell <hz> <decay> [start]: a fundamental plus a quieter octave, decaying from <start> seconds
bell() { o=${3:-0}; echo "(sin(2*PI*$1*(t-$o))+0.3*sin(4*PI*$1*(t-$o)))*0.4*exp(-(t-$o)*$2)*gte(t,$o)"; }

# chat: open (up), close (down), send (quick up), receive (gentle chime)
tone text-open.wav 0.24 "$(bell 587 20)+$(bell 784 18 0.06)"
tone text-close.wav 0.24 "$(bell 784 20)+$(bell 587 18 0.06)"
tone text-send.wav 0.16 "sin(2*PI*(700+2600*t)*t)*0.4*exp(-t*22)"
tone text-receive.wav 0.5 "$(bell 880 10)+$(bell 1175 9 0.09)"
# the assistant needs you: three rising notes
tone question.wav 0.55 "$(bell 659 12)+$(bell 880 12 0.1)+$(bell 1319 7 0.2)"
# background jobs
tone job-start.wav 0.4 "$(bell 523 10)+$(bell 659 10 0.08)"
tone job-done.wav 0.75 "$(bell 523 8)+$(bell 659 8 0.09)+$(bell 784 5 0.18)"
tone job-fail.wav 0.5 "$(bell 466 9)+$(bell 349 8 0.12)"
tone job-close.wav 0.2 "$(bell 440 20)"
# drawing and pointing
tone nope-1.wav 0.26 "$(bell 196 14)+$(bell 196 14 0.12)"
tone nope-2.wav 0.26 "$(bell 175 14)+$(bell 175 14 0.12)"
noise whoosh-1.wav 0.35 "bandpass=f=900:w=1.2,volume='2.8*sin(PI*t/0.35)':eval=frame"
noise whoosh-2.wav 0.4 "bandpass=f=1300:w=1.4,volume='2.8*sin(PI*t/0.4)':eval=frame"
tone target-ping-1.wav 0.3 "$(bell 1568 14)"
tone target-ping-2.wav 0.3 "$(bell 1760 14)"
noise highlighter-1.wav 0.28 "highpass=f=2500,lowpass=f=7000,volume=2.2"
noise highlighter-2.wav 0.32 "highpass=f=2200,lowpass=f=6500,volume=2.2"
noise highlighter-3.wav 0.25 "highpass=f=2800,lowpass=f=7500,volume=2.2"
noise pen-flick-1.wav 0.09 "highpass=f=3000,volume=2.4"
noise pen-flick-2.wav 0.11 "highpass=f=2600,volume=2.4"
noise pen-flick-3.wav 0.08 "highpass=f=3400,volume=2.4"
tone copy-tick-1.wav 0.06 "sin(2*PI*2400*t)*0.5*exp(-t*90)"
tone copy-tick-2.wav 0.06 "sin(2*PI*2700*t)*0.5*exp(-t*90)"
# celebrations, start-up and the test button
tone tada-1.wav 0.85 "$(bell 523 7)+$(bell 659 7 0.08)+$(bell 784 7 0.16)+$(bell 1047 4 0.24)"
tone tada-2.wav 0.85 "$(bell 587 7)+$(bell 740 7 0.08)+$(bell 880 7 0.16)+$(bell 1175 4 0.24)"
tone reveal-boot.wav 0.7 "sin(2*PI*(400+900*t)*t)*0.25*sin(PI*t/0.7)+$(bell 1047 6 0.3)"
tone ding-1.wav 0.5 "$(bell 1047 7)"
tone ding-2.wav 0.5 "$(bell 1175 7)"
tone sparkle-1.wav 0.45 "$(bell 1568 12)+$(bell 2093 12 0.07)+$(bell 2637 12 0.14)"
tone sparkle-2.wav 0.45 "$(bell 1760 12)+$(bell 2349 12 0.07)+$(bell 2960 12 0.14)"
echo "make-sounds: wrote $(ls "$OUT"/*.wav | wc -l | tr -d ' ') files to $OUT"
