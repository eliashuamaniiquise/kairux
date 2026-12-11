## Política de validación móvil

- Todas las pruebas móviles deben ejecutarse exclusivamente en dispositivos físicos.
- Está prohibido utilizar emuladores Android, AVD, Genymotion o dispositivos virtuales.
- Detectar el dispositivo conectado mediante `adb devices -l`.
- Seleccionar explícitamente el dispositivo físico mediante su serial ADB.
- No ejecutar pruebas sobre dispositivos identificados como emuladores.
- Compilar para la arquitectura real del dispositivo.
- Instalar los APK de desarrollo directamente mediante ADB.
- Ejecutar las pruebas gráficas y funcionales sobre el dispositivo físico.
- Obtener capturas reales mediante `adb exec-out screencap`.
- Analizar errores mediante `adb logcat`.
- Medir rendimiento, memoria, estabilidad y consumo de recursos sobre hardware real.
- No modificar la configuración del teléfono, borrar datos ni desinstalar aplicaciones sin autorización.
- Si el dispositivo no está conectado o autorizado, documentar el bloqueo. No utilizar un emulador como alternativa.
- Diferenciar claramente compilación cruzada, enlace, instalación y ejecución real.
- No afirmar que Android está soportado hasta validar el host gráfico y la aplicación sobre el dispositivo físico.
- Mantener el motor gráfico propio de Kairux, sin WebView ni motores de renderizado externos.

## Galería de widgets (regla permanente)

- Todo widget nuevo o capacidad visual nueva incorporada a Kairux debe incluir una demostración funcional en Kairux Widget Gallery (`lib/src/gallery/`), pruebas automatizadas y validación física Android cuando el dispositivo esté disponible.
- La galería es el laboratorio oficial de pruebas: si una capacidad no está demostrada allí, no se considera terminada.
