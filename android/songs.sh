#!/usr/bin/env bash
# Makes a few songs to try the app with: tones with names, covers and words.
#
#   android/songs.sh music/
#
# Needs ffmpeg.

set -euo pipefail
to="${1:?name a folder}"
mkdir -p "$to"

# number, tone, colour, title, artist, album, words
song() {
    ffmpeg -v error -y -f lavfi -i "gradients=s=600x600:c0=$3:c1=0x101020:x0=0:y0=0:x1=600:y1=600" \
        -frames:v 1 "$to/cover.png"
    ffmpeg -v error -y -f lavfi -i "sine=frequency=$2:duration=45,volume=0.4" -i "$to/cover.png" \
        -map 0:a -map 1:v -c:a flac -c:v copy -disposition:v attached_pic \
        -metadata track="$1" -metadata title="$4" -metadata artist="$5" -metadata album="$6" -metadata lyrics="${7:-}" \
        "$to/$1.flac"
    rm "$to/cover.png"
}

words='[00:01.00]夜明けの空に星が消える
[00:06.00]静かな街を風が歩く
[00:11.00]君の声が遠くで響く
[00:16.00]新しい朝を待っている私たちは、長い長い坂道をゆっくりと登っていくのでしょう
[00:24.00]小さな光を胸に抱いて'

song 1 220 0xE0457B "Paper River" "Silver Coast" "First Light"
song 2 262 0x4B7BEC "Glass Cathedral" "Silver Coast" "First Light"
song 3 294 0x20BF6B "夜明けのうた" "sympHH" "Dawn" "$words"
song 4 330 0xF7B731 "A Song Whose Name Is So Long That It Does Not Fit on Any Phone" "Somebody With a Long Name, Another One" "Long Names"
song 5 349 0xA55EEA "Ember Bay" "Velvet Tide" "Harbour"
song 6 392 0x0FB9B1 "Quiet Letter" "Velvet Tide" "Harbour"
