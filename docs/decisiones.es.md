# Decisiones de diseño

[English](decisiones.md) | **Español**

Este documento reúne las decisiones de diseño de Sentinux que más condicionan el código, con su contexto y sus consecuencias. Es un registro liviano, al estilo ADR: no pretende ser exhaustivo y se amplía cuando una decisión nueva afecta a quien contribuye. Las fechas salen del historial del proyecto y de las notas de diseño; cuando una decisión no tiene fecha precisa, se omite. Las cifras de consumo en hardware ajeno al proyecto son estimaciones, no mediciones.

## TUI en terminal en lugar de navegador o entorno gráfico

**Contexto.** Sentinux está pensado para pantallas físicas conectadas a servidores pequeños y viejos (un monitor sobrante, un panel en un rack), sin escritorio ni navegador instalados. El objetivo es usar menos de 15 MB de RAM y casi nada de CPU.

**Decisión.** La interfaz es una aplicación de terminal ([Ratatui](https://github.com/ratatui/ratatui) y crossterm) que corre en la consola física (por ejemplo con kmscon) o en cualquier terminal. No hay servidor web ni navegador en el camino.

**Consecuencias.**
- Funciona por SSH, en una TTY o en un kiosk, con el mismo código.
- La interfaz queda limitada por lo que una consola puede dibujar (ver "Restricciones de la consola física").
- Un navegador en modo kiosk se evaluó y se descartó para el panel: en un procesador Atom antiguo se estima entre 150 y 600 MB de RAM. Una vista web sigue siendo razonable como vista remota (móvil o PC), no como pantalla del servidor.
- La posible evolución a un modo gráfico propio, sin navegador, está estudiada en [docs/dev/modo-grafico.es.md](dev/modo-grafico.es.md); no está implementada.

## Binario estático musl

**Contexto.** Los servidores a monitorear mezclan distribuciones y versiones (Debian, Ubuntu, Alpine, Arch) y arquitecturas (x86_64 y aarch64). Un binario enlazado contra glibc falla en cuanto la versión de la biblioteca no coincide.

**Decisión.** Los binarios de release se compilan contra `x86_64-unknown-linux-musl` y `aarch64-unknown-linux-musl`, sin dependencias dinámicas. (Septiembre de 2026, ya en las primeras versiones.)

**Consecuencias.**
- Un mismo archivo corre en cualquier distribución Linux moderna.
- No se pueden cargar bibliotecas dinámicas: por eso los addons son procesos externos (ver más abajo) y un frontend gráfico que dependa de SDL o de GL queda fuera de lo razonable.
- Compilar para aarch64 desde x86_64 requiere un enlazador cruzado; CI compila ambos destinos.

## Un solo binario para kiosk y agente

**Contexto.** Hay dos papeles: el kiosk (la pantalla) y el agente (un servicio HTTP en cada servidor que se quiere ver). Mantenerlos como programas separados duplicaría los colectores de métricas y el modelo de datos.

**Decisión.** Es un único ejecutable. Sin argumentos arranca el kiosk; con `--agent` arranca el agente. Los colectores, los modelos y el esquema de configuración son los mismos. (Septiembre de 2026.)

**Consecuencias.**
- Todos los nodos llevan el mismo paquete y la misma versión; qué papel cumple cada uno lo decide su configuración.
- El agente hereda dependencias que solo necesita el kiosk (y al revés). A cambio, el despliegue es un solo artefacto.
- Los datos que muestra el kiosk de otro nodo son exactamente los que produce el agente, lo que simplifica los tests de contrato.

## HTTP plano con token bearer; por qué todavía no hay TLS

**Contexto.** El agente se consulta desde el kiosk dentro de una red doméstica o de oficina. En la versión 0.2.0 (2026-10-25) se agregó autenticación con token bearer, pero el tráfico sigue siendo HTTP sin cifrar. La revisión del 2026-11-10 marcó esto como un riesgo conocido: el token de lectura viaja en claro por la red local.

**Decisión.** Se acepta el riesgo por ahora. Los agentes deben quedar en una red de confianza o detrás de una VPN, y el puerto no se expone a internet. No se implementa TLS en el binario todavía. Las dos alternativas consideradas son: (1) correr los agentes sobre una VPN como WireGuard, y (2) TLS opcional con un certificado propio; el esfuerzo estimado es alto.

**Consecuencias.**
- Quien necesite cifrado hoy debe poner el agente detrás de una VPN o de un túnel (`agent.bind_address` permite atarlo a la interfaz de la VPN).
- Desde 0.3.0 el agente se niega a arrancar si escucha en una dirección que no es loopback y no tiene `agent.api_token` (existe `agent.allow_insecure_no_token`, bajo la responsabilidad de quien lo use).
- Un atacante en la misma red que pueda leer el tráfico puede reutilizar el token de lectura. Por eso el token de escritura se trata aparte (ver la decisión siguiente).
- Queda en el [ROADMAP](../ROADMAP.es.md) como tema bajo estudio.

## Dos tokens: lectura y escritura

**Contexto.** El agente expone dos clases de operaciones: leer métricas y feed, y dos rutas POST (`/api/action` y `/api/ask`) que el asistente del kiosk usa. Un token único dejaría que quien solo puede leer también escriba.

**Decisión.** `agent.api_token` da acceso de lectura. Las rutas POST requieren un `write_token` distinto y están deshabilitadas si no existe. (2026-10-26.) Además:
- `/api/action` solo acepta `ack` y `done` con un identificador validado, y se limita a anotar una línea en un archivo; el agente no ejecuta nada.
- `/api/ask` solo reenvía a una URL de loopback, sin redirecciones ni proxy, con tope de tamaño y de frecuencia.
- Los POST se limitan por IP antes de comprobar el token, para frenar los intentos de adivinar el de escritura.

**Consecuencias.**
- El token de escritura debería circular solo por un canal cifrado (una VPN).
- La superficie de ataque del agente queda acotada: no hay forma de que una petición HTTP lance comandos.

## Protocolo versionado

**Contexto.** Los nodos de una flota no se actualizan todos a la vez. Hasta la versión 0.2.x `/api/status` no declaraba versión: un campo nuevo sin valor por defecto habría hecho que un kiosk nuevo mostrara errores de JSON frente a agentes viejos.

**Decisión.** `/api/status` incluye `protocol` y `agent_version`, existe `GET /api/version` y las respuestas llevan la cabecera `X-Sentinux-Protocol`. Los campos nuevos se agregan con `#[serde(default)]` y hay tests de contrato con respuestas congeladas de versiones anteriores. El kiosk muestra un aviso discreto si el agente tiene otro protocolo o versión. (2026-11-09.)

**Consecuencias.**
- Se toleran flotas con versiones mezcladas; un agente anterior al versionado siempre avisará "sin versión de protocolo" hasta actualizarlo, y eso es lo esperado.
- Los campos opcionales (por ejemplo `addons`) se pueden añadir sin subir `protocol`; un cambio incompatible sí lo sube.
- Cada cambio del modelo exige pensar en la compatibilidad hacia atrás y mantener los fixtures.

## Addons como programas externos con manifiesto y contrato JSON

**Contexto.** El núcleo no debería conocer servicios concretos (un gestor de copias, un servidor de medios), y Rust no tiene una ABI estable para bibliotecas dinámicas, además de que el binario es estático.

**Decisión.** Un addon es un programa externo, en cualquier lenguaje, descrito por un manifiesto `addon.yaml` (`id`, `api`, `kind`, `command` como lista sin shell, intervalo, tiempo máximo, tamaño máximo de salida, variables de entorno permitidas, binarios requeridos). Los de tipo `data` imprimen un único objeto JSON por la salida estándar. Todos los nodos llevan el mismo catálogo de addons; qué addon está activo en cada host lo decide ese host, en `/etc/sentinux/addons.enabled.d/`, y el despliegue no lo modifica. El manifiesto es YAML para no sumar una biblioteca de TOML. (2026-11-09.)

**Consecuencias.**
- Sin carpetas ni manifiestos, el comportamiento es idéntico al de antes de los addons.
- El agente publica en `/api/status` los addons de datos de su host, de modo que el kiosk los muestra en la vista del nodo remoto.
- Se mantiene un modo legado (scripts sueltos en `addons.d/`) con controles más estrictos; los manifiestos tienen prioridad sobre él. El agente nunca ejecuta `addons.d/`.
- Escribir un addon no requiere recompilar Sentinux.

## Addons de vista que toman la terminal

**Contexto.** Algunas funciones (un explorador de archivos, una galería que reproduce video) necesitan la pantalla completa y un teclado propio, y no encajan en una tarjeta de datos.

**Decisión.** Un addon `kind: view` se activa con una tecla. El kiosk pausa el lector de teclado y el dibujo, sale de la pantalla alternativa, lanza el programa con la terminal heredada en su propio grupo de procesos, y al terminar restaura la pantalla y fuerza un redibujado completo. Las teclas del núcleo están reservadas y un test impide que una tecla nueva choque con un addon. (2026-11-09.)

**Consecuencias.**
- Mientras la vista está abierta, los colectores siguen trabajando en segundo plano.
- Las alertas críticas que lleguen en ese lapso no se pueden dibujar hasta que la vista termine.
- El traspaso de la terminal está cubierto por tests, pero sigue pendiente de validar en una consola física real; el tipo `kind: action` (acción con confirmación, sin ceder la pantalla) está diseñado y no implementado.

## Ejecución acotada de los addons

**Contexto.** El kiosk suele correr con privilegios altos. Antes, cualquier archivo de la carpeta de addons se ejecutaba, un script colgado bloqueaba la pantalla y su salida podía inyectar secuencias de escape en la terminal.

**Decisión.** Todo addon se ejecuta con límites: tiempo máximo por addon, que al vencer mata el grupo de procesos entero; `kill_on_drop`; entrada estándar nula; tope de salida (16 KiB por defecto); concurrencia limitada; entorno limpio con una lista blanca de variables; todo texto devuelto se sanea antes de llegar a la pantalla. Los scripts legados deben tener el bit de ejecución y no ser escribibles por grupo u otros. Se puede indicar `run_as` para ejecutar un addon con un usuario sin privilegios, y límites de recursos por addon. (2026-11-09 y 2026-11-10.)

**Consecuencias.**
- Un addon roto afecta solo a su propia tarjeta.
- Los addons que dependen del entorno heredado deben pedir esas variables en el manifiesto.
- Los límites de memoria por `RLIMIT_AS` pueden romper runtimes que reservan mucha memoria virtual (Go, JVM); se ajustan o se desactivan por addon.
- Un addon que se desprenda de su grupo de procesos (por ejemplo con `setsid`) puede sobrevivir al tiempo máximo; es una limitación conocida.

## No sumar dependencias sin una decisión explícita

**Contexto.** Se quiere un binario pequeño y auditable, y cada dependencia es superficie de ataque y de mantenimiento.

**Decisión.** Toda dependencia nueva requiere abrir un issue y explicar qué reemplaza y qué cuesta. Por eso, por ejemplo, el manifiesto de addons es YAML (ya se usa `serde_yaml`) y la lectura de argumentos es propia. CI revisa avisos de seguridad, licencias y orígenes con `cargo deny`.

**Consecuencias.**
- Algunas funciones se escriben a mano en lugar de importar una biblioteca.
- La dependencia `serde_yaml` figura como sin mantenimiento en un aviso de seguridad (RUSTSEC-2024-0449); se aceptó explícitamente en `deny.toml` porque solo se leen archivos de configuración locales, y su reemplazo está pendiente.

## Colectores en tareas propias

**Contexto.** En las primeras versiones el bucle principal esperaba a la red y a los subprocesos: con un nodo caído o un montaje de red colgado, la pantalla se congelaba durante segundos y las teclas se acumulaban.

**Decisión.** Cada colector (sistema, red, discos, clima, calendario, nodos remotos, addons, feed) corre en su propia tarea y entrega resultados por un canal. El bucle principal solo aplica resultados y dibuja. Los temporizadores saltan los ticks perdidos en lugar de acumularlos, un colector no lanza otra medición mientras la anterior no fue aplicada, y los montajes que no responden se marcan como colgados sin lanzar más hilos. El primer cuadro se dibuja de inmediato, con el estado vacío. (2026-11-09.)

**Consecuencias.**
- La interfaz sigue respondiendo con nodos caídos, discos colgados o addons lentos.
- Los datos llegan con un orden y una latencia propios; el estado debe tolerar datos viejos (se marcan como obsoletos).
- Probar el bucle requiere reloj pausado y colectores falsos.

## Redibujar solo ante cambios

**Contexto.** En equipos modestos un redibujado continuo cuesta CPU y no aporta nada si nada cambió.

**Decisión.** El dibujo no es un bucle de cuadros por segundo: ocurre ante datos nuevos, pulsaciones, cambios de tamaño y el cambio de segundo del reloj. Hay un perfil `ui.low_power` con intervalos más largos.

**Consecuencias.**
- No se agregan animaciones que fuercen un redibujado continuo, salvo mientras se espera una respuesta del asistente.
- La actualización de procesos se espacia (cada pocos segundos) porque es la parte más cara de la recolección.

## Restricciones de la consola física

**Contexto.** La consola de texto de un servidor (kmscon o la TTY del kernel) tiene fuentes limitadas: no hay emoji, y algunos glifos se dibujan como rombos o no existen. En 2026-09-13 se corrigieron glifos que se veían mal y en 0.1.1 (2026-10-25) se reemplazaron los emoji por iconos de estado.

**Decisión.** Los estilos por defecto no usan emoji; los iconos salen del juego de iconos del tema, que tiene variante ASCII (`icon_style: ascii`). Los glifos braille se limitan al historial de las tarjetas en pantallas altas y tienen alternativa ASCII. El estado importante no depende solo del color: los medidores avisan con palabras (ALTO, LÍMITE) y las lámparas de estado tienen texto fijo. Existe un perfil `ui.display: vga_ruidoso` con decoración mínima y más contraste para pantallas pobres.

**Consecuencias.**
- Los tests de render comprueban tamaños concretos de pantalla (80x24, 120x40 y 227x54).
- Cualquier símbolo nuevo debe revisarse en una consola real, no solo en un emulador de terminal.

## Despliegue con paquete, manifiesto, rollback por salud y firma opcional

**Contexto.** Copiar el binario a mano deja copias sueltas con nombres inconsistentes y no permite saber qué versión corre cada servidor. Una clave de despliegue que ejecuta cosas como root es, por sí sola, una puerta de entrada.

**Decisión.** El despliegue se hace con un paquete (binario, addons, un manifiesto de versión y sumas de verificación) que instala un script del lado del servidor (`deploy/sentinux-install`). Este verifica la suma, guarda las versiones anteriores, reinicia el servicio y, si la comprobación de salud falla, vuelve a la versión previa. Un script de orquestación (`deploy/sentinux-deploy`) lee la lista de hosts, compila para cada arquitectura y puede desplegar primero a un nodo canario. Las firmas con minisign son opcionales; con una clave pública instalada pasan a ser obligatorias. Un verificador de deriva (`sentinux-drift-check`) compara la versión que corre cada agente. (2026-11-09.)

**Consecuencias.**
- `--version` incluye el commit (`0.3.0+<sha12>`), de modo que se sabe qué corre en cada nodo.
- Sin firma, la clave de despliegue equivale a acceso root en cada host; por eso se documenta la firma y una clave restringida.
- Los archivos de configuración propios de cada host no los toca el despliegue, salvo los marcados explícitamente como gestionados.

## Textos remotos no confiables

**Contexto.** El kiosk muestra texto que viene de otros procesos y otras máquinas: agentes remotos, el feed del asistente, la salida de addons. Un agente falso o comprometido podría mandar secuencias de escape o respuestas gigantes.

**Decisión.** Todo texto externo se limpia de caracteres de control y se acota antes de llegar a la pantalla (`clean_text`). Las respuestas de los agentes y del feed se limitan a 256 KB. Nunca hay `unwrap()` ni `expect()` sobre datos que vengan de fuera del proceso: si el proceso del kiosk muere, la pantalla vuelve al inicio de sesión.

**Consecuencias.**
- Los nombres de procesos y de nodos se recortan por ancho de celda y por grafema, no por bytes.
- Todo parser nuevo debe tratar la entrada como hostil.

## Internacionalización: español e inglés

**Contexto.** El proyecto nació en español y se publica para una comunidad más amplia. La interfaz bilingüe existe desde septiembre de 2026.

**Decisión.** Todo texto de la interfaz vive en `src/i18n.rs`, en español y en inglés; no hay cadenas sueltas en las vistas. La documentación pública se publica en los dos idiomas. Los comentarios de código y los mensajes de commit están en español.

**Consecuencias.**
- Cada cambio de interfaz toca el catálogo de textos.
- Si una traducción de la documentación difiere de su original, el español es la fuente.

## Sobre el proceso de desarrollo y el historial

El proyecto se planifica con historias de usuario chicas, cada una con un identificador `SNX-NNN`: criterios de aceptación observables, una lista de lo que queda fuera de alcance y los archivos que se permite tocar. Los tests de aceptación se escriben antes de implementar, cada historia se entrega en su propia rama y se integra con un merge `--no-ff`, de modo que cada cambio queda visible como una unidad.

Ese proceso completo se siguió solo en las primeras historias: SNX-001 a SNX-003 (fines de octubre de 2026). Después, entre fines de octubre y el 10 de noviembre de 2026, una revisión completa del proyecto se resolvió por fases de trabajo organizadas por área (núcleo, agente, despliegue, addons e interfaz). Esos cambios se integraron con commits que no llevan identificador de historia, y no existen historias retroactivas para ellos: este documento no inventa números que no existieron.

Por eso el repositorio público empieza con un historial nuevo, en la versión 0.3.1, sobre el árbol ya revisado para su publicación. El historial anterior se conserva en privado.

De aquí en adelante, los cambios siguen las convenciones de [CONTRIBUTING.es.md](../CONTRIBUTING.es.md): ramas y pull requests contra `main`, merges `--no-ff`, el identificador de la historia al comienzo del asunto cuando la hay y, si no, el área como prefijo (`agente:`, `deploy:`, `ui:`, `docs:`).
