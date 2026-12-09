# Estudio: modo de vista gráfico (no TUI) en Rust

[English](modo-grafico.md) | **Español**

Este documento es un estudio de una posible evolución de Sentinux: un modo gráfico que dibuje la interfaz píxel a píxel, sin dejar de tener el TUI actual. **No está implementado**; no existe código ni una rama que lo haga. Reúne el análisis de opciones, las restricciones de hardware y un plan por fases para decidir si vale la pena avanzar, y qué se debería verificar antes de empezar.

> **Confianza.** Las cifras de CPU y RAM de las opciones, y el estado de las bibliotecas mencionadas, son **estimaciones** hechas sin compilar ni medir cada alternativa. Hay que confirmarlas con el prototipo de la Fase 0.

## Pregunta

¿Se puede tener un modo gráfico que se renderice completo y con buen rendimiento en hardware débil, manteniendo el TUI como modo por defecto? Casos de uso: números grandes legibles desde lejos (una vista "pared" con varios nodos), gráficos suavizados y un salvapantallas con reloj gigante, en la pantalla física de un servidor.

## Hardware de referencia

El estudio parte de dos clases de equipos viejos, típicas de un kiosk casero:

| | Equipo tipo A | Equipo tipo B |
|---|---|---|
| CPU | x86 de bajo consumo, 2 núcleos | Atom antiguo, 2 núcleos con HT |
| RAM | unos 3 GB | unos 3 GB |
| GPU / driver | GPU integrada antigua, driver `radeon` | GPU integrada antigua, driver `i915` |
| Modos | 1366x768, 1280x720 | 1366x768, 1024x768 |
| Mesa / GL | **Sin Mesa DRI instalado**: no hay GL | Mesa reciente; la generación de GPU limita a GL 2.1 como máximo (estimado); sin GLES3 ni Vulkan |
| DRM atomic | Probablemente parcial (a confirmar con `modetest`) | **No** (los reproductores con salida DRM o GPU fallan) |
| Sentinux hoy | TUI ~10-12 MB de RSS + agente ~6-7 MB | ídem |

**Conclusión:** el mínimo común realista es **renderizar con la CPU a un buffer de píxeles**. La GPU no cuenta.

## Opciones evaluadas

| Opción | Viable en A / B | CPU a 1 Hz (estimado, equipo B) | RSS (estimado) | Compilación cruzada musl | Dependencias | Veredicto |
|---|---|---|---|---|---|---|
| **A. tiny-skia + dumb buffers DRM legacy** (`drm`, `tiny-skia`, `fontdue`) | Sí / Sí | 2-6 % | 25-45 MB | Excelente (Rust puro) | solo `/dev/dri` y una fuente empotrada | **Recomendada** |
| B. SDL2 con KMSDRM (rust-sdl2) | Falta SDL2 en A / funciona en B | 3-8 % | 40-70 MB | Mala (libSDL2 dinámica) | libsdl2, libdrm, libgbm | Plan B para un prototipo rápido |
| C. Slint con linuxkms y render por software | A verificar (¿exige atomic?) | 3-8 % | 40-60 MB | Difícil | libinput, xkbcommon, libseat | Alternativa si se quiere una UI declarativa |
| D. iced (tiny-skia) | Sin backend KMS maduro | — | — | — | — | Descartada |
| E. egui | Necesita GL o wgpu | — | — | — | — | Descartada |
| F. wgpu, femtovg, Bevy, Makepad, libcosmic | Requieren GL 3+, Vulkan o Wayland | — | — | — | — | Descartadas |
| G. Web (HTML servido por el agente) con navegador en modo kiosk | Pesado en el Atom (150-600 MB) | 15-35 % | 150-600 MB | trivial | navegador y compositor | Útil solo como **vista remota** (móvil o PC), no para el panel |
| H. embedded-graphics, linuxfb, raqote | Sí, pero inferiores a A | — | — | — | — | Descartadas |

## Recomendación

**Opción A**: un frontend propio sobre `tiny-skia`, dibujando en dumb buffers DRM con modesetting legacy, detrás de una feature (`--features gui`) y con la fuente empotrada.

- Funciona en los dos tipos de equipo **sin GL, sin atomic y sin bibliotecas dinámicas**; es el mismo camino que ya usan las consolas de texto del kernel.
- Se compila de forma cruzada con musl igual que hoy y da control total del diseño (números grandes, gráficos suavizados, antialiasing).
- A 1 Hz, el doble buffer con `SetCrtc` o con page-flip legacy cuesta muy poco.

## Arquitectura propuesta

- Un trait `Frontend` con `TuiFrontend` (el actual) y `GuiFrontend`. Se elegiría con `ui.frontend: tui|gui` o con `--mode gui`. El TUI seguiría siendo el modo por defecto.
- **Se reutilizan tal cual**: colectores, `models/*`, el estado `App`, las alertas, el feed del asistente, el clima, i18n, los temas (mapeados a RGB) y el teclado (evdev, o TTY en modo raw).
- **Único refactor serio**: una capa *view-model* de funciones puras (`dashboard_vm(&App) -> DashboardVm`) que consuman los dos frontends. Conviene empezar por una sola vista.
- Render: una `Scene` de primitivas (rectángulo, texto, polilínea, área) sobre un `Pixmap` de tiny-skia, copiada al dumb buffer, repintando solo las regiones que cambiaron.
- Convivencia con la consola de texto y con los addons de vista (por ejemplo la galería, que reproduce con mpv): el modo gráfico tomaría el DRM master de la TTY en lugar del emulador de terminal. Para lanzar un reproductor lo liberaría (`drmDropMaster`), usaría `openvt` y, al volver, lo retomaría y repintaría todo.
- Primeras vistas: la **vista pared** (varios nodos con números grandes y sparklines suaves), y el salvapantallas con reloj gigante y el feed del asistente en letra grande.

## Plan por fases (estimado)

| Fase | Contenido | Esfuerzo | Criterio de éxito |
|---|---|---|---|
| 0 · Prototipo | Binario aparte: dumb buffer legacy que pinta un reloj y un gráfico y vuelve limpio a la TTY. Prueba paralela con SDL2 o Slint si hay dudas | 2-4 días | Imagen estable a 1366x768 en los dos tipos de equipo; menos de 3 % de CPU a 1 Hz; arranque en menos de 2 s |
| 1 · MVP | Trait `Frontend` y view-model, vista pared, temas, alertas, salvapantallas, teclado, retorno desde el reproductor | 2-3 semanas | Menos de 5 % de CPU en el equipo B; menos de 60 MB de RSS; binario menos de 3 MB más grande; sin tearing; 7 días sin fallos |
| 2 · Paridad | Procesos, Docker, nodos, configuración, feed, galería | 4-6 semanas | Todas las vistas; snapshots PNG en los tests; CI con compilación cruzada x86_64 y aarch64 musl |

## Riesgos y preguntas abiertas

- **Riesgo principal**: DRM master y cambio de VT (cambio de terminal virtual, DPMS, retorno desde el reproductor en GPUs antiguas). Se mitiga con la Fase 0.
- Render por CPU en un Atom: hay que precachear glifos y repintar solo regiones.
- Texto: `fontdue` no hace *shaping*. Si hacen falta alfabetos no latinos, habría que pasar a `cosmic-text`, que consume más RAM.
- Mantener dos frontends: view-model compartido y tests de snapshot.
- Preguntas para decidir:
  - ¿Cuál es la resolución objetivo a largo plazo? ¿Siempre 1366x768?
  - ¿Hace falta ratón o pantalla táctil?
  - ¿Vale la pena una UI declarativa (Slint) a cambio de más dependencias? (Hoy la regla del proyecto es no sumar dependencias sin una decisión explícita; ver [docs/decisiones.es.md](../decisiones.es.md).)
  - ¿Interesa además una vista web para el móvil (opción G)?
- Para verificar antes de empezar: las versiones actuales de tiny-skia, drm-rs y Slint con linuxkms (¿exige atomic?), `modetest` en el equipo tipo A y `eglinfo` en el tipo B.
- Si se eligiera una opción con GL (no es el caso de la recomendada), habría que instalar Mesa DRI en los equipos que hoy no lo tienen.
