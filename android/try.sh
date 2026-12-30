#!/usr/bin/env bash
# Installs an APK on a running emulator, starts it, and keeps what was seen:
#
#   android/try.sh dist/sympHH-x86_64.apk seen/
#
# Fails when the app does not draw, breaks, or is gone at the end. Nobody taps
# here: this is the app as it opens for the first time. For an emulator only,
# since it takes away what an earlier sympHH kept.

set -euo pipefail

apk="${1:?name the APK}"
seen="${2:?name a folder for what is seen}"
app=io.github.symphhrs.symphh
mkdir -p "$seen"

case "$(adb get-serialno)" in
    emulator-*) ;;
    *) echo "this is not an emulator" >&2; exit 2 ;;
esac

keep_logs() {
    adb logcat -d > "$seen/logcat.txt" 2>/dev/null || true
    adb exec-out cat "/sdcard/Android/data/$app/files/symphh.log" > "$seen/symphh.log" 2>/dev/null || true
    echo "----- the app's log -----"
    cat "$seen/symphh.log"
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

adb logcat -d | grep 'PANIC\|FATAL EXCEPTION\|Fatal signal' && fail "the app broke, see the log"
adb shell pidof "$app" > /dev/null || fail "the app is not running any more"
echo "The app opened, drew, left the screen and came back."
