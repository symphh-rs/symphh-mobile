#!/usr/bin/env bash
# Installs an APK on a running emulator, plays a song with it as a person would,
# and keeps what was seen:
#
#   android/try.sh dist/sympHH-x86_64.apk seen/
#
# Fails when the app does not draw, breaks, stops playing behind another app, or
# does not do what the lock screen's buttons ask. Needs ffmpeg for the songs.
# For an emulator only: it takes away what an earlier sympHH kept.

set -euo pipefail

apk="${1:?name the APK}"
seen="${2:?name a folder for what is seen}"
app=io.github.symphhrs.symphh
here="$(cd "$(dirname "$0")" && pwd)"
mkdir -p "$seen"

case "$(adb get-serialno)" in
    emulator-*) ;;
    *) echo "this is not an emulator" >&2; exit 2 ;;
esac

keep_logs() {
    adb logcat -d > "$seen/logcat.txt" 2>/dev/null || true
    adb exec-out cat "/sdcard/Android/data/$app/files/symphh.log" > "$seen/symphh.log" 2>/dev/null || true
    echo "----- the app's log -----"
    cat "$seen/symphh.log" || true
    echo "----- what Android says of it -----"
    grep -E "$app|sympHH|AndroidRuntime|DEBUG +:|RustStdoutStderr" "$seen/logcat.txt" | tail -80 || true
}
trap keep_logs EXIT
fail() { echo "::error::$*"; exit 1; }
picture() { adb exec-out screencap -p > "$seen/$1.png"; }
# Wait up to $1 seconds for the log to say $2.
says() {
    for _ in $(seq "$1"); do
        adb logcat -d | grep -F "$2" > /dev/null && return 0
        adb shell pidof "$app" > /dev/null || return 1
        sleep 1
    done
    return 1
}

# Android's own word on what sympHH plays: PLAYING, PAUSED, or nothing.
state() {
    adb shell dumpsys media_session | tr -d '\r' | awk -v app="$app" '
        /package=/ { ours = index($0, "package=" app) }
        ours && /state=PlaybackState/ { print; exit }' |
        sed -E 's/.*state=PlaybackState \{state=([A-Z]*)\(?([0-9]*).*/\1\2/; s/^3$/PLAYING3/; s/^2$/PAUSED2/; s/[0-9]*$//'
}
becomes() {
    for _ in $(seq 20); do
        [ "$(state)" = "$1" ] && return 0
        sleep 0.5
    done
    echo "Android says: $(adb shell dumpsys media_session | grep -A12 "package=$app" | head -30)"
    return 1
}
# Tap at $1 across and $2 down, in the app's own pixels. A place down that is
# less than 0 counts from the bottom. The bars of the system are left out.
measure() {
    adb shell dumpsys window > "$seen/window.txt"
    read -r wide high < <(adb shell wm size | tail -1 | tr -d '\r' | sed -E 's/.*: ([0-9]+)x([0-9]+)/\1 \2/')
    dots="$(adb shell wm density | tail -1 | tr -d '\r' | sed 's/.*: //')"
    top="$(grep -m1 -oE 'type=statusBars frame=\[0,0\]\[[0-9]+,[0-9]+' "$seen/window.txt" | sed 's/.*,//' || true)"
    foot="$(grep -m1 -oE 'type=navigationBars frame=\[0,[0-9]+' "$seen/window.txt" | sed 's/.*,//' || true)"
    top="${top:-0}" foot="${foot:-$high}"
    echo "screen ${wide}x$high at $dots, bars end at $top and begin at $foot"
}
tap() {
    local x y
    x=$(($1 * dots / 160))
    if [ "$2" -lt 0 ]; then y=$((foot + $2 * dots / 160)); else y=$((top + $2 * dots / 160)); fi
    adb shell input tap "$x" "$y"
}

"$here/songs.sh" "$seen/songs"
# A phone that has just started does not take files yet.
for _ in $(seq 60); do
    adb shell 'mkdir -p /sdcard/Music && touch /sdcard/Music/.try && rm /sdcard/Music/.try' > /dev/null 2>&1 && break
    sleep 1
done
adb push "$seen"/songs/*.flac /sdcard/Music/ > /dev/null
rm -r "$seen/songs"

adb uninstall "$app" > /dev/null 2>&1 || true
adb install "$apk"
adb shell input keyevent KEYCODE_WAKEUP
adb shell wm dismiss-keyguard
adb logcat -c
adb shell am start -W -n "$app/.SymphhActivity"
sleep 2
says 60 'the window presented its first frame' || fail "the app never drew anything"
sleep 5
picture 1-opened

# Behind another app and back: the system takes the window away meanwhile.
adb shell input keyevent KEYCODE_HOME
sleep 3
picture 2-home
adb shell pidof "$app" > /dev/null || fail "the app ended when it left the screen"
adb shell am start -W -n "$app/.SymphhActivity"
sleep 4
picture 3-back-again

measure

# The dictionary for Japanese lyrics is offered at the first start: not now.
tap 100 -52
# An emulator without a graphics card draws a few frames a second, and the
# sheet takes the taps until it is gone.
sleep 5

# A server's password is typed without the keyboard starting anew at each key:
# one that shows its digits would go back to its letters.
starts() { adb shell dumpsys input_method | grep -oE 'StartInput #[0-9]+' | tail -1 | tr -dc 0-9; }
shown() { adb shell dumpsys window | grep 'type=ime.*visible=true' > /dev/null; }
adb shell settings put secure show_ime_with_hard_keyboard 1
tap 200 388
sleep 3
# From the address to the name, and on to the password.
tap 200 168
sleep 4
adb shell input keyevent KEYCODE_ENTER
sleep 1
adb shell input keyevent KEYCODE_ENTER
sleep 3
picture 3a-password
if shown; then
    keys="$(adb shell dumpsys window | tr -d '\r' | grep -oE 'type=ime frame=\[0,[0-9]+' | sed 's/.*,//' | sort -n | tail -1)"
    before="$(starts)"
    for part in 4 5 6; do
        adb shell input tap $((wide * part / 10)) $((keys + (foot - keys) * 55 / 100))
        sleep 1
    done
    after="$(starts)"
    picture 3b-typed
    echo "the keyboard began $((after - before)) times while three keys were pressed"
    [ "$after" = "$before" ] || fail "the keyboard starts anew while a password is typed"
    adb shell input keyevent KEYCODE_BACK
    sleep 2
else
    fail "no keyboard came up to type a password with"
fi
adb shell input keyevent KEYCODE_BACK
sleep 3

# The phone's own music, which Android asks the person about first.
tap 200 480
sleep 3
picture 4-asked
adb shell pm grant "$app" android.permission.READ_MEDIA_AUDIO
sleep 2
# Mostly the question goes by itself then. Back would leave the app.
if adb shell dumpsys window | grep mCurrentFocus | grep permissioncontroller > /dev/null; then
    adb shell input keyevent KEYCODE_BACK
    sleep 1
fi
says 1 '6 songs in' || tap 200 480
says 30 '6 songs in' || fail "the songs on the phone were not found"
sleep 3
picture 5-home

third=$((wide * 160 / dots / 4))
tap $((third + third / 2)) -30
sleep 2
picture 6-library
tap 80 68
sleep 1
tap 160 230
says 20 'output open' || fail "no sound was started"
becomes PLAYING || fail "Android was not told that a song plays"
sleep 2
picture 7-playing

# On behind another app, and by the buttons of the lock screen or a headset.
adb shell input keyevent KEYCODE_HOME
sleep 5
becomes PLAYING || fail "the music stopped behind another app"
adb shell cmd statusbar expand-notifications
sleep 6
picture 8-notification
adb shell dumpsys media_session | grep -A12 "package=$app" | grep "mName='Like" > /dev/null ||
    echo "::warning::Android was given no button to like the song with"
adb shell cmd statusbar collapse
adb shell cmd media_session dispatch pause
becomes PAUSED || fail "pause did not pause"
adb shell cmd media_session dispatch play
becomes PLAYING || fail "play did not play"
adb shell cmd media_session dispatch next
sleep 2
becomes PLAYING || fail "the next song does not play"

adb shell am start -W -n "$app/.SymphhActivity"
sleep 3
picture 9-came-back
if shown; then fail "the keyboard came up with nothing to type in"; fi

# The size of everything, under Settings and Look, which only Android has.
tap 51 -30
sleep 2
tap 377 26
sleep 3
picture 9a-settings
tap 200 319
sleep 3
tap 344 392
sleep 4
picture 9b-larger
adb shell pidof "$app" > /dev/null || fail "the app ended when it was to be drawn larger"
# As large as before: all of it is a quarter further down now.
tap 205 490
sleep 4
picture 9c-as-before
adb shell input keyevent KEYCODE_BACK
sleep 2

# Under Playback: the music stops when the volume is put at nothing.
tap 200 201
sleep 3
tap 373 557
sleep 2
picture 9d-playback
# By its keys: a script is not allowed to set it outright.
press() { adb shell input keyevent $(for _ in $(seq "$2"); do echo "$1"; done); }
press KEYCODE_VOLUME_DOWN 16
becomes PAUSED || fail "the music did not stop at volume zero"
press KEYCODE_VOLUME_UP 5
becomes PLAYING || fail "the music did not go on when the volume came back"
# And for a call. Not every emulator has a telephone.
if adb emu gsm call 5550100 > /dev/null 2>&1; then
    sleep 3
    becomes PAUSED || echo "::warning::the music did not stop for a call"
    picture 9e-call
    adb emu gsm cancel 5550100 > /dev/null 2>&1 || true
    sleep 2
    becomes PLAYING || { echo "::warning::the music did not go on after a call"; adb shell cmd media_session dispatch play; }
    adb shell am start -W -n "$app/.SymphhActivity"
    sleep 2
fi
adb shell input keyevent KEYCODE_BACK
sleep 2

# Under Sound and Equaliser: a profile for headphones, from the internet.
tap 200 144
sleep 2
tap 200 100
sleep 2
picture 9f-equaliser
tap 200 557
sleep 8
tap 200 81
sleep 2
adb shell input text hd600
sleep 3
picture 9g-profiles
tap 200 146
sleep 8
picture 9h-profile
adb shell pidof "$app" > /dev/null || fail "the app ended when a profile was picked"
adb shell input keyevent KEYCODE_BACK
sleep 2
adb shell input keyevent KEYCODE_BACK
sleep 2
adb shell input keyevent KEYCODE_BACK
sleep 2
tap $((third + third / 2)) -30
sleep 2
tap 150 -92
sleep 3
picture 10-player
# Back closes the player, then goes to Home, then leaves, and the music plays on.
adb shell input keyevent KEYCODE_BACK
sleep 2
picture 11-back
adb shell input keyevent KEYCODE_BACK
sleep 1
adb shell input keyevent KEYCODE_BACK
sleep 3
picture 12-left
becomes PLAYING || fail "the music stopped when Back left the app"

adb logcat -d | grep 'PANIC\|FATAL EXCEPTION\|Fatal signal' && fail "the app broke, see the log"
adb shell pidof "$app" > /dev/null || fail "the app is not running any more"
echo "The app opened, found the songs, played, did what the buttons asked, and played on behind."
