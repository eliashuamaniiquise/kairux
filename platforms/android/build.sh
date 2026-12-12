#!/usr/bin/env bash
# Compila la biblioteca nativa de diagnóstico, genera el APK base
# con aapt2, lo alinea y lo firma solo si hay JDK + clave de desarrollo.
#
# Variables de entorno (todas opcionales):
#   ANDROID_HOME / ANDROID_SDK_ROOT   SDK (defecto: ~/Android/Sdk)
#   ANDROID_NDK_HOME                  NDK (defecto: último en $SDK/ndk)
#   KAIRUX_ANDROID_API                API del linker del NDK (defecto 33)
#   KAIRUX_ANDROID_MIN_SDK            minSdk del manifiesto (defecto 33)
#   KAIRUX_ANDROID_TARGET_SDK         targetSdk (defecto 33)
#   KAIRUX_ANDROID_COMPILE_SDK        android.jar de recursos (defecto 35)
#   KAIRUX_ANDROID_BUILD_TOOLS        versión de build-tools (defecto: última)
#   KAIRUX_ANDROID_KEYSTORE           ruta de la clave (fuera del repo)
#   KAIRUX_ANDROID_KEY_ALIAS          alias (defecto kairux-dev)
#   KAIRUX_ANDROID_KEYSTORE_PASSWORD  contraseña de desarrollo por entorno;
#                                     si falta, se carga desde el fichero de
#                                     desarrollo (defecto
#                                     ~/.config/kairux/android-dev.password) y,
#                                     si tampoco existe clave, se genera la
#                                     pareja clave+contraseña automáticamente
#                                     fuera del repo. Nunca se imprime.
#   KAIRUX_ANDROID_KEYSTORE_PASSWORD_FILE  ruta del fichero de contraseña
#
# Uso: build.sh project [raíz] | build.sh run [serial] | build.sh probe|host|counter
#   project: perfil release, APK firmado sin instalar (app.apk).
#   run:     perfil debug (APK debuggable, incremental) para desarrollo;
#            firma, instala y abre en el teléfono (app-debug.apk).
# Códigos de salida: 0 = APK firmado verificado; 3 = APK alineado sin
# firmar (solo si la firma es imposible: sin JDK o sin contraseña para una
# clave existente); 1 = error de compilación/empaquetado.
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "$SCRIPT_DIR/../.." && pwd)"
OUT_DIR="$REPO_ROOT/target/android"
MODE="${1:-probe}"
PROJECT_ROOT=""
unset KAIRUX_ANDROID_APP_RS

die() {
    printf 'build-android: ERROR: %s\n' "$*" >&2
    exit 1
}

case "$MODE" in
    probe)
        CRATE_DIR="$SCRIPT_DIR/probe"
        MANIFEST_PATH="$SCRIPT_DIR/AndroidManifest.xml"
        SO_NAME="libkairux_android_probe.so"
        PREFIX="kairux-android-probe"
        ;;
    host)
        CRATE_DIR="$SCRIPT_DIR/host"
        MANIFEST_PATH="$SCRIPT_DIR/host/AndroidManifest.xml"
        SO_NAME="libkairux_android_host.so"
        PREFIX="kairux-android-host"
        ;;
    project|run|counter)
        CRATE_DIR="$SCRIPT_DIR/host"
        SO_NAME="libkairux_android_host.so"
        if [ "$MODE" = "counter" ]; then
            # El contador vive en el repo hermano kairux-ejemplos.
            PROJECT_ROOT="$REPO_ROOT/../kairux-ejemplos/proyecto-ejemplo"
            [ -d "$PROJECT_ROOT" ] || die "falta el repo hermano kairux-ejemplos junto a kairux (se espera en $PROJECT_ROOT): clónalo junto a este checkout o usa 'build.sh project <ruta>'"
            PREFIX="kairux-android-counter"
        else
            PROJECT_PATH="."
            if [ "$MODE" = "project" ]; then
                PROJECT_PATH="${2:-.}"
            fi
            PROJECT_ROOT="$(cd -- "$PROJECT_PATH" && pwd -P)" || die "no se encuentra la raíz del proyecto"
            OUT_DIR="$PROJECT_ROOT/target/android"
            PREFIX="app"
        fi
        MANIFEST_PATH="$PROJECT_ROOT/android/AndroidManifest.xml"
        export KAIRUX_ANDROID_APP_RS="$PROJECT_ROOT/lib/src/app.rs"
        [ -f "$KAIRUX_ANDROID_APP_RS" ] || die "falta $KAIRUX_ANDROID_APP_RS"
        [ -f "$MANIFEST_PATH" ] || die "falta $MANIFEST_PATH"
        ;;
    *) die "uso: build.sh project [raíz] | build.sh run [serial] | build.sh probe|host|counter" ;;
esac

if [ "$MODE" = "run" ]; then
    DEVICE_SERIAL="$(bash "$SCRIPT_DIR/install.sh" --select "${2:-}")"
fi

# Perfil de compilación: run = desarrollo (debug, incremental y rápido para
# el ciclo hot-reload del CLI); project/build y el resto = release.
if [ "$MODE" = "run" ]; then
    CARGO_PROFILE="debug"
    PROFILE_DIR="debug"
    PREFIX="app-debug"
else
    CARGO_PROFILE="release"
    PROFILE_DIR="release"
fi

mkdir -p "$OUT_DIR"
BUILD_DIR="$(mktemp -d "$OUT_DIR/.build.XXXXXX")"
trap 'rm -rf -- "$BUILD_DIR"' EXIT
CARGO_OUTPUT="$OUT_DIR/cargo-$MODE"
if [ "$MODE" = "run" ]; then
    CARGO_OUTPUT="$OUT_DIR/cargo-project-debug"
fi
warn() {
    printf 'build-android: AVISO: %s\n' "$*" >&2
}

require_cmd() {
    command -v "$1" >/dev/null 2>&1 || die "falta la herramienta '$1' en PATH"
}

# --- Resolución de SDK / NDK / versiones -----------------------------------
SDK_DIR="${ANDROID_HOME:-${ANDROID_SDK_ROOT:-$HOME/Android/Sdk}}"
[ -d "$SDK_DIR" ] || die "no existe el SDK en '$SDK_DIR' (define ANDROID_HOME o ANDROID_SDK_ROOT)"

BUILD_TOOLS_VERSION="${KAIRUX_ANDROID_BUILD_TOOLS:-}"
if [ -z "$BUILD_TOOLS_VERSION" ]; then
    BUILD_TOOLS_VERSION="$(ls -1 "$SDK_DIR/build-tools" 2>/dev/null | sort -V | tail -n 1)"
fi
[ -n "$BUILD_TOOLS_VERSION" ] || die "sin build-tools en $SDK_DIR/build-tools"
BUILD_TOOLS_DIR="$SDK_DIR/build-tools/$BUILD_TOOLS_VERSION"
AAPT2="$BUILD_TOOLS_DIR/aapt2"
ZIPALIGN="$BUILD_TOOLS_DIR/zipalign"
APKSIGNER="$BUILD_TOOLS_DIR/apksigner"
for tool in "$AAPT2" "$ZIPALIGN"; do
    [ -x "$tool" ] || die "falta $tool"
done

API_LEVEL="${KAIRUX_ANDROID_API:-33}"
MIN_SDK="${KAIRUX_ANDROID_MIN_SDK:-33}"
TARGET_SDK="${KAIRUX_ANDROID_TARGET_SDK:-33}"
COMPILE_SDK="${KAIRUX_ANDROID_COMPILE_SDK:-35}"
ANDROID_JAR="$SDK_DIR/platforms/android-$COMPILE_SDK/android.jar"
[ -f "$ANDROID_JAR" ] || die "falta $ANDROID_JAR (instala la plataforma $COMPILE_SDK con sdkmanager)"

NDK_DIR="${ANDROID_NDK_HOME:-}"
if [ -z "$NDK_DIR" ]; then
    NDK_DIR="$(ls -d "$SDK_DIR"/ndk/*/ 2>/dev/null | sort -V | tail -n 1)"
fi
[ -n "$NDK_DIR" ] && [ -d "$NDK_DIR" ] || die "sin NDK en $SDK_DIR/ndk (define ANDROID_NDK_HOME)"
NDK_DIR="${NDK_DIR%/}"
LLVM_BIN="$NDK_DIR/toolchains/llvm/prebuilt/linux-x86_64/bin"
LINKER="$LLVM_BIN/aarch64-linux-android${API_LEVEL}-clang"
[ -x "$LINKER" ] || die "falta el linker del NDK: $LINKER"

require_cmd cargo
require_cmd rustc
require_cmd zip
if command -v rustup >/dev/null 2>&1; then
    rustup target list --installed | grep -qx 'aarch64-linux-android' \
        || die "falta el target Rust aarch64-linux-android (rustup target add aarch64-linux-android)"
fi

printf 'SDK:   %s (build-tools %s)\n' "$SDK_DIR" "$BUILD_TOOLS_VERSION"
printf 'NDK:   %s\n' "$NDK_DIR"
printf 'APIs:  min=%s target=%s compile=%s linker=%s\n' "$MIN_SDK" "$TARGET_SDK" "$COMPILE_SDK" "$API_LEVEL"
printf 'Perfil: %s (modo %s)\n' "$CARGO_PROFILE" "$MODE"

# --- Biblioteca nativa ARM64 (linker solo para este proceso) ----------------
export CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER="$LINKER"
if [ "$CARGO_PROFILE" = "release" ]; then
    cargo build --release \
        --manifest-path "$CRATE_DIR/Cargo.toml" \
        --target-dir "$CARGO_OUTPUT" \
        --target aarch64-linux-android
else
    cargo build \
        --manifest-path "$CRATE_DIR/Cargo.toml" \
        --target-dir "$CARGO_OUTPUT" \
        --target aarch64-linux-android
fi

SO_PATH="$CARGO_OUTPUT/aarch64-linux-android/$PROFILE_DIR/$SO_NAME"
[ -f "$SO_PATH" ] || die "no se generó $SO_PATH"

# Validación ELF/símbolo/depenencias con binutils del propio NDK si existen.
validate_with() {
    local readelf="$1" nm="$2"
    "$readelf" -h "$SO_PATH" | grep -q 'Machine:.*AArch64' \
        || die "la biblioteca no es ELF ARM64"
    "$nm" -D --defined-only "$SO_PATH" | grep -q ' T ANativeActivity_onCreate' \
        || die "la biblioteca no exporta ANativeActivity_onCreate"
    printf 'ELF ARM64 y símbolo ANativeActivity_onCreate: OK\n'
    printf 'NEEDED:\n'
    "$readelf" -d "$SO_PATH" | grep NEEDED || true
}
if [ -x "$LLVM_BIN/llvm-readelf" ] && [ -x "$LLVM_BIN/llvm-nm" ]; then
    validate_with "$LLVM_BIN/llvm-readelf" "$LLVM_BIN/llvm-nm"
elif command -v readelf >/dev/null 2>&1 && command -v nm >/dev/null 2>&1; then
    validate_with readelf nm
else
    warn "sin llvm-readelf/nm ni readelf/nm del anfitrión: validación ELF omitida"
fi

# --- APK base + alineación ---------------------------------------------------
STAGE_DIR="$BUILD_DIR/stage"
mkdir -p "$STAGE_DIR/lib/arm64-v8a"
cp "$SO_PATH" "$STAGE_DIR/lib/arm64-v8a/$SO_NAME"

UNSIGNED_APK="$BUILD_DIR/unsigned.apk"
ALIGNED_APK="$OUT_DIR/$PREFIX-aligned.apk"
RESOURCES=()
if [ -n "$PROJECT_ROOT" ] && [ -d "$PROJECT_ROOT/android/res" ]; then
    "$AAPT2" compile --dir "$PROJECT_ROOT/android/res" -o "$BUILD_DIR/resources.zip" \
        || die "aapt2 no pudo compilar android/res"
    RESOURCES=(-R "$BUILD_DIR/resources.zip")
fi
AAPT2_DEBUG=()
if [ "$MODE" = "run" ]; then
    # run es desarrollo: APK debuggable (como el modo debug de Gradle).
    AAPT2_DEBUG=(--debug-mode)
fi
"$AAPT2" link -o "$UNSIGNED_APK" -I "$ANDROID_JAR" \
    --manifest "$MANIFEST_PATH" \
    --min-sdk-version "$MIN_SDK" \
    --target-sdk-version "$TARGET_SDK" "${RESOURCES[@]}" "${AAPT2_DEBUG[@]}" \
    || die "aapt2 link falló"
if [ "$MODE" = "project" ] || [ "$MODE" = "run" ]; then
    BADGING="$("$AAPT2" dump badging "$UNSIGNED_APK")" || die "no se pudo leer el manifiesto empaquetado"
    grep -q "^launchable-activity: name='org.kairux.host.ImeActivity'" <<< "$BADGING" \
        || die "declara org.kairux.host.ImeActivity como actividad de inicio en AndroidManifest.xml"
    grep -q "^application-icon-" <<< "$BADGING" \
        || die "declara android:icon con un recurso de android/res en AndroidManifest.xml"
fi
if [ "$MODE" = "run" ]; then
    PACKAGE="$(sed -nE "s/^package: name='([a-zA-Z0-9_.]+)'.*/\1/p" <<< "$BADGING")"
    [ -n "$PACKAGE" ] || die "no se pudo identificar el paquete del APK"
fi

# Las herramientas Java del SDK y la firma deben usar el mismo JDK.
for cand in "${JAVA_HOME:-}" \
    "$(command -v javac >/dev/null 2>&1 && dirname "$(dirname "$(readlink -f "$(command -v javac)")")")" \
    "$HOME/.local/share/JetBrains/Toolbox/apps/android-studio/jbr" \
    /opt/android-studio/jbr /usr/lib/jvm/*/ "$HOME/.sdkman/candidates/java/current"; do
    if [ -n "$cand" ] && [ -x "$cand/bin/java" ] && [ -x "$cand/bin/javac" ]; then
        export JAVA_HOME="$cand"
        export PATH="$cand/bin:$PATH"
        break
    fi
done

# --- DEX (solo host IME; probe sigue sin código Java) -----------------------
if [ "$MODE" != "probe" ]; then
    JAVA_SRC_DIR="$CRATE_DIR/java"
    JAVA_OUT_DIR="$BUILD_DIR/java-classes"
    D8="$BUILD_TOOLS_DIR/d8"
    [ -x "$D8" ] || die "falta d8 en $BUILD_TOOLS_DIR"
    JAVAC_BIN="${JAVA_HOME:-}/bin/javac"
    [ -x "$JAVAC_BIN" ] || die "falta javac (define JAVA_HOME o instala un JDK)"
    mkdir -p "$JAVA_OUT_DIR"
    mapfile -d '' -t JAVA_SOURCES < <(find "$JAVA_SRC_DIR" -name '*.java' -print0)
    "$JAVAC_BIN" --release 17 -classpath "$ANDROID_JAR" -d "$JAVA_OUT_DIR" "${JAVA_SOURCES[@]}" || die "javac falló"
    mapfile -d '' -t JAVA_CLASSES < <(find "$JAVA_OUT_DIR" -name '*.class' -print0)
    "$D8" --min-api "$MIN_SDK" --output "$STAGE_DIR" "${JAVA_CLASSES[@]}" || die "d8 falló"
    [ -f "$STAGE_DIR/classes.dex" ] || die "d8 no generó classes.dex"
    printf 'DEX:   classes.dex generado (%s)\n' "$JAVAC_BIN"
fi

# -0: la .so va sin comprimir; zipalign -P 16 pagina las entradas a 16 KiB en el ZIP.
( cd "$STAGE_DIR" && if [ -f classes.dex ]; then zip -q -r -0 "$UNSIGNED_APK" lib classes.dex; else zip -q -r -0 "$UNSIGNED_APK" lib; fi ) \
    || die "al añadir la biblioteca nativa al APK falló"
"$ZIPALIGN" -P 16 -f -v 4 "$UNSIGNED_APK" "$BUILD_DIR/aligned.apk" || die "zipalign falló"
"$ZIPALIGN" -P 16 -c -v 4 "$BUILD_DIR/aligned.apk" || die "zipalign -c no verificó la alineación"
ln -- "$BUILD_DIR/aligned.apk" "$BUILD_DIR/aligned-public.apk"
mv -f -- "$BUILD_DIR/aligned-public.apk" "$ALIGNED_APK"
printf 'APK sin firmar alineado: %s\n' "$ALIGNED_APK"

# --- Firma de desarrollo (solo con JDK + clave fuera del repo) -------------- 
signing_blocked() {
    warn "firma bloqueada: $1"
    warn "el APK alineado queda en $ALIGNED_APK (no instalable sin firmar)"
    exit 3
}

if command -v java >/dev/null 2>&1; then
    printf 'JDK:   %s (%s)\n' "$(command -v java)" "$(java -version 2>&1 | head -n 1)"
fi
command -v java >/dev/null 2>&1 || signing_blocked "no hay JDK (java ausente). Instálalo manualmente (JDK 17+) y reejecuta; la clave de desarrollo se gestiona sola"
[ -x "$APKSIGNER" ] || signing_blocked "falta apksigner en $BUILD_TOOLS_DIR"
KEYSTORE="${KAIRUX_ANDROID_KEYSTORE:-$HOME/.config/kairux/android-dev.keystore}"
KEY_ALIAS="${KAIRUX_ANDROID_KEY_ALIAS:-kairux-dev}"
DEV_PASSWORD_FILE="${KAIRUX_ANDROID_KEYSTORE_PASSWORD_FILE:-$HOME/.config/kairux/android-dev.password}"

# Contraseña de desarrollo sin fricción para el usuario: primero el entorno
# (KAIRUX_ANDROID_KEYSTORE_PASSWORD); si falta, se carga desde el fichero de
# desarrollo fuera del repo ($DEV_PASSWORD_FILE). Nunca se imprime el valor.
if [ -z "${KAIRUX_ANDROID_KEYSTORE_PASSWORD:-}" ] && [ -f "$DEV_PASSWORD_FILE" ]; then
    KAIRUX_ANDROID_KEYSTORE_PASSWORD="$(cat -- "$DEV_PASSWORD_FILE")"
    export KAIRUX_ANDROID_KEYSTORE_PASSWORD
    printf 'Firma:   contraseña de desarrollo cargada desde %s\n' "$DEV_PASSWORD_FILE"
fi

# Sin clave y sin contraseña utilizable: generar la pareja automáticamente
# (contraseña aleatoria solo en el fichero de desarrollo, permisos 600).
if [ ! -f "$KEYSTORE" ] && [ -z "${KAIRUX_ANDROID_KEYSTORE_PASSWORD:-}" ]; then
    mkdir -p "$(dirname -- "$DEV_PASSWORD_FILE")"
    generated_password="$(head -c 32 /dev/urandom | od -An -tx1 | tr -d ' \n')"
    (umask 077; printf '%s' "$generated_password" > "$DEV_PASSWORD_FILE")
    KAIRUX_ANDROID_KEYSTORE_PASSWORD="$generated_password"
    export KAIRUX_ANDROID_KEYSTORE_PASSWORD
    printf 'Firma:   clave de desarrollo nueva (contraseña en %s)\n' "$DEV_PASSWORD_FILE"
fi

if [ ! -f "$KEYSTORE" ]; then
    if command -v keytool >/dev/null 2>&1 && [ -n "${KAIRUX_ANDROID_KEYSTORE_PASSWORD:-}" ]; then
        mkdir -p "$(dirname "$KEYSTORE")"
        keytool -genkeypair -keystore "$KEYSTORE" -alias "$KEY_ALIAS" \
            -keyalg RSA -keysize 2048 -validity 10000 -dname "CN=Kairux Dev" \
            -storepass:env KAIRUX_ANDROID_KEYSTORE_PASSWORD \
            -keypass:env KAIRUX_ANDROID_KEYSTORE_PASSWORD \
            || die "keytool no pudo generar la clave de desarrollo"
    else
        signing_blocked "sin clave en $KEYSTORE y sin keytool para generarla (instala un JDK 17+)"
    fi
fi
[ -n "${KAIRUX_ANDROID_KEYSTORE_PASSWORD:-}" ] \
    || signing_blocked "no hay contraseña para la clave existente en $KEYSTORE: define KAIRUX_ANDROID_KEYSTORE_PASSWORD, restaura $DEV_PASSWORD_FILE o borra la clave para que se genere una nueva automáticamente"

SIGNED_APK="$OUT_DIR/$PREFIX.apk"
"$APKSIGNER" sign \
    --ks "$KEYSTORE" --ks-key-alias "$KEY_ALIAS" \
    --ks-pass "env:KAIRUX_ANDROID_KEYSTORE_PASSWORD" \
    --key-pass "env:KAIRUX_ANDROID_KEYSTORE_PASSWORD" \
    --out "$BUILD_DIR/signed.apk" "$BUILD_DIR/aligned.apk" \
    || die "apksigner sign falló"
"$APKSIGNER" verify --verbose --print-certs "$BUILD_DIR/signed.apk" || die "apksigner verify falló"
"$ZIPALIGN" -P 16 -c -v 4 "$BUILD_DIR/signed.apk" || die "el APK firmado perdió la alineación"
ln -- "$BUILD_DIR/signed.apk" "$BUILD_DIR/signed-public.apk"
mv -f -- "$BUILD_DIR/signed-public.apk" "$SIGNED_APK"
printf 'APK firmado verificado: %s\n' "$SIGNED_APK"

if [ "$MODE" = "run" ]; then
    bash "$SCRIPT_DIR/install.sh" "$BUILD_DIR/signed.apk" "$DEVICE_SERIAL" "$PACKAGE"
fi
