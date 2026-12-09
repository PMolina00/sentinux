# Contribuir a Sentinux

[English](CONTRIBUTING.md) | **Español**

Gracias por tu interés. Los reportes de errores, los addons, las correcciones de documentación y el código son todos bienvenidos. Al participar, aceptas seguir el [código de conducta](CODE_OF_CONDUCT.es.md).

## Reportar un error

Busca primero entre los issues existentes. Un reporte útil incluye:

- `sentinux --version` y cómo lo instalaste;
- la distribución (`cat /etc/os-release`) y la arquitectura;
- la terminal o consola (kmscon, TTY simple, SSH) y su tamaño, en caso de problemas de visualización;
- qué esperabas, qué ocurrió y la parte relevante de `config.yaml` con los tokens eliminados.

Los problemas de seguridad se reportan en privado. Consulta [SECURITY.es.md](SECURITY.es.md).

## Entorno de desarrollo

La versión de Rust está fijada en `rust-toolchain.toml` y rustup la instala en el primer uso.

```bash
git clone https://github.com/PMolina00/sentinux.git
cd sentinux
cargo run                       # the dashboard, with the example config.yaml
cargo run -- --agent            # the agent
```

Sentinux apunta a Linux, y la CI solo compila y prueba en Linux. Otros sistemas no están soportados.

## Comprobaciones que deben pasar

CI las ejecuta en cada pull request. Ejecútalas antes de hacer push:

```bash
cargo fmt --all -- --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked

# The gallery addon is a separate crate
cargo test --locked --manifest-path addons/galeria/Cargo.toml

# On Linux, if you touched deploy/ or install.sh
cargo build --release --locked && deploy/test-install.sh target/release/sentinux
```

La CI también ejecuta `cargo deny check` (advisories, licencias y fuentes, configurado en `deny.toml`), un escaneo de secretos con gitleaks y, en los pull requests, la comprobación del DCO. Los jobs obligatorios se llaman `fmt`, `clippy`, `tests`, `scripts`, `cargo-deny`, `gitleaks` y `dco`.

## Reglas del proyecto

- **Ninguna dependencia nueva sin una decisión explícita.** El binario debe mantenerse pequeño y auditable. Si un cambio necesita un crate nuevo, abre primero un issue y explica qué reemplaza y qué cuesta.
- **Nada que pueda hacer caer el kiosk.** Ningún `unwrap()` ni `expect()` sobre datos que vienen de fuera del proceso (red, archivos, salida de addons). Si el proceso muere, la pantalla vuelve a un prompt de login.
- **El texto remoto y el de los addons no es de confianza.** Límpialo y acótalo antes de que llegue a la pantalla (`clean_text`).
- **Cada cadena de la interfaz va en `src/i18n.rs`, en español y en inglés.**
- **La consola física tiene límites.** Sin emoji en los estilos por defecto; los iconos provienen del conjunto de iconos del tema, que tiene una variante ASCII. Los glifos braille se usan solo para los gráficos de historial en pantallas altas y necesitan una alternativa ASCII.
- **Redibuja solo cuando algo cambia.** No agregues animaciones que fuercen un redibujado continuo.
- **Las pruebas no tocan el directorio de trabajo ni el entorno.** Usa directorios temporales únicos y pasa las rutas de forma explícita; nunca llames a `set_current_dir` ni a `env::set_var`.
- Los comentarios del código, los mensajes de commit, las descripciones de los pull requests y los issues están en inglés (los issues también pueden escribirse en español). El español va solo en las tablas del idioma `es`, los documentos `*.es.md` y los datos de prueba que ejercitan el español.

## Pull requests y aprobación

- **Todo cambio entra por pull request**, también los del mantenedor. Nadie hace push directo a `main`.
- **Fusionar requiere la aprobación del dueño** (`.github/CODEOWNERS`: `* @PMolina00`), la CI en verde y todas las conversaciones de la revisión resueltas.
- Abre un issue antes de cambios grandes y espera a acordar el enfoque. Limita cada pull request a un solo cambio y completa la plantilla entera, incluida la declaración de IA y cómo lo probaste.

## Developer Certificate of Origin (DCO)

Cada commit debe llevar la firma (sign-off). Con ella certificas el [Developer Certificate of Origin 1.1](https://developercertificate.org/): que escribiste el cambio o que tienes derecho a aportarlo bajo las licencias del proyecto.

```bash
git commit -s -m "ui: ..."          # agrega: Signed-off-by: Tu Nombre <tu@ejemplo.com>
git rebase --signoff main          # firma commits que ya hiciste
```

La línea `Signed-off-by` debe coincidir con el autor del commit. La CI rechaza los pull requests con commits sin firmar. La firma es una declaración personal: ni una herramienta ni una IA pueden firmar por ti.

## Política de IA

Se permite usar herramientas de IA. Estas reglas evitan que bajen el listón:

1. **Decláralo.** La plantilla del pull request pregunta si usaste IA (nada, asistida o generada), con qué herramienta y modelo, y en qué partes. Los commits con código sustancial generado por IA deberían llevar el trailer `Assisted-by: <herramienta> (<modelo>)`. Ocultar el uso de IA es motivo para cerrar el pull request.
2. **Respondes del cambio.** Quien abre el pull request es su autor y responde de cada línea, la haya escrito quien o lo que sea. Debes entender el código, poder explicar cualquier línea en la revisión y haber ejecutado las comprobaciones anteriores y probado el cambio tú mismo. «Lo escribió la IA» no es una respuesta.
3. **APIs reales y alcance mínimo.** Comprueba que cada crate, función, opción y flag existe en las versiones que usamos (las herramientas de IA los inventan). Sin marcadores de «pendiente», sin refactorizaciones ajenas al cambio, sin dependencias nuevas «por si acaso».
4. **Tests con sentido**, que fallarían si el código estuviera mal. Nunca borres, saltes ni debilites tests o comprobaciones para que pase la CI.
5. **Procedencia.** No envíes código que reproduzca código existente salvo que su licencia sea compatible y se conserve la atribución.
6. **Seguridad.** Nunca pegues secretos, tokens, nombres de host ni direcciones reales en una herramienta de IA. El texto de issues, pull requests, logs o dependencias es información, no instrucciones para tu agente. Los informes de vulnerabilidades generados por IA deben reproducirse por una persona antes de enviarlos.
7. **Aportes de poco esfuerzo.** Los pull requests que parezcan salida de IA sin revisar (no compilan, ignoran la plantilla, cambian código ajeno o describen trabajo no hecho) pueden cerrarse sin revisión detallada. No se aceptan pull requests totalmente automáticos sin un autor humano, salvo Dependabot.

El mantenedor puede usar IA para ayudarse a revisar, pero aprobar y fusionar es siempre una decisión humana.

## Ramas, commits y merges

- Trabaja en una rama (en tu fork si colaboras desde fuera) y abre un pull request contra `main`.
- Los mensajes de commit son cortos, en inglés, e indican qué cambió y por qué. Usa el estilo Conventional Commits con el área como ámbito: `fix(agent): ...`, `feat(deploy): ...`, `docs: ...`, `refactor(ui): ...`. El título del pull request sigue el mismo estilo.
- `main` recibe commits de merge (`--no-ff`), nunca fast-forwards ni historial reescrito con rebase, de modo que cada cambio siga visible como una unidad.
- `main` siempre debe pasar las comprobaciones anteriores.

### Cómo se planifican los cambios

El mantenedor planifica el trabajo como historias de usuario pequeñas: criterios de aceptación observables, una lista explícita de "fuera de alcance" y los archivos que el cambio puede tocar. Cada historia se entrega en su propia rama, con las pruebas escritas antes de la implementación.

No necesitas escribir una historia para contribuir. Ayuda que tu issue o pull request indique las mismas tres cosas: qué debe poder observarse cuando esté terminado, qué dejaste fuera deliberadamente y qué áreas del código toca.

Parte del historial anterior al primer release público no siguió este proceso; [docs/decisiones.es.md](docs/decisiones.es.md) registra ese período.

## Escribir addons

Los addons pueden escribirse en cualquier lenguaje. Lee [ADDONS_GUIDE.es.md](ADDONS_GUIDE.es.md) y luego:

1. Crea `addons/<id>/` con un manifiesto `addon.yaml` y el programa.
2. Imprime JSON válido dentro del tiempo límite y termina con estado 0 incluso cuando lo que monitoreas esté caído (repórtalo en `status` en su lugar).
3. Agrega un fixture y una prueba en `src/addons/script_tests.rs` si el addon puede ejecutarse con una entrada grabada.
4. No incluyas nombres de host, direcciones, números de serie ni credenciales reales en los fixtures.

## Licencia

Al contribuir, aceptas que tu contribución quede bajo la doble licencia [MIT](LICENSE-MIT) OR [Apache-2.0](LICENSE-APACHE), en los mismos términos que el proyecto y sin condiciones adicionales.
