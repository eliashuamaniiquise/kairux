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

command -v adb >/dev/null 2>&1 || { echo "install-android: falta adb en PATH" >&2; exit 1; }
[ "$APK" = "--select" ] || [ -f "$APK" ] || {
    echo "install-android: no existe '$APK' (ejecuta antes platforms/android/build.sh)" >&2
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
            echo "install-android: '$SERIAL' no es un dispositivo físico autorizado detectado" >&2
            adb devices -l >&2
            exit 1
            ;;
    esac
else
    # shellcheck disable=SC2086 -- las palabras son seriales individuales
    set -- $candidates
    if [ "$#" -ne 1 ]; then
        if [ "$#" -eq 0 ]; then
            echo "install-android: no hay un teléfono físico conectado y autorizado" >&2
        else
            echo "install-android: hay varios dispositivos físicos; elige uno por su serial" >&2
        fi
        printf '%s\n' "$devices" >&2
        exit 1
    fi
    SERIAL="$1"
fi

[ "$(adb -s "$SERIAL" get-state)" = "device" ] \
    || { echo "install-android: el dispositivo $SERIAL no está en estado 'device'" >&2; exit 1; }

if [ "$APK" = "--select" ] || [ -n "$PACKAGE" ]; then
    abis="$(adb -s "$SERIAL" shell getprop ro.product.cpu.abilist | tr -d '\r')"
    case ",$abis," in
        *,arm64-v8a,*) ;;
        *) echo "install-android: el teléfono $SERIAL no admite el APK ARM64 ($abis)" >&2; exit 1 ;;
    esac
fi

if [ "$APK" = "--select" ]; then
    printf '%s\n' "$SERIAL"
    exit 0
fi

if [ -n "$PACKAGE" ] && ! [[ "$PACKAGE" =~ ^[[:alpha:]][a-zA-Z0-9_]*(\.[a-zA-Z][a-zA-Z0-9_]*)+$ ]]; then
    echo "install-android: identificador de paquete inválido: $PACKAGE" >&2
    exit 1
fi

echo "Instalando $APK en $SERIAL ..."
if [ -z "$PACKAGE" ]; then
    adb -s "$SERIAL" install -r "$APK"
    echo "Instalado. Para abrir una app Kairux: adb -s $SERIAL shell am start -W -n <paquete>/org.kairux.host.ImeActivity"
    exit 0
fi

adb -s "$SERIAL" install --no-incremental -r "$APK"
echo "Abriendo $PACKAGE en $SERIAL ..."
launch="$(adb -s "$SERIAL" shell am start -W -n "$PACKAGE/org.kairux.host.ImeActivity" 2>&1)" || {
    printf '%s\n' "$launch" >&2
    exit 1
}
printf '%s\n' "$launch"
grep -q '^Status: ok' <<< "$launch" || { echo "install-android: no se pudo abrir $PACKAGE" >&2; exit 1; }
