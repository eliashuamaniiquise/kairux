# K A I R U X

Primer prototipo de un framework de interfaces en Rust. Usa la biblioteca estándar y un rasterizador por CPU. El árbol de vistas y el búfer RGB son independientes de la salida.

## Proyecto de ejemplo

La carpeta [proyecto-ejemplo](examples/proyecto-ejemplo) es la raíz de la app de prueba.

```text
proyecto-ejemplo/
├── Cargo.toml
├── lib/
│   ├── main.rs
│   └── src/
│       └── app.rs
├── android/
├── desktop/
│   ├── window.rc
│   ├── linux/
│   ├── mac/
│   └── windows/
└── ios/
```

`lib/main.rs` importa `lib/src/app.rs` y llama a `kairux::run_app(App::new())`. Kairux prepara el host de escritorio y crea la primera vista. La app define su estado, su árbol y, si lo necesita, su configuración con `Application::config()`. En este proyecto, `desktop/window.rc` aporta el tamaño inicial de la ventana.

```bash 
cargo run --manifest-path examples/proyecto-ejemplo/Cargo.toml
cargo run --example proyecto-ejemplo -- --ppm ejemplo.ppm
```

El primer comando abre una ventana nativa en macOS, Windows o Linux. Los tres destinos usan el mismo ejemplo y el mismo motor de composición, rasterización y clics.

- **macOS.** Usa AppKit para abrir la ventana y mostrar los píxeles del motor. Ejecuta el ejemplo desde una sesión gráfica con Rust y las herramientas de línea de comandos de Xcode.
- **Windows.** Usa Win32 y GDI para presentar el búfer RGB. Compila y ejecuta el ejemplo con Cargo y un toolchain de Rust para Windows con su enlazador.
- **Linux.** Usa `libX11` para presentar el búfer y recibir clics. Para compilar se necesita el paquete de desarrollo de X11 de la distribución. La sesión debe ofrecer X11 o XWayland a través de `DISPLAY`.

La opción `--ppm` exporta los píxeles a una imagen PPM binaria.

## Componer vistas

Las funciones Rust permiten reutilizar componentes. Un padre recibe un `View` construido por el llamador, que también puede ser una fila o columna con más hijos.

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

El layout mide los hijos por su contenido y aplica padding y separación en píxeles. La superficie recorta el dibujo a sus bordes. La fuente de mapa de bits cubre letras ASCII, dígitos, espacio y puntuación básica. Admite saltos de línea y muestra los glifos de las letras en mayúscula. Usa `text_scaled(valor, color, escala)` para ampliar el texto. El layout reserva espacio para la escala elegida.

## Botones

`button(ButtonId(1), text("Sumar", INK))` crea un botón con un hijo reutilizable. Cada botón debe tener un identificador único en el árbol. El motor activa el control al presionar y soltar el botón primario sobre él. La app de prueba muestra un botón que incrementa un contador. `Application::on_click` actualiza el estado y `Application::build` construye la vista que se vuelve a dibujar.

## Repartir el espacio

`flex(peso)` reserva primero el tamaño intrínseco de cada hijo y reparte los píxeles sobrantes según el peso. En `row` se reparte el ancho y en `column` se reparte la altura. Un hijo sin peso conserva su tamaño en ese eje. `stretch()` estira los hijos en el eje transversal. Si la fila o columna es la raíz, puede tomar el espacio disponible del búfer en esos ejes.

```rust
use kairux::{ButtonId, button, row_or_column, text_scaled};

let vista = column([
    text("Contador", INK),
    text_scaled("42", INK, 2).flex(1),
    row_or_column([
        button(ButtonId(1), text("Sumar", INK)).flex(1),
        button(ButtonId(2), text("Reiniciar", INK)).flex(1),
    ]).gap(6).stretch(),
]).gap(7).stretch();
```

`row_or_column` mide el ancho de los hijos y la separación entre ellos. Los coloca lado a lado si caben y los apila en orden si se reduce el ancho. `stretch()` permite que los botones apilados ocupen todo el ancho del panel.

En Linux, redimensionar la ventana vuelve a calcular el layout y las áreas de clic. El contador conserva su valor y el tamaño de los glifos se mantiene constante. El gestor de ventanas recibe el tamaño mínimo del contenido inicial. Si una superficie resulta menor que el contenido, el motor recorta en sus bordes. Las ventanas de macOS y Windows siguen usando un tamaño fijo.

## Desplazamiento vertical

`vertical_scroll(ScrollId(1), contenido)` muestra un hijo dentro de un área visible y recorta los píxeles y los clics fuera de sus límites. Como raíz ocupa todo el búfer. Para darle espacio dentro de una columna, usa `.flex(1)`.

En Linux, la rueda del ratón puede desplazar el contenido. El desplazamiento se conserva al volver a dibujar y se ajusta si la ventana crece. El adaptador X11 entrega el delta al motor mediante `Frame::scroll_vertical`.

## Panel escolar móvil

Altavista muestra la asistencia familiar con datos ficticios. Sus vistas y su estado están en [mobile/src/school_ui.rs](mobile/src/school_ui.rs). Las tarjetas se apilan al reducir el ancho y **Ver registro** despliega el detalle del estudiante.

Roboto es la familia predeterminada. Roboto y Noto se integran como atlas estáticos. [Licencia de Roboto](assets/type/Roboto-OFL.txt) · [Licencia de Noto](assets/type/OFL.txt).

## Widgets, tema y estado

`kairux::widgets` ofrece `center`, `container`, `sized_box`, `expanded`, `row`, `column`, `text`, `button` y `vertical_scroll`. Los modificadores del árbol permiten ajustar fondos, padding, esquinas, separación y reparto del espacio.

```rust
use kairux::{
    material::MaterialTheme,
    widgets::{center, column, container, sized_box},
    ButtonId, State,
};

let theme = MaterialTheme::light();
let mut count = State::new(0_u32);
let changed = count.update(|value| value + 1);
let view = center(container(column([
    theme.text(format!("Clases: {}", count.get())),
    sized_box(None, Some(12), None),
    theme.filled_tonal_button(ButtonId(1), "Ver registro"),
])).padding(20).background(theme.colors.elevated).rounded(16));
```

`MaterialTheme` reúne los roles de color y las familias de estilos tipográficos en paletas clara y oscura inspiradas en Material 3. Pásalo a los componentes para reutilizar el mismo tema. `State<T>` devuelve si el valor cambió. El ejemplo móvil vuelve a componer la vista al recibir un cambio y conserva el árbol durante el scroll.

### Superficie de la aplicación

`MaterialApp::new(theme).build(...)` entrega el tema a la vista raíz, que devuelve un `Scaffold`. El scaffold pinta el fondo de la pantalla, reserva el espacio de la barra superior si se proporciona y recorta el cuerpo a su área.

```rust
use kairux::{material::{MaterialApp, MaterialTheme, Scaffold}, widgets::center};

let theme = MaterialTheme::light();
let vista = MaterialApp::new(&theme).build(|theme| {
    Scaffold::new(center(theme.text("Bienvenido")))
        .app_bar(theme.text("Mi aplicación"))
});
```

Los widgets de composición y texto pintan solo su contenido. `theme.surface(child)` da un fondo a una tarjeta, y `.elevation(4)` añade una sombra del motor. [Ejemplo de aplicación](examples/proyecto-ejemplo/lib/src/app.rs)

### Android

En Linux, se requiere JDK 17 o superior, la plataforma Android 36, Build Tools 36.0.0 y NDK 28.2.13676358. Rust debe incluir el destino de la arquitectura seleccionada. El empaquetador emite un APK de depuración firmado, con Android 11 como mínimo.

```bash
rustup target add x86_64-linux-android aarch64-linux-android
cargo run --manifest-path tools/Cargo.toml -- android x86_64
cargo run --manifest-path tools/Cargo.toml -- android arm64-v8a
adb -s SERIAL install -r target/android/x86_64/altavista.apk
adb -s SERIAL shell am start -n org.lienzo.altavista/android.app.NativeActivity
```

La actividad usa `NativeActivity`, `ANativeWindow` y el NDK desde Rust. La app conserva el tema del sistema, y el motor maneja los píxeles, los toques, el scroll y los registros de demostración.

### iOS Simulator

En macOS con Xcode, inicia un simulador y ejecuta:

```bash
rustup target add aarch64-apple-ios-sim
cargo run --manifest-path tools/Cargo.toml -- ios
xcrun simctl install booted target/ios/Altavista.app
xcrun simctl launch booted org.lienzo.altavista
```

En un Mac Intel, instala el destino `x86_64-apple-ios`. El adaptador UIKit conecta la zona segura, el tema del sistema y los gestos con la misma superficie de Rust. El empaquetador compila y firma para simulador.

### Profundidad y respuesta al toque

Los modificadores `.gradient()`, `.outline()`, `.elevation()` y `.pressed_overlay()` dibujan las capas de las superficies dentro del motor. Las sombras quedan recortadas por el área de scroll y el relieve queda fuera del área de clic. El ejemplo mantiene fija la cabecera y muestra las proporciones de asistencia con barras. En móvil, al soltar un gesto rápido, el desplazamiento desacelera en Rust y se detiene al tocar de nuevo o llegar al borde.

### Animación y densidad

`Transition` interpola un valor normalizado que puede cambiar de dirección desde el punto que ya se está mostrando. `widgets::reveal` usa ese valor para recortar un registro en vertical y recolocar las tarjetas que le siguen. Los adaptadores móviles avanzan la animación con su reloj de cuadros y respetan el ajuste del sistema para reducir animaciones.

`Frame::resize_with_density` conserva el layout lógico al dibujar a 1× o 2×. `Frame::pixel_dimensions` describe el búfer físico. Los atlas de Roboto y Noto incluyen máscaras por densidad, avances fraccionarios y ajuste de pares. El motor Rust mezcla la cobertura al dibujar.


## Crear widgets a mano

`Center::new(hijo).build()` centra un `View` en el espacio disponible. [El app.rs de prueba](examples/proyecto-ejemplo/lib/src/app.rs) compone el contenido y usa `Center` como raíz.

[Center](lib/src/widgets/center.rs) contiene la implementación y [Text](lib/src/widgets/text.rs) muestra un widget con parámetros encadenables. `Text::new("Hola")` usa Roboto. Para cambiar el estilo, color o familia:

```rust
use kairux::{Color, FontFamily, TextStyle, material::MaterialTheme, widgets::Text};

let title = Text::new("Asistencia")
    .style(TextStyle::Heading)
    .color(Color(22, 47, 43))
    .font_family(FontFamily::Noto)
    .build();
let theme = MaterialTheme::light().with_font_family(FontFamily::Noto);
```

`Text` admite las familias integradas Roboto y Noto. El tema propaga la familia a los componentes que usan `theme.text()` o `theme.styled_text()`.
