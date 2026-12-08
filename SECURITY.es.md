# Política de seguridad

[English](SECURITY.md) | **Español**

## Versiones compatibles

Solo el último release recibe correcciones de seguridad. Sentinux lo mantiene una sola persona, por lo que no hay ramas de soporte a largo plazo.

| Versión | Compatible |
|---|---|
| 0.3.x | Sí |
| anteriores | No |

## Reportar una vulnerabilidad

Por favor, no abras un issue público por un problema de seguridad.

Usa en su lugar el reporte privado de GitHub: en la página del repositorio, abre **Security** y luego **Report a vulnerability**. El reporte queda en privado entre tú y el mantenedor.

Incluye, en la medida de lo posible:

- la versión (`sentinux --version`) y cómo se instaló;
- si afecta al kiosk, al agente, a un addon o a los scripts de despliegue;
- los pasos para reproducirlo, o una prueba de concepto;
- qué gana un atacante y desde dónde (el mismo host, la misma red, internet).

Puedes esperar una primera respuesta en un plazo de siete días. Si el reporte se confirma, la corrección se publica en un nuevo release y se te da el crédito del reporte, salvo que prefieras lo contrario.

## Modelo de amenazas

Estos son límites de diseño, no vulnerabilidades, pero deciden cómo desplegar Sentinux con seguridad.

**Qué supone Sentinux**

- Las máquinas que vigila y la red entre ellas son tuyas. El agente está pensado para una **LAN
  de confianza o una VPN** (WireGuard, Tailscale...), nunca para internet abierto.
- Quien tiene acceso físico a la pantalla y el teclado de un kiosk es de confianza, o el kiosk
  está en un lugar que controlas.
- Los addons y `config.yaml` los escribe el administrador, no los usuarios de la máquina.

**Red: agente HTTP sin cifrar**

- El agente usa **HTTP sin TLS**. Los tokens, las métricas y las preguntas al asistente viajan en
  claro: cualquiera en el mismo segmento de red (por ejemplo con ARP spoofing) puede leerlos y
  reutilizar los tokens. Mantén el puerto 9095 cerrado a internet, restríngelo con un firewall o
  una interfaz de VPN (`bind_address`), o pon delante un proxy inverso con TLS.
- El agente **se niega a iniciar** en una dirección que no es de loopback sin `agent.api_token`.
  La opción `agent.allow_insecure_no_token` existe para emergencias y no se recomienda.
- **Dos tokens.** `api_token` permite leer. `write_token` permite `POST /api/action` y
  `POST /api/ask`; sin él, esas rutas responden 403. Usa valores largos y aleatorios
  (`openssl rand -hex 32`) y distintos entre sí.

**El agente se ejecuta como root**

- `sentinux-agent.service` corre como `root` con un conjunto de capacidades reducido
  (`CAP_DAC_READ_SEARCH`, `CAP_DAC_OVERRIDE`, `CAP_SYS_PTRACE`, `CAP_KILL`, `CAP_SETUID`,
  `CAP_SETGID`, `CAP_SYS_RAWIO`) y el aislamiento de systemd (`ProtectSystem=strict`,
  `ProtectHome=read-only`, `PrivateTmp`, filtro de llamadas al sistema...). Necesita esos
  permisos para leer datos SMART, otros procesos y el socket de Docker. Un fallo en el parser
  HTTP o en un addon correría con esos privilegios: el código previo a la autenticación es mínimo
  (solo cabeceras, sin JSON).
- Los addons heredan los privilegios del proceso salvo que `addons.run_as` indique un usuario sin
  privilegios. Sentinux rechaza los addons y los directorios de addons con permiso de escritura
  para el grupo u otros, o cuyo propietario no sea root ni el usuario con el que se ejecuta.
- `config.yaml` puede contener tokens y declara comandos (`custom_addons`). Cuando Sentinux se
  ejecuta como root, no carga un `config.yaml` que no sea de root o que sea escribible por grupo u
  otros. Mantenlo con modo 0600.

**El proxy `ask`**

- `/api/ask` reenvía una pregunta (con un prompt de sistema) a una pasarela de chat, y solo
  acepta una URL de loopback tomada de la configuración, sin redirecciones ni proxies: un cliente
  no puede hacer que el agente llegue a otros hosts.
- El riesgo está en la pasarela: si da **herramientas** al modelo (shell, archivos, red),
  cualquiera que tenga el `write_token`, o que lo capture en la red, puede intentar que el modelo
  las use (inyección de prompts). Apunta `ask` a un perfil **sin herramientas**, o con
  herramientas que aceptarías que use cualquier poseedor del token. Si la pasarela envía las
  preguntas a un LLM en la nube, salen de tu red.

**Acceso físico al kiosk**

- El kiosk suele correr como root en la consola (`sentinux.service` o kmscon en tty1). Quien esté
  en el teclado puede usar lo que ofrece el kiosk: cambiar de vista, abrir addons de vista (por
  ejemplo la galería, que ejecuta mpv) y, si `assistant.write_token` está configurado, confirmar
  acciones y preguntar al asistente.
- Al salir se vuelve a un login, no a una shell (`deploy/kiosk.sh`, `Restart=always`), y el editor
  de configuración de la aplicación solo cambia ajustes de interfaz, no comandos ni tokens. Pon
  `ui.allow_quit: false` en pantallas desatendidas y no configures un `write_token` en un kiosk
  en un lugar público.

**Despliegue**

- Quien tenga la clave SSH de despliegue puede instalar un paquete que se ejecuta como root, a
  menos que exista `/etc/sentinux/deploy.pub`, en cuyo caso solo se aceptan los paquetes firmados
  con esa clave de minisign.

## Verificar un release

Los releases se compilan con GitHub Actions a partir de un commit etiquetado. Cada archivo viene con un checksum SHA-256 y una atestación de procedencia de la compilación:

```bash
sha256sum -c sentinux-linux-x86_64.tar.gz.sha256
gh attestation verify sentinux-linux-x86_64.tar.gz --repo PMolina00/sentinux
```
