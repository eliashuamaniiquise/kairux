# Android — compilación, empaquetado y host gráfico

Esta carpeta contiene dos piezas:

- **`host/`**: el host gráfico Android de Kairux (cdylib
  `kairux_android_host`), ya funcional: `NativeActivity`
  (vía la actividad Java `org.kairux.host.ImeActivity`, que añade
  el puente IME) con callbacks reales, ventana `ANativeWindow`,
  entrada táctil primaria, ciclo de vida y cuadros por
  `Choreographer`. Por defecto empaqueta la Widget Gallery; el
  modo `project` empaqueta el `app.rs` de un proyecto (ver
  «Compilación y empaquetado» y «Host gráfico» más abajo).
- **`probe/`**: biblioteca de diagnóstico histórica
  (`kairux_android_probe`) que no crea ventana ni presenta
  píxeles; solo ejercita la compilación cruzada y el contrato
  `NativeActivity` mínimo. Se conserva como referencia del
  pipeline de empaquetado.

La validación es siempre sobre el **teléfono físico** (nunca
emuladores; ver la política en `AGENTS.md`): compilar y firmar
el APK no afirma soporte hasta renderizar e interactuar en el
dispositivo real.

## Requisitos (verificados en el equipo de desarrollo)

| Herramienta | Estado verificado |
|---|---|
| Rust (`aarch64-linux-android` instalado) | ✅ `rustup target list --installed` |
| Android SDK | ✅ `~/Android/Sdk` (build-tools 36.0.0, plataformas 35/36) |
| Android NDK | ✅ `28.2.13676358` (clang API 33, llvm-readelf/nm/strip) |
| `adb` | ✅ 1.0.41 del sistema |
| `zip` | ✅ en PATH |
| JDK (`java`/`javac`/`keytool`) | ✅ JBR 25.0.4 de Android Studio (Toolbox), detectado por `build.sh` sin instalar nada |

El JBR se resuelve por proceso (`JAVA_HOME`/PATH solo en el
script): `~/.local/share/JetBrains/Toolbox/apps/android-studio/jbr`.

Device de pruebas: **2201116PG** (Android 13, API 33, ARM64-v8a,
1080×2400, 440 dpi = 2.75×), serial `e552b01b422a`, autorizado por USB.

## Resolución de rutas (sin depender de una máquina concreta)

Orden aplicado por `build.sh`/`install.sh`:

1. Variables: `ANDROID_HOME`, después `ANDROID_SDK_ROOT`; NDK:
   `ANDROID_NDK_HOME`, después el último `ndk/*` del SDK.
2. Defaults del equipo documentados arriba (detectar ≠ asumir:
   se valida que cada ruta/herramienta existe y se falla con un
   mensaje claro si no).
3. Versiones por variable: `KAIRUX_ANDROID_BUILD_TOOLS`,
   `KAIRUX_ANDROID_API` (linker, def. 33), `KAIRUX_ANDROID_MIN_SDK`
   / `KAIRUX_ANDROID_TARGET_SDK` (def. 33), `KAIRUX_ANDROID_COMPILE_SDK`
   (`android.jar`, def. 35).

Niveles distintos a propósito: API del linker (clang por nivel),
`minSdk/targetSdk` del manifiesto (33 = API del dispositivo) y
plataforma de recursos (35, la instalada para compilar recursos).
Si el dispositivo destino cambia, se ajustan por entorno sin
tocar los scripts.

## Compilación y empaquetado

```bash
rustup target add aarch64-linux-android   # solo si falta; no se auto-instala
platforms/android/build.sh
```

El script (sin tocar configuración global de Cargo):

1. Exporta **solo en su proceso**
   `CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER=<NDK>/…/aarch64-linux-android33-clang`.
2. Compila el diagnóstico (`probe/`, cdylib Rust que depende del
   crate `kairux` por ruta) con `cargo build --release --target aarch64-linux-android`.
3. Valida el ELF: `Machine: AArch64`, símbolo definido
   `ANativeActivity_onCreate`, y lista `NEEDED` (solo
   `libdl/libm/libc`), vía `llvm-readelf`/`llvm-nm` del NDK.
4. `aapt2 link` con `AndroidManifest.xml` + `android.jar` de la
   plataforma de compilación, añade `lib/arm64-v8a/*.so` sin
   comprimir (`zip -0`) y aplica `zipalign -P 16 -f -v 4` verificándolo con `-P 16 -c -v 4` (alineación de página de 16 KiB para la `.so`; distinta de la alineación de segmentos `LOAD` del ELF, que ya sale a `0x4000`).
5. Firma **solo si** hay JDK, `apksigner` y clave (abajo). Artefactos en
   `target/android/`: `kairux-android-probe-unsigned.apk`,
   `kairux-android-probe-aligned.apk` y, si firma,
   `kairux-android-probe.apk`.

Códigos de salida: `0` firmado y verificado; `3` APK alineado listo
pero firma imposible (sin JDK, o sin contraseña utilizable para una
clave ya existente); `1` error de compilación/empaquetado. En el equipo
actual firma con el JBR de Android Studio y la clave de desarrollo local.

Modos del CLI:

- `kairux run android` (**desarrollo / hot reload**): `build.sh run`
  compila en perfil **debug** (incremental, `cargo build` sin
  `--release`, en `target/android/cargo-project-debug`), enlaza con
  `aapt2 --debug-mode` (APK *debuggable*, `app-debug.apk`), firma,
  instala con `adb install -r` y abre la app; después el CLI vigila
  las fuentes y, al guardar un cambio recargable en `app.rs`, lo
  parchea en el proceso activo sin recompilar ni reinstalar
  (Ctrl+C para salir; `--once` = una sola pasada sin vigilar).
- `kairux build android` (**release**): `build.sh project` compila con
  `cargo build --release`, enlaza sin `--debug-mode` y deja el empaquetado
  firmado en `target/android/app.apk` sin instalarlo.

### Firma de desarrollo

- Clave **fuera del repo** por defecto:
  `~/.config/kairux/android-dev.keystore` (alias `kairux-dev`),
  sobreescribible con `KAIRUX_ANDROID_KEYSTORE` /
  `KAIRUX_ANDROID_KEY_ALIAS`.
- La contraseña se resuelve sin fricción, en este orden:
  1. `KAIRUX_ANDROID_KEYSTORE_PASSWORD` en el entorno, si está definida.
  2. El fichero de desarrollo
     `~/.config/kairux/android-dev.password` (sobreescribible con
     `KAIRUX_ANDROID_KEYSTORE_PASSWORD_FILE`), cargado al entorno **solo
     dentro del proceso** de `build.sh`.
  3. Si no hay clave ni contraseña, `build.sh` **genera ambas
     automáticamente**: contraseña aleatoria guardada solo en ese
     fichero (permisos 600) y clave RSA 2048/10000 días
     (`CN=Kairux Dev`) vía `keytool`. La contraseña nunca se imprime
     ni se escribe en el repositorio (`*.keystore`/`*.jks` están en
     `.gitignore` por si alguien la genera dentro).
- Si la clave existe pero no hay contraseña utilizable (ni entorno ni
  fichero), la firma sí se bloquea con `exit 3` y un mensaje accionable
  (definir la variable, restaurar el fichero o borrar la clave para que
  se genere una nueva). Sin JDK no se puede ni generar ni firmar:
  `apksigner` existe en build-tools pero es un lanzador Java
  (`java: not found`).
- Verificación: `apksigner verify --verbose --print-certs` +
  `zipalign -P 16 -c -v 4` (ambos en el pipeline cuando firma).

Esto es una clave de desarrollo para pruebas físicas, **no** una
clave de publicación.

### Página de 16 KiB (dos alineaciones distintas)

- **ZIP**: `zipalign -p` pagina las entradas `.so` del APK
  (con `extractNativeLibs=false` el sistema mapea la biblioteca
  desde el APK; la alineación la verifica `zipalign -c -p 4`).
- **ELF**: los segmentos `LOAD` de la biblioteca generada ya
  salen con `p_align 0x4000` (16 KiB) con el NDK 28/rustc actuales
  (comprobado con `llvm-readelf -lW`), lo que la hace compatible
  con dispositivos de páginas de 16 KiB. Si un cambio de toolchain
  bajara esa alineación, habría que fijar
  `-C link-arg=-Wl,-z,max-page-size=16384` para el target.

## Host gráfico (Fase 7.6.3)

`host/` es una segunda `cdylib` reutilizable (`install` genérica
sobre `Application`) con la demo gráfica: callbacks de
NativeActivity (resume/pause/destroy/foco/ventana/entrada/
configuración/low-memory), `ANativeWindow` con presentación
RGBA8888 (conversión RGB24→RGBA respetando stride), entrada
táctil primaria vía `AInputQueue`+`ALooper` y cuadros vía
`Choreographer` en el hilo principal de la actividad. La
actividad que declara el manifiesto no es `NativeActivity` a
secas, sino `org.kairux.host.ImeActivity` (Java, en
`host/java/org/kairux/host/`): extiende `NativeActivity` y
añade la `View`/`InputConnection` del IME, cuyo `classes.dex`
genera el propio `build.sh` con `javac`+`d8` en los modos que
no son `probe`. Por defecto, el host instancia la Widget
Gallery (`kairux::gallery::GalleryApp`, la misma que corre en
escritorio); el `build.rs` del host selecciona la aplicación y,
para un proyecto, el pipeline apunta `KAIRUX_ANDROID_APP_RS`
al `app.rs` de la app. Se empaqueta con el mismo pipeline en
modo host:

```bash
platforms/android/build.sh host   # target/android/kairux-android-host.apk (firmado, si hay JDK)
platforms/android/install.sh target/android/kairux-android-host.apk e552b01b422a
```

`platforms/android/build.sh counter` reutiliza el host y empaqueta
el `app.rs` del contador del repo hermano `kairux-ejemplos`
(`../kairux-ejemplos/proyecto-ejemplo/lib/src/app.rs`) como
`org.kairux.counter` en `target/android/kairux-android-counter.apk`.

Desde la raíz de una app nueva, usa `build.sh project`. El modo
`project` también acepta una ruta explícita. Toma `lib/src/app.rs`,
enlaza el manifiesto de `android/AndroidManifest.xml` con los recursos
de `android/res` y escribe `target/android/app.apk` en esa raíz.
El punto de entrada Android se construye con el crate del host y
la dependencia interna de Kairux. El `Cargo.toml` de la app puede
seguir apuntando al ejecutable de escritorio.

Desde esa raíz, `kairux run android` selecciona un teléfono físico
autorizado, compila en debug, instala y abre el paquete del APK, y
vigila las fuentes sin reinstalar (hot reload en el proceso activo:
al guardar un cambio recargable en `app.rs` —cuerpo del `Scaffold`,
regiones `live_region`/`live_view!`, ficheros `.kui` o un literal
`theme.text("…")`— lo parchea en vivo conservando el estado de la
app; otros cambios exigen reiniciar el comando). Si hay varios teléfonos, pasa
`--serial SERIAL` o define `ANDROID_SERIAL`; `--once` ejecuta una sola
pasada sin vigilar. `kairux build android` deja el release firmado en
`target/android/app.apk` sin tocar el teléfono. El SDK de Android
puede pedir confirmación en el teléfono al instalar un paquete nuevo.

El CLI distingue plataforma en `build`/`run <plataforma>`
(`android`, `linux`, `ios`, `windows`, `macos`/`mac`): las de
escritorio compilan y ejecutan el binario nativo del host actual (sin
compilación cruzada todavía; en otro host el error es explícito), y
`ios` se reconoce pero su host está pendiente.

Estado verificado en el equipo: compila para ARM64, APK firmado
(esquema v3) e instalado en el teléfono físico, con render,
interacción, animación y suspensión/reanudación comprobados.

Estabilización (Fase 7.7):

- **Áreas seguras**: `onContentRectChanged` (`ARect`) recortado a
  la ventana; el `Frame` se dimensiona al rectángulo de contenido
  y se presenta desplazado a su origen físico (resto rellenado
  con el fondo). Sin rectángulo notificado se usa la ventana
  completa. Los toques fuera del contenido no producen eventos.
- **Scroll táctil vertical**: máquina `Idle/PRESSED/Dragging`
  con umbral de 14 px lógicos; al cruzarlo se cancela la
  pulsación (nunca hay click) y se emiten `Scroll` anclados al
  punto de inicio del gesto, con residuo subpíxel conservado.
- **Cuadros**: el host solicita un callback de `Choreographer`
  mientras `Runtime::frame_wait` indica trabajo pendiente. El motor
  mantiene los offsets, la interpolación y el render. Cuando el teclado
  reduce el área de un editor enfocado, el motor anima su scroll y
  recupera el offset anterior cuando vuelve el área completa.
- **Rendimiento (opt-in)**: `adb shell setprop debug.kairux.perf 1`
  antes de lanzar activa contadores de presentación/render/ticks
  (medias y percentiles, resumen por log cada 60 presentaciones).
  Restaurar con `setprop debug.kairux.perf 0`. Desactivado por
  defecto y sin coste por frame.
- **Rotación**: el manifiesto declara
  `configChanges="orientation|screenSize|density|keyboardHidden"`
  para absorber cambios sin recrear la actividad; su validación
  física requiere girar el teléfono (pendiente, ver abajo).

## Instalación física

```bash
platforms/android/install.sh                # detecta el único físico autorizado
platforms/android/install.sh <apk> <serial> # explícito
```

Rechaza emuladores (serial `emulator-*` o `ro.kernel.qemu=1`),
exige exactamente un dispositivo físico si no se pasa serial, y
solo hace `adb install -r` (conserva datos; si la firma difiere de
una versión previa, ADB falla y la decisión de desinstalar es del
desarrollador — el script nunca desinstala). Sin APK firmado el
script se niega antes de tocar el dispositivo; con el APK
alineado sin firmar, ADB lo rechaza con
`INSTALL_PARSE_FAILED_NO_CERTIFICATES` (esto último verificado).

Lanzamiento manual del probe (si su APK está firmado):
`adb -s <serial> shell am start -n org.kairux.probe/android.app.NativeActivity`.
El host de una app se lanza con su propio paquete:
`adb -s <serial> shell am start -W -n <paquete>/org.kairux.host.ImeActivity`
(o, en desarrollo, directamente con `kairux run android`).

## Contrato NativeActivity (contrastado con los headers del NDK 28)

Fuente: `…/ndk/28.2.13676358/…/sysroot/usr/include/android/native_activity.h`.

- Entrada: `void ANativeActivity_onCreate(ANativeActivity*, void* savedState, size_t)`,
  localizada por el sistema como símbolo exportado de la
  biblioteca `android.app.lib_name`. Los `savedState` deben
  copiarse antes de retornar si se quieren conservar.
- `ANativeActivity.callbacks` lo asigna el framework: **no** se
  sustituye el puntero; el host futuro escribirá los campos de
  su tabla (onStart/onResume/onPause/onStop/onDestroy,
  onNativeWindowCreated/Destroyed, onInputQueueCreated/Destroyed,
  onConfigurationChanged, onLowMemory, onContentRectChanged…).
- Hilos: los callbacks llegan en el hilo principal de la
  actividad; el bucle de entrada futuro atenderá `AInputQueue`
  desde ese hilo (patrón `ALooper` de `android/looper.h`).
- El diagnóstico (`probe/`) no instala callbacks, no retiene
  estado global y crea/destruye su `Frame` dentro de cada
  `onCreate` envuelto en `catch_unwind` (sin unwinding de Rust a
  través de la frontera FFI). Los parámetros se declaran opacos
  (`*mut c_void`) sin copiar definiciones de estructuras. El
  host real (`host/`) sí instala los callbacks de su tabla y
  retiene su `HostState` durante la vida de la actividad, con la
  misma protección `catch_unwind` en la frontera FFI.

## Pruebas en el teléfono físico

```bash
export CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER="$HOME/Android/Sdk/ndk/28.2.13676358/toolchains/llvm/prebuilt/linux-x86_64/bin/aarch64-linux-android33-clang"
cargo test --target aarch64-linux-android --no-run
rustc --edition=2024 --target aarch64-linux-android \
    -C linker="$CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER" \
    --test tests/typography/main.rs -o target/typography_tests_android

SERIAL=e552b01b422a
adb -s "$SERIAL" shell mkdir -p /data/local/tmp/kairux-tests
# push de cada ejecutable generado y ejecución directa, p. ej.:
adb -s "$SERIAL" push <ejecutable> /data/local/tmp/kairux-tests/<nombre>
adb -s "$SERIAL" shell /data/local/tmp/kairux-tests/<nombre>
adb -s "$SERIAL" shell rm -rf /data/local/tmp/kairux-tests   # solo lo creado aquí
```

Son pruebas autónomas en memoria (mismo motor, sin ventana): su
éxito no afirma soporte gráfico Android.

## Solución de problemas

- **«sin JDK» / firma bloqueada (exit 3)**: instala un JDK 17+
  manualmente y verifica `java -version`/`keytool`. La contraseña de
  desarrollo ya no hay que exportarla a mano en el uso normal:
  `build.sh` la carga de `~/.config/kairux/android-dev.password` y, si
  no hay clave, genera clave+contraseña automáticamente. Solo necesitas
  `KAIRUX_ANDROID_KEYSTORE_PASSWORD` si quieres usar otra clave (o para
  recuperar una clave existente cuyo fichero de contraseña se perdió).
- **`INSTALL_PARSE_FAILED_NO_CERTIFICATES`**: el APK no está
  firmado (no instales el `*-aligned.apk`).
- **Firma incompatible al reinstalar**: ADB la rechaza; desinstalar
  la versión previa es decisión manual del desarrollador (el
  script nunca lo hace).
- **Falta el target Rust**: `rustup target add aarch64-linux-android`.
- **Falta el linker del nivel de API**: usa un `KAIRUX_ANDROID_API`
  con clang presente en el NDK (p. ej. 33) y comprueba la ruta
  antes de culpar a la configuración de Cargo.
- **Variables `ANDROID_*` vacías**: `build.sh` detecta
  `~/Android/Sdk` por defecto; expórtalas si tu SDK vive en otro sitio.

## Limitaciones actuales y pasos pendientes (Native Host)

1. **Rotación física sin validar**: los caminos de
   resize/rectángulo/densidad existen y están ejercitados al
   arrancar, pero girar el teléfono (vertical↔horizontal) exige
   acción física del desarrollador; no se cambian ajustes
   globales del dispositivo para simularla.
2. **Insets parciales**: `NativeActivity` solo expone el
   rectángulo de contenido (`onContentRectChanged`); no hay API
   oficial aquí para insets por separado (barras/recortes/gestos):
   no se simulan valores fijos.
3. **Entrada**: se sigue un único puntero primario (sin
   multitouch) con scroll vertical por arrastre y captura para
   controles como `Slider`; sin fling/inercia ni háptica. El
   teclado/IME **sí** está implementado: el glue Java
   (`ImeConnection`/`ImeBridge`) alimenta commit, composición,
   selección y borrado circundante del `TextField` enfocado.
4. Sin Gradle a propósito: el pipeline directo (cargo + aapt2 +
   zipalign + apksigner, más `javac`+`d8` para el glue Java del
   IME del host) basta por ahora; si el host crece (recursos,
   permisos, más JNI/Kotlin), se reevalúa.
