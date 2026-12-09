# Sentinux

Un monitor de terminal ligero y kiosk ambiental para grupos pequeños de servidores Linux, en un único binario estático.

[English](README.md) | **Español**

[![CI](https://github.com/PMolina00/sentinux/actions/workflows/ci.yml/badge.svg)](https://github.com/PMolina00/sentinux/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/PMolina00/sentinux)](https://github.com/PMolina00/sentinux/releases/latest)
[![License: MIT OR Apache-2.0](https://img.shields.io/badge/License-MIT%20OR%20Apache--2.0-blue.svg)](#licencia)
[![Rust 1.99.1](https://img.shields.io/badge/Rust-1.99.1-orange.svg)](rust-toolchain.toml)

Sentinux es un monitor de terminal para grupos pequeños de servidores Linux. Funciona de dos maneras:

- **Kiosk**: un panel a pantalla completa para un monitor físico conectado a un servidor (un monitor de repuesto, una pantalla en un rack), con un salvapantallas ambiental para cuando nadie está mirando.
- **Agente**: un pequeño servicio HTTP en cada uno de los demás servidores, que el kiosk consulta para mostrarlos lado a lado.

Es un único binario estático escrito en Rust ([Ratatui](https://github.com/ratatui/ratatui), [Tokio](https://tokio.rs/)), sin entorno gráfico y sin navegador.

## Para quién es

Para quienes administran unas pocas máquinas en casa o en una oficina pequeña y quieren una pantalla siempre encendida que muestre si todo está bien. Si necesitas métricas a largo plazo, paneles en un navegador o enrutamiento de alertas, herramientas como Prometheus con Grafana o Netdata son más adecuadas.

## Cómo se ve

![Panel de Sentinux](docs/demo/sentinux.gif)

Grabado con [vhs](https://github.com/charmbracelet/vhs) a partir de [`docs/demo/sentinux.tape`](docs/demo/sentinux.tape) y una configuración de demostración neutra; se regenera con [`scripts/demo-gif.sh`](scripts/demo-gif.sh).

Una captura real de 80x24, tomada de la suite de pruebas (la interfaz está disponible en español e inglés):

```text
 SENTINUX  01 LOCAL │ 02 NODO3 │ 03 NODO4 ● │ 04 NODOS │ 05 ASISTENTE  20:18:01
 ● TODO NOMINAL  ▲ 1/2 NODOS  ▲ DATOS -- ───────────────────────────────────────
┏━ SISTEMA ─────────────────────────────────────────────────────────── SYS.01 ━┓
┃CPU ▰▰▰▰▰▰▰▰▰▰▱▱▱▱▱▱▱▱▱▱▱▱▱▱ 42.0%                                            ┃
│CARGA 0.00 0.00 0.00                                                          │
│RAM ▰▰▰▰▰▰▰▰▰▰▰▰▰▰▰▱▱▱▱▱▱▱▱▱ 61.0%                                            │
│USADO 2.00 / 3.00 GB  CACHÉ 0.00 GB                                           │
│● ACTIVO DOCKER 6 activos                                                     │
┗━────────────────────────────────────────────────────────────────────────────━┛
┏━ ALMACENAMIENTO ─────────────────────────────────────────────────────── STO ━┓
┃OS (/)  USADO 43.0 GB / 100.0 GB  LIBRE 57.0 GB                               ┃
│▰▰▰▰▰▰▰▰▰▰▱▱▱▱▱▱▱▱▱▱▱▱▱▱ 43.0%                                                │
┗━────────────────────────────────────────────────────────────────────────────━┛
┏━ NODOS REMOTOS ──────────────────────────────────────────────────────── NOD ━┓
┃ 2  ● EN LÍNEA Nodo3 Server · 0003 ms                                         ┃
│    CPU 42 %  RAM 61 % (2.00 GB / 3.00 GB)  DISCO / 43 %                      │
│ 3  ● FALLO Nodo4 Cloud · sin datos desde el arranque                         │
│    Token inválido o ausente (HTTP 401)                                       │
┗━────────────────────────────────────────────────────────────────────────────━┛
 TAB/1-9  PESTAÑAS   N  IR A   P  PREGUNTAR   C  CONFIG   ?  AYUDA   Q  SALIR
```

Para imprimir tú mismo las pantallas actuales: `cargo test dump_screens -- --ignored --nocapture`.

## Características

- **Panel** del host local: CPU, memoria, discos, red, contenedores Docker, clima y una agenda local. El diseño se adapta desde 80x24 hasta paneles anchos.
- **Nodos remotos**: una pestaña por servidor, una cuadrícula con todos ellos y una vista de pared con dígitos grandes que se pueden leer desde el otro lado de una habitación.
- **Salvapantallas ambiental** tras un período de inactividad: reloj grande, páginas rotativas, desplazamiento de píxeles contra el quemado de pantalla y atenuación de la retroiluminación mediante `/sys/class/backlight`.
- **Alertas** por umbrales y por nodos que dejan de responder, mostradas como un banner que sigue visible en el salvapantallas.
- **Addons**: programas externos en cualquier lenguaje que imprimen JSON (addons de datos) o que toman la pantalla hasta que terminan (addons de vista). El repositorio incluye AdGuard Home, restic, SMART, una vista de demostración y una galería de medios que reproduce archivos con mpv.
- **Editor de configuración** dentro de la aplicación (`c`), con recarga en vivo.
- **Temas**, iconos ASCII o Unicode, y un modo de color para consolas con pocos colores.
- **Scripts de despliegue para flotas** (`deploy/`) con verificación de checksum, firmas minisign opcionales, comprobaciones de salud y reversión automática.

## Instalación

Cada release publica un binario estático para x86_64 y aarch64, un archivo `SHA256SUMS` y una atestación de procedencia de la compilación de GitHub.

### Descargar y verificar (recomendado)

```bash
curl --proto '=https' --tlsv1.2 -fLO https://github.com/PMolina00/sentinux/releases/latest/download/sentinux-linux-x86_64.tar.gz
curl --proto '=https' --tlsv1.2 -fLO https://github.com/PMolina00/sentinux/releases/latest/download/sentinux-linux-x86_64.tar.gz.sha256
sha256sum -c sentinux-linux-x86_64.tar.gz.sha256

# Optional, with the GitHub CLI: proves the file was built by this repository's CI
gh attestation verify sentinux-linux-x86_64.tar.gz --repo PMolina00/sentinux

tar -xzf sentinux-linux-x86_64.tar.gz
cd sentinux
sudo ./install.sh
```

`install.sh` copia el binario a `/opt/sentinux`, crea `config.yaml` y `events.yaml` si no existen, e instala dos unidades de systemd sin habilitarlas. Los addons de ejemplo de `addons.d/` se copian sin el bit de ejecución, de modo que nada se ejecuta hasta que lo actives. También agrega una regla de udev que permite al grupo `video` cambiar el brillo de la pantalla.

### Instalador de una línea

```bash
curl --proto '=https' --tlsv1.2 -fsSL https://raw.githubusercontent.com/PMolina00/sentinux/main/get-sentinux.sh | bash
```

Esto descarga el último release, comprueba su SHA-256 y ejecuta `install.sh` con `sudo`. Ejecuta código descargado como root, así que lee primero [`get-sentinux.sh`](get-sentinux.sh). Define `SENTINUX_VERSION=v0.3.1` para fijar una versión.

### Compilar desde el código fuente

Rust 1.99.1 está fijado en `rust-toolchain.toml`.

```bash
git clone https://github.com/PMolina00/sentinux.git
cd sentinux
cargo build --release
./target/release/sentinux
```

Para un binario estático: `cargo build --release --target x86_64-unknown-linux-musl` (requiere `musl-tools`).

## Configuración mínima

Sentinux lee `config.yaml` del directorio de trabajo, o de la ruta indicada con `--config`. El archivo de este repositorio es un ejemplo comentado; los ajustes que la mayoría de las personas cambian primero son:

```yaml
language: "en"          # "es" or "en"
theme: "sec9"

weather:
  enabled: true         # desactivado por defecto; ver «Privacidad y conexiones salientes»
  city_name: "Greenwich"
  latitude: 51.4779
  longitude: 0.0

remote_nodes:
  enabled: true
  servers:
    - id: "nas"
      name: "NAS"
      address: "http://192.0.2.20:9095"
      token: "the-agent-api-token-of-that-server"
```

La tarjeta de clima está **desactivada por defecto**. Al activarla, Sentinux consulta la API gratuita de [Open-Meteo](https://open-meteo.com/) con las coordenadas configuradas. Esa API es **solo para uso no comercial** (existe un plan comercial; revisa [sus condiciones](https://open-meteo.com/en/terms)) y sus datos están bajo licencia [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/deed.es): la tarjeta muestra la atribución «Weather data: Open-Meteo.com (CC BY 4.0)».

Cuando Sentinux se ejecuta como root, `config.yaml` debe ser de root y no escribible por grupo ni otros; si no, no se carga (puede declarar comandos en `custom_addons`). `install.sh` lo crea con modo 0600.

Ejecuta `sentinux` en una terminal para probarlo. Pulsa `?` para ver la ayuda y `q` para salir.

Para usarlo como kiosk en la consola física, habilita `sentinux.service` (TTY simple) o consulta `deploy/kmscon-kiosk.conf` para kmscon, que muestra más colores y glifos.

## Modo agente

En cada servidor que quieras vigilar:

```yaml
# /opt/sentinux/config.yaml
agent:
  port: 9095
  bind_address: "0.0.0.0"
  api_token: "paste the output of: openssl rand -hex 32"
```

```bash
sudo systemctl enable --now sentinux-agent
curl -s http://127.0.0.1:9095/health
```

Después, agrega el servidor y el mismo token en `remote_nodes.servers` dentro de la configuración del kiosk.

El agente se niega a iniciar cuando escucha en una dirección que no es de loopback sin `api_token`. La API HTTP se describe en [docs/dev/agente-protocolo.es.md](docs/dev/agente-protocolo.es.md).

## Seguridad

- Los tokens viajan en texto claro porque el agente no tiene TLS. Mantén el puerto 9095 cerrado a internet y accesible solo desde el kiosk, idealmente mediante una regla de firewall o una interfaz de VPN (`bind_address`).
- `api_token` da acceso de lectura a las métricas. Las operaciones de escritura (`/api/action`, `/api/ask`) requieren un `write_token` aparte y están deshabilitadas sin él.
- Los addons son programas que Sentinux ejecuta con sus propios privilegios. Instala solo addons que hayas leído, mantén sus directorios con root como propietario y sin permiso de escritura para otros (Sentinux los rechaza en caso contrario), y configura `addons.run_as` con un usuario sin privilegios siempre que sea posible.
- La clave de despliegue que usa `deploy/sentinux-install` equivale a root en cada host, a menos que instales una clave pública de minisign, lo que vuelve obligatorias las firmas.
- `/api/ask` reenvía preguntas a una pasarela de chat en el mismo host. Si esa pasarela da herramientas al modelo (shell, archivos), quien tenga el `write_token` puede dirigirlas: usa un perfil sin herramientas.

El modelo de amenazas está en [SECURITY.es.md](SECURITY.es.md), que es también donde se reportan vulnerabilidades.

## Privacidad y conexiones salientes

Sentinux no envía telemetría ni tiene analítica. Los datos solo salen del equipo en estos casos:

- **Clima** (desactivado por defecto): la latitud y la longitud configuradas van a `api.open-meteo.com` cada `update_interval_sec`, y Open-Meteo ve tu dirección IP (según sus condiciones, guarda los registros del servidor hasta 90 días).
- **Nodos remotos**: el kiosk pide `/api/status` (y `/api/feed`) a los agentes que configures, con sus tokens, por HTTP sin cifrar.
- **Asistente** (`/api/ask`, desactivado por defecto): la pregunta solo va a una URL de loopback. Lo que haga después la pasarela, por ejemplo enviarla a un LLM en la nube, depende de ella.
- **Tarjeta de red**: una medición de latencia hacia `network.ping_target` (`1.1.1.1` en el ejemplo).
- **Addons**: son programas arbitrarios que eliges tú; pueden conectarse adonde sus autores hayan decidido.

## Addons

Un addon de datos es cualquier ejecutable que imprime un objeto JSON:

```json
{"api": 1, "title": "UPS", "status": "ok",
 "metrics": [{"label": "Battery", "value": "100 %", "status": "ok"}]}
```

Se describe mediante un manifiesto `addon.yaml` y se habilita por host en `/etc/sentinux/addons.enabled.d/`. El contrato completo, incluidos los addons de vista y las alertas, está en [ADDONS_GUIDE.es.md](ADDONS_GUIDE.es.md).

## Teclas

| Tecla | Acción |
|---|---|
| `q` o `Esc` | Salir, tras una confirmación (`ui.confirm_quit`, `ui.allow_quit`) |
| `Tab`, `Shift+Tab`, `←`, `→` | Pestaña siguiente o anterior |
| `1`..`9`, `0` | Ir a una pestaña (`0` es la décima) |
| `n` + inicial | Ir a la pestaña cuyo nombre empieza con esa letra |
| `w` | Vista de pared |
| `L` o `F2` | Historial de avisos, acciones y alertas |
| `c` | Editor de configuración (`s` guarda y aplica) |
| `p` o `/` | Preguntar al asistente, cuando está habilitado |
| `s` o `Space` | Salvapantallas |
| `+` / `-` | Brillo |
| `?` o `F1` | Ayuda |

## Despliegue en varios hosts

`deploy/sentinux-deploy` compila los binarios estáticos, los empaqueta con un manifiesto y los instala en los hosts listados en `deploy/hosts.yaml` mediante una clave SSH restringida. El lado del servidor (`deploy/sentinux-install`) verifica el paquete, conserva los releases anteriores y revierte si falla la comprobación de salud. Empieza por [deploy/INSTALAR-LADO-SERVIDOR.es.md](deploy/INSTALAR-LADO-SERVIDOR.es.md).

Nota: el vocabulario de línea de comandos de `deploy/` (opciones como `--salida` o `--nodos`, subcomandos como `limpiar`) y algunos nombres de archivo (`INSTALAR-LADO-SERVIDOR.md`, `retirar`, `retirados/`) están en español a propósito, porque forman parte de instalaciones ya desplegadas. Sus mensajes de salida están en inglés.

## Documentación

Cada documento existe en inglés (`X.md`) y en español (`X.es.md`); cada archivo enlaza a su equivalente al principio.

- [ARCHITECTURE.es.md](ARCHITECTURE.es.md): diseño interno.
- [ADDONS_GUIDE.es.md](ADDONS_GUIDE.es.md): cómo escribir addons.
- [docs/dev/](docs/dev/): notas para desarrolladores sobre el protocolo del agente, los addons y el addon galeria.
- [docs/decisiones.es.md](docs/decisiones.es.md): decisiones de diseño y sus motivos.
- [ROADMAP.es.md](ROADMAP.es.md) y [CHANGELOG.es.md](CHANGELOG.es.md).

## Estado del proyecto

La versión 0.3.1 es la primera versión pública. Sentinux lo mantiene una sola persona y se ha usado a diario en unas pocas máquinas x86_64 y aarch64 con Debian y Ubuntu. Espera algunas asperezas.

Limitaciones conocidas:

- **El agente habla HTTP sin cifrar.** No hay TLS. Úsalo solo en una LAN de confianza o a través de una VPN como WireGuard o Tailscale. Consulta [Seguridad](#seguridad).
- **El kiosk normalmente se ejecuta como root** (necesita la consola, la retroiluminación y el socket de Docker), y los addons también, a menos que configures `addons.run_as`.
- Solo Linux. La CI compila y prueba en Linux x86_64; otros sistemas no están soportados.
- Los addons de `kind: action` no están implementados.
- La pestaña Asistente necesita dos cosas que este repositorio no proporciona: un feed JSON que generes tú mismo y una pasarela de chat compatible con OpenAI en el nodo que lo sirve.

## Contribuir

Los reportes de errores, los addons y los pull requests son bienvenidos. Lee primero [CONTRIBUTING.es.md](CONTRIBUTING.es.md) y el [código de conducta](CODE_OF_CONDUCT.es.md). En resumen:

- Todo cambio, también los del mantenedor, entra por pull request y necesita la aprobación del dueño (`.github/CODEOWNERS`). La CI debe estar en verde: fmt, clippy, tests, cargo-deny y el escaneo de secretos.
- Cada commit lleva la firma [DCO](https://developercertificate.org/) (`git commit -s`); la CI lo comprueba.
- Abre un issue antes de cambios grandes y limita cada pull request a un cambio.

## Política de IA

Se permite usar herramientas de IA, con estas condiciones:

- **Decláralo.** La plantilla del pull request pregunta si se usó IA, con qué herramienta y en qué partes. Los commits con código sustancial generado por IA deberían llevar el trailer `Assisted-by: <herramienta> (<modelo>)`.
- **Respondes del cambio.** Quien abre el pull request es su autor: debe entender cada línea, poder explicarla en la revisión y haber ejecutado las comprobaciones y probado el cambio. «Lo escribió la IA» no es una respuesta.
- **La firma es tuya.** Una IA no puede firmar el DCO por ti; al firmar certificas que tienes derecho a aportar el código bajo las licencias del proyecto.
- No pegues secretos, tokens ni datos reales de tus hosts en herramientas de IA. Los aportes de IA sin revisar, sin probar o fuera de alcance pueden cerrarse sin una revisión detallada.

Sentinux se desarrolló con asistencia de IA (Claude Code). El autor lo diseñó, revisó y probó, y sigue siendo su responsable.

## Licencia

Sentinux tiene doble licencia **MIT OR Apache-2.0**: puedes usarlo bajo cualquiera de las dos, a tu elección. (GitHub muestra una sola licencia en un repositorio con doble licencia; la expresión SPDX en `Cargo.toml` es `MIT OR Apache-2.0`.)

A tu elección, bajo cualquiera de estas dos licencias:

- Apache License, Version 2.0 ([LICENSE-APACHE](LICENSE-APACHE) o <https://www.apache.org/licenses/LICENSE-2.0>)
- Licencia MIT ([LICENSE-MIT](LICENSE-MIT) o <https://opensource.org/licenses/MIT>)

Salvo que indiques expresamente lo contrario, toda contribución que envíes para incluirla en
Sentinux, según la definición de la licencia Apache-2.0, queda bajo esta doble licencia, sin
términos ni condiciones adicionales.

Los paquetes de release incluyen `THIRD-PARTY-LICENSES.md` con los avisos de las dependencias
compiladas en el binario.

## Marcas

Linux® is the registered trademark of Linus Torvalds in the U.S. and other countries (Linux® es
una marca registrada de Linus Torvalds en EE. UU. y otros países). Sentinux es un proyecto
independiente y no está afiliado, respaldado ni patrocinado por la Linux Foundation, Open-Meteo,
Docker, AdGuard, Google, OpenClaw ni ninguna otra empresa o proyecto que se nombre en este
repositorio; esos nombres solo se usan para describir compatibilidad. Los temas `mocha` y `nord`
usan las paletas de [Catppuccin](https://github.com/catppuccin/catppuccin) y
[Nord](https://www.nordtheme.com/) (MIT).
