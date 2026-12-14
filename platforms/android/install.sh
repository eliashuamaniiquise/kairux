#!/usr/bin/env bash
# Instala un APK firmado en un dispositivo físico.
#
# Uso: install.sh [APK] [SERIAL] [PAQUETE] | install.sh --select [SERIAL]
#   APK    por defecto: target/android/kairux-android-probe.apk
#   SERIAL por defecto: el único dispositivo físico autorizado
#                        detectado con `adb devices -l`
#
# --select imprime el serial de un teléfono compatible. PAQUETE abre la app.
# Nunca usa emuladores,
# nunca desinstala ni borra datos: `adb install -r` conserva la app
# existente y falla si la firma difiere (decisión del desarrollador).
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "$SCRIPT_DIR/../.." && pwd)"
APK="${1:-$REPO_ROOT/target/android/kairux-android-probe.apk}"
SERIAL="${2:-}"
PACKAGE="${3:-}"

command -v adb >/dev/null 2>&1 || { echo "install-android: adb is missing from PATH" >&2; exit 1; }
[ "$APK" = "--select" ] || [ -f "$APK" ] || {
    echo "install-android: APK not found at '$APK'. Run platforms/android/build.sh first." >&2
    exit 1
}

is_physical() {
    local serial="$1"
    case "$serial" in
        emulator-*) return 1 ;;
    esac
    local kernel_qemu boot_qemu
    kernel_qemu="$(adb -s "$serial" shell getprop ro.kernel.qemu | tr -d '\r')" || return 1
    boot_qemu="$(adb -s "$serial" shell getprop ro.boot.qemu | tr -d '\r')" || return 1
    [ "$kernel_qemu" != "1" ] && [ "$boot_qemu" != "1" ]
}

# Candidatos: seriales en estado 'device' que no sean emuladores.
candidates=""
devices="$(adb devices -l)"
while IFS=$'\t ' read -r serial state _rest; do
    [ "$state" = "device" ] || continue
    is_physical "$serial" || continue
    candidates="$candidates $serial"
done <<< "$devices"

if [ -n "$SERIAL" ]; then
    case " $candidates " in
        *" $SERIAL "*) ;;
        *)
            echo "install-android: Authorized physical device '$SERIAL' was not found" >&2
            adb devices -l >&2
            exit 1
            ;;
    esac
else
    # shellcheck disable=SC2086 -- las palabras son seriales individuales
    set -- $candidates
    if [ "$#" -ne 1 ]; then
        if [ "$#" -eq 0 ]; then
            echo "install-android: No authorized physical Android device is connected" >&2
        else
            echo "install-android: Multiple physical devices are connected. Select one by serial." >&2
        fi
        printf '%s\n' "$devices" >&2
        exit 1
    fi
    SERIAL="$1"
fi

[ "$(adb -s "$SERIAL" get-state)" = "device" ] \
    || { echo "install-android: Device $SERIAL is not in the 'device' state" >&2; exit 1; }

if [ "$APK" = "--select" ] || [ -n "$PACKAGE" ]; then
    abis="$(adb -s "$SERIAL" shell getprop ro.product.cpu.abilist | tr -d '\r')"
    case ",$abis," in
        *,arm64-v8a,*) ;;
        *) echo "install-android: Device $SERIAL does not support the ARM64 APK ($abis)" >&2; exit 1 ;;
    esac
fi

if [ "$APK" = "--select" ]; then
    printf '%s\n' "$SERIAL"
    exit 0
fi

if [ -n "$PACKAGE" ] && ! [[ "$PACKAGE" =~ ^[[:alpha:]][a-zA-Z0-9_]*(\.[a-zA-Z][a-zA-Z0-9_]*)+$ ]]; then
    echo "install-android: Invalid package ID: $PACKAGE" >&2
    exit 1
fi

echo "Installing $APK on $SERIAL…"
if [ -z "$PACKAGE" ]; then
    adb -s "$SERIAL" install -r "$APK"
    echo "Installed. To launch a Kairux app: adb -s $SERIAL shell am start -W -n <package>/org.kairux.host.ImeActivity"
    exit 0
fi

# Reuse the installed application when its compiled content is
# unchanged (M06.4.1): compare the dex + native library hashes
# of the APK about to install against the installed base.apk.
# Zip metadata alone would differ on every repackaging, so the
# fingerprint intentionally covers only compiled content. Any
# failure to fingerprint falls back to a normal -r update,
# which preserves app data and signing identity.
apk_fingerprint() {
    command -v unzip >/dev/null 2>&1 || return 1
    local fp
    fp="$({ unzip -p "$1" classes.dex 2>/dev/null; unzip -p "$1" "lib/arm64-v8a/libkairux_android_host.so" 2>/dev/null; } | sha256sum | cut -d' ' -f1)"
    [ -n "$fp" ] || return 1
    printf '%s\n' "$fp"
}

installed_fingerprint() {
    local remote_path tmpdir fp
    remote_path="$(adb -s "$SERIAL" shell pm path "$PACKAGE" 2>/dev/null | head -n 1 | tr -d '\r' | sed 's/^package://')"
    [ -n "$remote_path" ] || return 1
    tmpdir="$(mktemp -d)"
    if adb -s "$SERIAL" pull "$remote_path" "$tmpdir/base.apk" >/dev/null 2>&1; then
        fp="$(apk_fingerprint "$tmpdir/base.apk" || true)"
    fi
    rm -rf "$tmpdir"
    [ -n "${fp:-}" ] || return 1
    printf '%s\n' "$fp"
}

LOCAL_FP="$(apk_fingerprint "$APK" || true)"
INSTALLED_FP="$(installed_fingerprint || true)"
if [ -n "$LOCAL_FP" ] && [ "$LOCAL_FP" = "$INSTALLED_FP" ]; then
    echo "Installed APK content is unchanged; reusing $PACKAGE on $SERIAL"
else
    adb -s "$SERIAL" install --no-incremental -r "$APK"
fi
echo "Launching $PACKAGE on $SERIAL…"
launch="$(adb -s "$SERIAL" shell am start -W -n "$PACKAGE/org.kairux.host.ImeActivity" 2>&1)" || {
    printf '%s\n' "$launch" >&2
    exit 1
}
printf '%s\n' "$launch"
grep -q '^Status: ok' <<< "$launch" || { echo "install-android: Could not launch $PACKAGE" >&2; exit 1; }
