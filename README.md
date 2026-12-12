# K A I R U X

Framework de interfaces en Rust, con motor gráfico y tipográfico
propios. Sin dependencias de crates externos: la librería y el CLI
usan solo la biblioteca estándar de Rust y FFI manual contra las
API del sistema operativo (X11, AppKit, Win32, Android NDK/JNI).
No hay WebView ni motores de renderizado externos; todo se dibuja
con un rasterizador por CPU sobre un búfer RGB propio.

El árbol de vistas (`View`) y el búfer son independientes de la
salida: el mismo `Application` corre en ventana de escritorio, en
una imagen PPM (`--ppm`) y en el host Android. Kairux es un
prototipo activo: tiene CLI de proyectos, catálogo de widgets con
estado, foco y edición de texto con IME, y una batería de pruebas
automatizadas (`cargo test`). Sigue sin host iOS y con hosts de
escritorio de alcance desigual (ver [Plataformas](#plataformas)).

## Inicio rápido

Requisitos: un toolchain de Rust capaz del target usado (la
librería declara `edition = "2024"`). En Linux hace falta el
paquete de desarrollo de X11 y una sesión con `DISPLAY` (X11 o
XWayland); en macOS, las herramientas de línea de comandos de
Xcode; en Windows, un toolchain de Rust para Windows con su
enlazador. Para Android, consulta la
[guía de Android](platforms/android/README.md) (SDK, NDK y JDK).

Kairux se reparte en tres repositorios hermanos (ver
[Arquitectura del repositorio](#arquitectura-del-repositorio)): este
repo es la librería; el CLI vive en `../kairux-cli`, los ejemplos en
`../kairux-ejemplos` y la página oficial (Vue, [kairux.dev](https://kairux.dev))
en `../kairux-web`.

Para usar Kairux no hace falta clonar ningún repo: se instala el CLI
y él se encarga de la librería (la descarga la primera vez). La
secuencia completa, en orden:

```bash
# 1. Instala el CLI — el mismo comando en Linux, macOS y Windows
#    (terminal en Linux/macOS, PowerShell en Windows)
cargo install --git https://github.com/kairuxdev/kairux-cli.git

# 2. Crea tu primera app (la primera vez, el CLI descarga la librería solo)
kairux new mi-app --id com.ejemplo.mi_app --platforms android,linux
cd mi-app

# 3. Ejecuta
kairux run linux       # escritorio (hot reload al guardar)
kairux run android     # teléfono físico (hot reload en vivo)
kairux build android   # APK release firmado, sin tocar el teléfono
```

El detalle por plataforma y comando está en el README del CLI
(`../kairux-cli/README.md`) y en [Crear una app con el CLI](#crear-una-app-con-el-cli)
más abajo. Los repos hermanos de esta carpeta son el layout de
**desarrollo** de Kairux, no un requisito para usarlo.

Todas las aplicaciones de escritorio comparten `kairux::run_app`
(alias de `app::launch`): sin argumentos abren su ventana; con
`--ppm archivo.ppm` renderizan la primera vista y la exportan
(binario PPM), lo que sirve para pruebas visuales sin sesión
gráfica.

## Ejemplos

Los ejemplos viven en el repo hermano `../kairux-ejemplos` (cada uno
es un crate que depende de esta librería por path, `../../kairux`).
En la [página oficial](https://kairux.dev) se ven renderizados tal
cual, sin descargarlos —el contador además funciona ahí mismo como
demo interactiva—; el código está en ese repo para quien quiera
modificarlos:

| Ejemplo | Qué muestra |
|---|---|
| `../kairux-ejemplos/proyecto-ejemplo/` | Contador mínimo: `MaterialApp`, `Scaffold`, `AppBar`, `Center`, tarjeta con estado `State<u32>`, botones sumar/restar/reiniciar. Es el proyecto histórico (sin `kairux.toml`), así que el CLI no lo restringe por plataformas. |
| `../kairux-ejemplos/widget-gallery/` → `kairux::gallery::GalleryApp` | La **Widget Gallery**, laboratorio oficial: 63 demostraciones registradas en 11 categorías navegables (más la portada). La app vive en esta librería (`lib/src/gallery/`); ese crate es solo el lanzador de escritorio. Es también la app que empaqueta el host Android por defecto, así que una sola implementación se prueba en escritorio y en el teléfono. |
| `../kairux-ejemplos/brasa-cine/` | Catálogo ficticio de cine: lista con scroll, `AppBar`, imágenes RGB propias (`RgbImage`/`Image` en cubrimiento), navegación lista↔ficha y animaciones por ticks. Proyecto generado con `kairux new` (`android` + `linux` en su `kairux.toml`). |
| `../kairux-ejemplos/panel-escolar/` | Panel de asistencia: tarjetas expandibles con `Transition`+`reveal` por fila. También generado con `kairux new` (`android` + `linux`). |

En ese mismo repo convive además `pruebas/`, un proyecto generado
con `kairux new` (contador mínimo) usado como banco de pruebas local
del CLI; no forma parte de los ejemplos mantenidos.

Con los repos clonados en layout de desarrollo, los ejemplos se abren
así (desde la raíz de este repo):

```bash
# Contador de ejemplo (ventana nativa en Linux, macOS o Windows)
cargo run --manifest-path ../kairux-ejemplos/proyecto-ejemplo/Cargo.toml

# El mismo ejemplo, exportado a imagen PPM sin ventana
cargo run --manifest-path ../kairux-ejemplos/proyecto-ejemplo/Cargo.toml -- --ppm ejemplo.ppm

# Widget Gallery: laboratorio interactivo de todos los widgets
cargo run --release --manifest-path ../kairux-ejemplos/widget-gallery/Cargo.toml
cargo run --release --manifest-path ../kairux-ejemplos/widget-gallery/Cargo.toml -- --ppm target/gallery-overview.ppm
```

```text
../kairux-ejemplos/proyecto-ejemplo/
├── Cargo.toml            # kairux = { path = "../../kairux" } (relativo)
├── lib/
│   ├── main.rs           # #[path = "src/app.rs"]; run_app(App::new())
│   └── src/app.rs        # la aplicación (estado, árbol, config)
├── android/
│   ├── AndroidManifest.xml
│   └── res/drawable/ic_launcher.xml
└── desktop/
    └── window.rc         # width/height/scale iniciales de la ventana
```

`lib/main.rs` solo declara el módulo `app` y llama a
`kairux::run_app(App::new())`. En `app.rs`, la app define su
estado, su árbol y su configuración con `Application::config()`
(que en la plantilla concatena su título con `desktop/window.rc`
cuando hay plataforma de escritorio). Kairux prepara el host,
crea el `Runtime` y compone la primera vista.

## Crear una app con el CLI

El CLI es un repositorio propio (`../kairux-cli`, paquete
`kairux-cli`; este repo `kairux` es solo la librería) y su binario
`kairux` crea y construye proyectos:

```bash
# Instala el CLI (Linux/macOS/Windows, una sola vez)
cargo install --git https://github.com/kairuxdev/kairux-cli.git
# En desarrollo (repos hermanos), en su lugar:
# cargo run --manifest-path ../kairux-cli/Cargo.toml -- --help
kairux new mi-app --id com.ejemplo.mi_app --platforms android,linux
cd mi-app
kairux run android        # desarrollo sobre teléfono físico (ver abajo)
kairux build android      # APK release firmado, sin tocar el teléfono
kairux run linux          # desarrollo en el host actual
```

El CLI localiza la librería en este orden: `$KAIRUX_ROOT` si está
definido; el checkout horneado al compilar (layout de desarrollo con
repos hermanos); y su caché de datos. Si no hay ninguno a la vista,
la descarga solo la primera vez (`git clone` superficial del repo
`kairux`), así que instalar el binario es todo lo que hace falta.
Define `KAIRUX_ROOT` solo para usar tu propio checkout en vez del
descargado — y actualiza entonces también la ruta de la dependencia
`kairux` en los proyectos ya generados (guardan esa ruta absoluta en
`[packages]` de `kairux.toml`). El detalle completo está en el
README del CLI (`../kairux-cli/README.md`, sección «`KAIRUX_ROOT`»).

### Qué genera `kairux new`

- **Opciones:** `--id` (identificador, por defecto
  `org.kairux.<nombre>`), `--platforms` (defecto: Android + la
  plataforma de escritorio de este host), `--description` y
  `--app-version` (formato `X.Y.Z`, empieza en `0.0.0`).
  Sin argumentos, `kairux new` en una terminal abre un asistente
  que pide nombre, identificador, descripción, versión y
  plataformas (lista numerada; Enter acepta los predeterminados).
- **`kairux.toml`** (schema 2): la ficha editable del proyecto.
  `[app]` (nombre, título, paquete, versión, descripción),
  `platforms = [...]`, `[android] version_code`, `[packages]`
  (la dependencia de Kairux usada) y `[assets]` (`assets/fonts`,
  `assets/images`, `assets/icons` y logo, con los directorios ya
  creados). En cada `build`/`run`, el CLI deriva desde ahí el
  `Cargo.toml` (nombre, versión, binario y ruta de `kairux`) y el
  empaquetado Android (paquete, `versionName`, etiqueta,
  `version_code`): el usuario solo edita `kairux.toml` y no toca
  esos ficheros derivados. Valores inválidos bloquean la
  compilación con un mensaje claro.
- **Solo los recursos de las plataformas pedidas.** Android:
  `android/AndroidManifest.xml` (actividad
  `org.kairux.host.ImeActivity`, biblioteca `kairux_android_host`)
  + `android/res/drawable/ic_launcher.xml`. Escritorio:
  `desktop/window.rc` (solo si hay plataforma de escritorio).
  El dibujo, la lógica y el título inicial viven en el código de
  la app (`lib/src/app.rs`).
- **Restricción por plataformas:** `build`/`run` solo aceptan las
  plataformas listadas en `kairux.toml`; en una no habilitada
  fallan explicando cómo editar el fichero. Los proyectos
  antiguos sin `kairux.toml` (p. ej. `proyecto-ejemplo`) no se
  restringen.

### Comandos `build`/`run` por plataforma

Plataformas: `android`, `linux`, `ios`, `windows`, `macos`
(alias `mac`).

- **`kairux run android` (desarrollo).** Con un único teléfono
  físico autorizado, compila en perfil **debug** (incremental,
  APK *debuggable*), firma con la clave de desarrollo local,
  instala y abre la app. Después vigila las fuentes y actualiza
  en el **proceso activo** los cambios recargables guardados en
  `app.rs` (ver [Hot reload en Android](#hot-reload-en-android)).
  `--once` termina tras la instalación inicial; con varios
  teléfonos, `--serial SERIAL` o `ANDROID_SERIAL`.
- **`kairux build android` (release).** Deja el APK firmado en
  `target/android/app.apk` sin tocar el teléfono.
- **`kairux run/build linux|windows|macos`.** `build` deja el
  binario release en `target/release/<app>`; `run` compila en
  debug y ejecuta la ventana. Solo en un host de esa misma
  plataforma (aún sin compilación cruzada); en otro host el
  error lo explica.
- **`ios`.** Reconocido como plataforma, pero pendiente: aún no
  existe host iOS y el comando falla explicándolo.

La firma de desarrollo Android se gestiona sola: clave y
contraseña viven fuera del repo en `~/.config/kairux/`
(`android-dev.keystore` / `android-dev.password`, esta con
permisos 600) y se crean automáticamente en el primer uso. No
hace falta definir `KAIRUX_ANDROID_KEYSTORE_PASSWORD`; si lo
defines, tiene prioridad. Nunca instales el `app-aligned.apk`
sin firmar. Los requisitos de SDK/NDK/JDK y las variables de
firma están en la [guía de Android](platforms/android/README.md).

## Hot reload en Android

Con `kairux run android` en marcha, al guardar cambios en el
cuerpo declarado de `Scaffold::new(...)` en `app.rs`, el CLI
actualiza esa zona en el proceso activo, **sin recompilar**:
también admite un literal visible y único de `theme.text("…")`,
las regiones `live_region(...)`, la macro `live_view!(...)` y
ficheros `.kui` junto a `app.rs`. Los `ButtonId` se conservan y
`Application::live_value` entrega los valores actuales; guarda
con Ctrl+S para aplicar. Cambios de lógica Rust o de
configuración exigen reiniciar el comando.

```rust,ignore
let content = Center::new(
    Container::new()
        .background(Color(229, 238, 255))
        .padding(24)
        .rounded(20)
        .child(Row::new().spacing(12)
            .child(theme.text(self.live_value("count").unwrap_or_default()))
            .child(theme.filled_tonal_button(ButtonId(1), "Sumar"))
            .build())
        .build(),
).build();
Scaffold::new(content)
```

La recarga admite `Center`, `Column`, `Row`, `Container`, `Text`,
`theme.text` y `theme.filled_tonal_button` con sus parámetros
compatibles. Durante la actualización el estado de la app sigue
en memoria. Al reiniciar manualmente el comando, la plantilla
conserva su contador con `Application::save_reload_state` y
`Application::restore_reload_state`: el host Android de
desarrollo guarda lo que la app elige tras una interacción que
reconstruye la vista, lo restaura antes de componer de nuevo y
lo conserva en el almacenamiento privado de la app entre
instalaciones de desarrollo. Las compilaciones release omiten
esta función.

En **escritorio**, en cambio, `kairux run <plataforma>` no
parchea la vista en vivo: al guardar un cambio **recompila en
debug y reabre** la ventana (el estado en memoria se pierde).
`--once` ejecuta una sola pasada sin vigilar.

## Plataformas

Todos los hosts comparten el `Runtime`: traducen los eventos del
sistema operativo al contrato `runtime::Event` y presentan el
búfer RGB del `Frame`. El alcance actual de cada uno difiere:

| Plataforma | Host | Estado |
|---|---|---|
| **Linux** | X11 (`platforms/linux/`) | Ventana con **redimensionado real** (el layout y las áreas de clic se recalculan), ratón primario + rueda, y **teclado físico completo**: texto, comandos de edición y foco (siguiente/anterior/limpiar). Sin `DISPLAY`, no abre ventana (sí sirve `--ppm`). |
| **macOS** | AppKit (`platforms/macos/`) | Ventana de **tamaño fijo** (su configuración × escala), puntero primario. El host actual aún no traduce rueda, teclado ni redimensionado. |
| **Windows** | Win32/GDI (`platforms/windows/`) | Igual que macOS: tamaño fijo y puntero primario; sin rueda, teclado ni redimensionado en el host actual. |
| **Android** | `NativeActivity` + glue Java de IME (`platforms/android/host/`) | APK ARM64 firmado; presentación RGBA respetando stride y rectángulo seguro; táctil primario con scroll vertical por arrastre y captura de `Slider`; IME completo (commit, composición, selección, borrado circundante) sobre `TextField`; ciclo de vida, suspensión y cuadros por `Choreographer`. Validación solo sobre **dispositivo físico** (ver la política en `AGENTS.md`). |
| **iOS** | — | **Pendiente.** No existe host ni empaquetado; el CLI lo reconoce y falla explicándolo. |

## Componer vistas

Hay dos niveles compatibles sobre el mismo árbol `View`:

1. **API funcional** (`kairux::column`, `row`, `button`,
   `text`, …): funciones que devuelven un `View` construido por
   el llamador.
2. **Builders declarativos** (`widgets::Column`, `Row`,
   `Container`, …): structs por valor conformes al trait
   `Widget`; `child(...)` consume al hijo y `.build()` produce
   el `View` final. Un `View` ya construido también es un
   `Widget`, y la composición condicional es Rust ordinario
   (`if`, iteradores, `Option`): no hay segundo árbol retenido,
   ni reconciliación, ni `Box<dyn Widget>`.

```rust
use kairux::{Color, View, column, row, text};

const INK: Color = Color(240, 245, 250);

fn tarjeta(titulo: &str, contenido: View) -> View {
    column([text(titulo, INK), contenido])
        .gap(3)
        .padding(4)
        .background(Color(31, 44, 65))
}

let interfaz = row([
    tarjeta("PERFIL", column([text("ANA", INK), text("ACTIVA", INK)])),
    tarjeta("TOTAL", text("42", INK)),
]).gap(3);
```

El layout mide los hijos por su contenido y aplica padding y
separación en píxeles; la superficie recorta el dibujo (píxeles y
clics) a sus bordes. `flex(peso)` reserva primero el tamaño
intrínseco de cada hijo y reparte los píxeles restantes según el
peso (en `row`, el ancho; en `column`, la altura); `stretch()`
estira los hijos en el eje transversal; si la fila o columna es
la raíz, puede tomar el espacio disponible del búfer.
`row_or_column` coloca los hijos lado a lado si caben y los
apila en orden si se reduce el ancho.

Los modificadores de `View` (y de los builders) son `background`,
`gradient`, `outline`, `elevation`, `pressed_overlay`, `rounded`,
`content_max_width`, `padding`, `flex`, `stretch` y, en
fila/columna, `gap`/`spacing`, `main_alignment` y
`cross_alignment`. Las sombras quedan recortadas por el área de
scroll y el relieve no forma parte del área de clic.

## Catálogo de widgets

La referencia viva es la **Widget Gallery**
(`lib/src/gallery/`): 63 demostraciones inventariadas en
`lib/src/gallery/registry.rs` (`GALLERY_REGISTRY`), agrupadas
así:

- **Typography:** `Text`, `widgets::text`, `typography`,
  `FontFamily`.
- **Layout:** `Column`, `Row`, `Container`, `Center`, `Align`,
  `Padding`, `SizedBox`, `ConstrainedBox`, `Spacer`, `Expanded`,
  `BoxConstraints`, `MainAxisAlignment`, `CrossAxisAlignment` y
  las funciones `column`/`row`, `sized_box`/`container`/
  `expanded`, `center`.
- **Basic Components:** `Image` (sobre `RgbImage`), `Card`,
  `AppBar`, `ListTile`, `Divider`, `Chip`, `Badge`, `Avatar`,
  `LinearProgressIndicator`.
- **Interactive Widgets:** `Button` (+ función `button`), `State`
  (de app), `Checkbox`, `Switch`, `RadioGroup`, `SelectableChip`,
  `ExpandableTile`, `Slider`.
- **Scrolling:** `VerticalScroll` (+ función `vertical_scroll`).
- **Lists & Virtualization:** `VirtualList`.
- **Focus & Input:** `Focusable`, `TextEditingController`,
  `TextSelection`, `TextField`, el FocusManager del `Runtime` y
  el `InputConnection` (IME) de Android.
- **State & Identity:** `CounterWidget`, `StatefulWidget`,
  `WidgetKey`, `BuildContext`.
- **Animation:** `Transition`, `Reveal` (+ función `reveal`).
- **Material:** `MaterialApp`, `Scaffold`,
  `MaterialTheme.typography`, `MaterialTheme::card`, `::badge`,
  `::primary_progress`, `::filled_tonal_button` y `surface`.

Los widgets **sin estado** se construyen con `.build()`; los
**con estado local** (`Checkbox`, `Switch`, `RadioGroup`,
`SelectableChip`, `Slider`, `ExpandableTile`, `Focusable`,
`TextField`, `VirtualList`, `CounterWidget`) se construyen con
`.build(ctx)` dentro de `Application::build_with_context` y
necesitan una `WidgetKey` estable y un `ButtonId` propio. Se
conserva además la demo temprana `component_gallery(theme, ctx)`.

> Regla permanente (`AGENTS.md`): todo widget o capacidad visual
> nuevo debe incluir su demostración en la Widget Gallery, su
> entrada en `GALLERY_REGISTRY` y pruebas automatizadas. La
> galería es el laboratorio oficial: si una capacidad no está
> demostrada allí, no se considera terminada.

### Botones

`button(ButtonId(1), text("Sumar", INK))` (o el builder
`Button::new("Sumar").id(ButtonId(1))`) crea un botón con un hijo
reutilizable. Cada botón debe tener un identificador único en el
árbol. El motor activa el control al presionar y soltar el
botón primario sobre él; en el caso simple,
`Application::on_click` actualiza el estado y el `Runtime`
reconstruye la vista. Los controles con estado local reciben
sus gestos a través de bindings registrados en el `BuildContext`
(por ejemplo, el arrastre de un `Slider` usa captura de puntero).

### Listas virtuales

`VirtualList` construye solo la ventana visible (más
*overscan*) de una lista potencialmente enorme, con retención
de estado por fila configurable (`StateRetention`: solo visible,
visitadas o acotada). El desplazamiento dentro de la ventana ya
construida no reconstruye la vista; al cambiar de ventana, sí.

## Estado

Hay dos niveles, y conviene no confundirlos:

- **Estado de la aplicación.** Vive en la struct que implementa
  `Application` (p. ej. `count: State<u32>`). `State<T>` guarda
  un valor y devuelve si cambió al actualizarlo;
  `Runtime::update` convierte ese cambio en una invalidación
  agrupada (varias peticiones se resuelven con una sola
  reconstrucción en el siguiente `flush`).
- **Estado local de componentes.** Vive en el `StateStore` del
  `Runtime`, identificado por `WidgetKey`, y solo se accede a él
  durante la construcción, a través de `BuildContext` (ver
  `StatefulWidget`). Sobrevive a reconstrucciones y a la
  suspensión; se libera por GC cuando una construcción aplicada
  deja de reclamar la clave, y con el `Drop` del runtime. Una
  construcción con error conserva la raíz anterior y no retiene
  ni libera claves.

El contrato `Application` (`lib/src/runtime/mod.rs`) es:

- `config()` — `AppConfig` inicial (por defecto, título
  «K A I R U X», 640×420, escala 1, tema claro). El formato de
  texto admite `title`, `width`, `height`, `scale`,
  `theme = light|dark` y `font = roboto` (única familia que el
  arranque acepta; ver [Tipografía](#tipografía)).
- `build(theme)` / `build_with_context(theme, ctx)` — el árbol.
  El segundo delega en el primero por defecto; sobrescribelo
  solo si usas componentes con estado local.
- `on_click(id)` — reacción a un clic sin binding local.
- `tick(elapsed)` — trabajo temporal (animaciones); devuelve
  `TickOutcome` (si cambió la vista y si necesita más ticks).
- `take_focus_command()` — comando de foco pendiente tras un
  clic (`FocusCommand::Next`, `::Previous`, `::Clear`,
  `::Request(key)`).
- `save_reload_state()` / `restore_reload_state(bytes)` — estado
  que el host Android de desarrollo conserva entre reinstalaciones.
- `live_value(name)` — valor actual de un enlace declarado para
  el hot reload.
- `on_pause()` / `on_resume()` / `on_terminate()` — ciclo de vida
  del `Runtime`.

El `Runtime` (ver `lib/src/runtime/mod.rs`) posee la aplicación,
el `Frame` persistente (y con él la caché tipográfica) y la raíz
vigente. Los hosts solo traducen eventos y presentan
`runtime.frame()`. Su API pública incluye `render`, `rebuild`,
`flush`, `invalidate`, `dispatch(Event)`, el ciclo de vida
(`pause`/`resume`/`terminate`, `lifecycle_state`), el scheduler
(`tick`, `frame_wait`, `set_target_frame_rate`), el foco
(`request_focus`, `focus_next`, `focus_previous`, `clear_focus`,
`focused_widget`) y consultas de estado local (`widget_state`,
`local_state_len`, `take_build_error`).

## Tema Material

`MaterialTheme` reúne roles de color y familias de estilos
tipográficos en paletas clara y oscura inspiradas en Material 3
(`MaterialTheme::light()` / `::dark()`). `MaterialApp::new(theme)
.build(...)` entrega el tema a la vista raíz, que devuelve un
`Scaffold`: pinta el fondo, reserva la barra superior si se
proporciona y recorta el cuerpo a su área (un scroll dentro del
cuerpo deja la barra fija).

```rust
use kairux::{material::{MaterialApp, MaterialTheme, Scaffold}, widgets::center};

let theme = MaterialTheme::light();
let vista = MaterialApp::new(&theme).build(|theme| {
    Scaffold::new(center(theme.text("Bienvenido")))
        .app_bar(theme.text("Mi aplicación"))
});
```

Helpers del tema: `text` (estilo body), `styled_text`, `surface`
(fondo elevado para tarjetas), `card`, `badge`, `primary_progress`,
`filled_tonal_button` y `tonal_button`. Los roles tipográficos
del tema (`display`, `headline`, `title`, `body`, `label`,
`supporting`) son `TextStyle` con tamaño, peso y altura de línea
propios. Ejemplo completo: `proyecto-ejemplo` del repo hermano
`kairux-ejemplos` (`../kairux-ejemplos/proyecto-ejemplo/lib/src/app.rs`).

## Foco, edición e IME

- **Foco lógico.** El `Runtime` mantiene un FocusManager sobre
  los destinos registrados en la última construcción aplicada
  (`Focusable`, `TextField` y los controles que exponen un
  botón asociado). Pedir foco para un destino inexistente o
  deshabilitado es un error tipado; pulsar un control enfocado
  potencial lo enfoca sin consumir su clic.
- **Edición.** `TextEditingController` (en `lib/src/editing/`)
  es el modelo independiente de plataforma: el búfer es un
  `String` UTF-8 y cursor/selección son offsets en **bytes**,
  siempre en fronteras de carácter; el movimiento opera por
  **valores escalares Unicode**, no por grafemas (una secuencia
  con combinantes o un emoji ZWJ se recorre por escalares, sin
  segmentación UAX #29). Incluye rango de composición IME.
  `TextField` lo expone como estado local y acepta foco,
  cursor visible, selección, composición, solo lectura y
  deshabilitado; el desplazamiento del campo sigue al cursor.
- **Puente IME.** En Android, el glue Java
  (`ImeActivity`/`ImeConnection`/`ImeBridge`/`ImeEditorView`)
  alimenta los eventos `Ime*` del `Runtime`, protegidos por
  sesión y generación del editor enfocado para descartar
  eventos obsoletos. En Linux, el host X11 traduce el teclado
  físico a texto, comandos de edición y foco. Al abrirse el
  teclado con un editor enfocado, el motor revela el campo en
  los scroll que lo envuelven y recupera los offsets previos
  al cerrarlo.

Limitaciones honestas: sin roles ni nombres expuestos a
accesibilidad (TalkBack y otros lectores aún no pueden recorrer
el árbol), sin validación de formularios integrada (la app
coordina valores y mensajes) y sin corrector ortográfico. El
historial de navegación y la persistencia de datos entre
cierres también son responsabilidad de la app: `Scaffold`
delimita una pantalla, pero no hay pila de navegación incluida.

## Tipografía

El motor tipográfico es propio (`lib/src/typography/`):
parsea TrueType/OpenType (incluidos glifos compuestos),
aplica kerning por la característica `kern` de GPOS (con
respaldo en la tabla `kern`), compone líneas (saltos, wrap por
palabra o carácter, alineación, avances fraccionarios) y
rasteriza con fases subpíxel, modos de hinting y mezcla de
cobertura con corrección gamma. La caché de glifos persiste en
el `Frame` entre renders, y el layout mide con las mismas
métricas que el pintado.

- **Familia integrada:** Roboto, con **5 variantes estáticas
  embebidas** — Regular, Medium, Bold, Italic y Bold Italic
  (`lib/assets/fonts/Roboto/static/`, licencia
  [OFL](lib/assets/fonts/Roboto/OFL.txt)). El repositorio
  también distribuye el conjunto Roboto completo (pesos
  Thin…Black, Condensed y SemiCondensed, y fuentes variables),
  pero esos ficheros **no** se embeben automáticamente: pedir
  otro peso (`FontWeight::Thin`…`::Black`) o ancho
  (`FontWidth::Condensed`/`SemiCondensed`) resuelve a la
  variante embebida más cercana.
- **Fuentes propias:** el módulo expone `FontManager` y `Font`;
  `register` valida el formato al registrar. A través de un
  `Frame`/`Runtime` puedes registrar una familia personalizada
  (`FontFamily::custom(nombre)`) y usarla en `Text`. El
  arranque declarativo, en cambio, solo admite `font = roboto`
  en `AppConfig` (el tema sí acepta cualquier `FontFamily` con
  `with_font_family`).

Para texto rápido: `text(valor, color)` usa el estilo por
defecto (14 px lógicos, Roboto regular); `typography(valor,
estilo, color)` o `text_scaled(valor, color, escala)`
(14 × escala px) eligen tamaño y estilo. El tamaño físico se
aplica una sola vez en el layout, según la densidad del frame.
En Linux, redimensionar la ventana recalcula layout y áreas de
clic conservando estado y tamaño de glifo; el gestor de
ventanas recibe el tamaño mínimo del contenido inicial, y una
superficie menor que el contenido recorta en sus bordes.

## Animación y densidad

`Transition` interpola un valor normalizado que puede cambiar
de dirección desde el punto que ya se está mostrando.
`widgets::reveal` usa ese valor para recortar verticalmente un
registro y recolocar las tarjetas que le siguen. El trabajo
temporal avanza solo cuando hay algo pendiente: la app lo
declara desde `Application::tick` y el host consulta
`Runtime::frame_wait` para saber cuánto puede bloquearse (en
Linux, con timeout sobre el descriptor X11; en Android, con
callbacks de `Choreographer`); no hay animaciones automáticas
sin trabajo.

`Frame::resize_with_density` (1× o 2×, contrato heredado) y
`resize_with_density_f32` conservan el layout lógico a
cualquier densidad fraccionaria (0 < densidad ≤ 8);
`resize_physical_with_density` acepta dimensiones físicas
exactas de ventana y `Frame::pixel_dimensions` describe el
búfer físico exacto. Los glifos se rasterizan al tamaño físico
(lógico × densidad) con fase subpíxel.

## Arquitectura del repositorio

```text
lib/src/
├── lib.rs            # fachada pública (widgets, tema, texto, …)
├── app.rs            # launch/run_app (--ppm + host de escritorio)
├── core/             # Color, View/Content, geometría, IDs
├── engine/           # Frame: Layout → DisplayList/DrawCommand → RenderBackend CPU (painter/surface)
├── runtime/          # Application, AppConfig, Runtime, foco, scheduler
├── typography/       # parser, rasterizer, caché, FontManager
├── widgets/          # builders declarativos + estado local
├── material.rs       # MaterialTheme; scaffold en material/
├── editing/          # TextEditingController (independiente de plataforma)
├── gallery/          # Widget Gallery (GalleryApp + registro)
├── live_layout.rs    # layouts declarativos recargables en vivo (+ inline/)
├── motion.rs, state.rs
└── assets/fonts/Roboto/   # fuentes distribuidas (5 embebidas)

platforms/
├── linux/            # host X11 (mod.rs, x11.rs, keyboard.rs)
├── macos/            # host AppKit (mod.rs, objc.rs)
├── windows/          # host Win32 (mod.rs, win32.rs)
└── android/          # pipeline APK + host IME (probe/ diagnóstico, host/)

tests/                # integración de la librería: components, editing, focus, gallery, …
```

Fuera de este repo, como repositorios hermanos:

```text
../kairux-cli/        # CLI (binario kairux: new/build/run), templates/ y tests/
../kairux-ejemplos/   # proyecto-ejemplo, brasa-cine, panel-escolar, widget-gallery, pruebas/
../kairux-web/        # página oficial (Vue 3 + Vite): documentación y generador de proyectos
```

Dirección de dependencias (declarada en los módulos): `core`
depende solo de `typography` para los tipos de estilo;
`engine` consume `core` y `typography`; `runtime` consume
`engine`, `core`, `material` y `widgets`; los hosts de
plataforma entran por `#[path]` desde `lib.rs` según el `target_os`
y solo traducen eventos y presentan el `Frame`. El pipeline de
pintado es `Layout → Compositor → DisplayList → RenderBackend`:
el compositor emite `DrawCommand` agnósticos (rellenos, sombra,
imagen, texto, clips) sin escribir píxeles —el hit-testing se
registra aparte en `Frame`— y el backend CPU los ejecuta con los
algoritmos de siempre; `Frame::frame_stats()` mide las tres fases.
El CLI es un repo
aparte (`../kairux-cli`, paquete `kairux-cli`) que depende de
`kairux` por git —así `cargo install --git` funciona sin clones; en
desarrollo local se sobrescribe con `paths` en
`~/.cargo/config.toml`— solo por `live_layout` (el parcheo en vivo de
`run android`); la librería no depende del CLI. Los
ejemplos (`../kairux-ejemplos`) y el host/probe de Android
(`platforms/android/host|probe`) son crates sueltos con su propio
`Cargo.lock`, compilados con `--manifest-path`. El host Android
es un crate aparte (`platforms/android/host`, cdylib
`kairux_android_host`) cuyo `build.rs` selecciona la aplicación:
por defecto la Widget Gallery, o el `app.rs` del proyecto cuando
el pipeline define `KAIRUX_ANDROID_APP_RS`. La página oficial
(`../kairux-web`, Vue 3 + Vite, en inglés por defecto con español
latinoamericano secundario) es un repo hermano más: refleja esta
documentación y su generador interactivo espeja las reglas de
`kairux new` (validaciones y plantillas de `kairux-cli/templates/`);
no participa en la compilación de ninguno de los otros repos.

## Pruebas

```bash
cargo test            # este repo: unitarias de la librería + integración (tests/)
cargo bench --bench pipeline_bench   # tiempos del pipeline por resolución (mediana/p95)
cargo test --manifest-path ../kairux-cli/Cargo.toml   # el CLI, en su repo
# Los ejemplos (repo hermano) no tienen tests propios: deben compilar
for app in proyecto-ejemplo brasa-cine panel-escolar pruebas widget-gallery; do
  cargo check --manifest-path "../kairux-ejemplos/$app/Cargo.toml" || exit 1
done
```

- `tests/gallery.rs` compara el inventario esperado con
  `GALLERY_REGISTRY` y navega/renderiza cada categoría: es la
  red que impide que un widget nuevo quede sin demo.
- `tests/typography/` ejercita el motor tipográfico (incluida
  una prueba visual) y puede ejecutarse también sobre el
  teléfono físico siguiendo
  [la guía de Android](platforms/android/README.md#pruebas-en-el-teléfono-físico).
- Por política (`AGENTS.md`), las pruebas móviles se ejecutan
  **solo en dispositivos físicos** (nunca emuladores): `adb
  devices -l`, serial explícito, APK instalado por ADB y
  capturas/logcat reales. Si no hay dispositivo conectado o
  autorizado, se documenta el bloqueo; el emulador no es
  alternativa.

## Limitaciones actuales

- **iOS:** sin host; solo el nombre de plataforma en el CLI.
- **Escritorio:** solo el host de la plataforma actual (sin
  compilación cruzada desde el CLI), y macOS/Windows aún no
  traducen resize, rueda ni teclado (tamaño fijo).
- **Android:** un único puntero seguido (sin multitouch),
  desplazamiento vertical sin inercia/fling ni háptica; insets
  parciales (solo el rectángulo de contenido de
  `NativeActivity`, sin API de barras/gestos por separado); la
  rotación tiene los caminos implementados, pero su validación
  física (girar el teléfono) sigue pendiente de hacerse a mano.
  El pipeline es directo a propósito (cargo + aapt2 + zipalign
  + d8 para el glue IME + apksigner), sin Gradle.
- **Accesibilidad y edición:** sin exposición de roles/nombres
  a lectores de pantalla; edición por escalares Unicode (no
  grafemas UAX #29); validación de formularios a cargo de la app.
- **Fuentes:** solo Roboto con 5 variantes embebidas por
  defecto; el resto de `.ttf` del repo no se embebe solo.
- **Navegación y persistencia:** sin pila de navegación ni
  almacenamiento incluidos; son responsabilidad de la app.
