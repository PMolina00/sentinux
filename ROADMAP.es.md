# Hoja de ruta de Sentinux

[English](ROADMAP.md) | **Español**

Esta es la dirección del proyecto, no un calendario. Nada de lo que figura aquí tiene fecha prometida, y el orden dentro de cada sección no es un compromiso. Los elementos avanzan cuando alguien tiene tiempo de construirlos; si alguno te importa, comenta en su issue o envía un pull request. Consulta [CONTRIBUTING.es.md](CONTRIBUTING.es.md). El historial detallado está en [CHANGELOG.es.md](CHANGELOG.es.md).

## Publicado

### 0.3.1 (primera versión pública)

- Endurecimiento para la publicación sobre 0.3.0: el kiosk o el agente ejecutados como root solo cargan un `config.yaml` de root y no escribible por otros; el clima viene desactivado y acredita a Open-Meteo; dependencias sin vulnerabilidades conocidas; doble licencia MIT OR Apache-2.0; avisos de terceros en el paquete de release; reglas de contribución (DCO, política de IA).

### 0.3.0 (interna, no publicada)

- Addons v1: manifiestos `addon.yaml`, activación por host, ejecución acotada (tiempos máximos, terminación del grupo de procesos, entorno limpio, tope de salida, `run_as` opcional) y addons de vista que toman la terminal. Ejemplos para AdGuard Home, restic, SMART, una vista de demostración y una galería de medios.
- Versionado del protocolo del agente (`/api/version`, `protocol` y `agent_version`), límites de conexiones y de frecuencia, negativa a arrancar sin token en una dirección que no es loopback, y un token de escritura aparte para las dos rutas POST.
- El kiosk ya no se congela ante un nodo caído, un montaje colgado o un addon lento: cada colector corre en su propia tarea. La configuración se recarga sin reiniciar.
- Interfaz rediseñada: línea de estado global, vista pared con dígitos grandes, historial de avisos, temas como datos (incluido un tema claro y un modo nocturno), un perfil de pantalla apto para VGA.
- Despliegue trazable (`deploy/`): paquetes con sumas de verificación, firmas minisign opcionales, rollback con comprobación de salud, un verificador de deriva con notificación ntfy opcional.
- Datos del kiosk corregidos (memoria caché, sensor de temperatura de la CPU, contenedores detenidos, probabilidad de lluvia).

### 0.2.0

- Token bearer para el agente (`agent.api_token`).
- Pestaña del asistente alimentada por un feed JSON, sparklines de 15 minutos, cuadrícula de nodos, salvapantallas rotativo, barra de teclas y ayuda superpuesta, diseño adaptable desde 80x24 hasta paneles anchos.

### 0.1.0 (y 0.1.1)

- Un binario estático musl con dos modos: kiosk/panel con un salvapantallas ambiental, y `--agent` para nodos remotos.
- Navegación por pestañas entre nodos, un editor de configuración integrado, addons externos en cualquier lenguaje y soporte de consola física (control de la retroiluminación, watchdog que impide el apagado de pantalla).
- 0.1.1: iconos de estado en lugar de emoji para consolas sin fuente de emoji.

## Próximo

Elementos pequeños y bien entendidos. La mayoría tiene un borrador de issue y son buenos puntos de partida.

- **Salida de alertas por ntfy.** Enviar las alertas críticas a un tema de ntfy con control de rebote. Requiere addons `kind: action` o una salida nativa en el núcleo.
- **Endpoint de métricas al estilo Prometheus.** Un `GET /metrics` en formato de exposición de texto, protegido por el token de lectura, sin dependencias nuevas. Hoy `/metrics` es solo un alias del estado en JSON.
- **Nuevos addons.** Uptime Kuma (monitores caídos, como alertas); qBittorrent, Sonarr, Radarr y Jellyfin (colas, errores de importación, sesiones activas).
- **Ordenar y filtrar procesos.** Alternar el orden entre CPU y memoria y filtrar por nombre o PID, en las vistas local y remota. El envío de señales queda fuera de este paso.
- **Alertas para nodos remotos.** La temperatura de la CPU y los contenedores Docker en mal estado se evalúan localmente, pero no para los nodos remotos.
- **Historial de avisos.** Registrar las activaciones de alertas y los addons rechazados en la superposición del historial.
- **Vista pared.** Dígitos más grandes cuando hay espacio y una minitendencia por nodo.
- **Editor de configuración.** Exponer los ajustes más nuevos (`ui.confirm_quit`, `ui.display`, `ui.low_power`, `ui.layout`, `system.processes_interval_sec`, `system.exclude_self_from_top`) y mostrar todos los atajos de guardado en el pie.
- **Limpiezas del núcleo.** Mostrar las métricas propias del kiosk (memoria, CPU, retraso del bucle), aplicar `ui.low_power` en la recarga en caliente, hacer que `--check-config` aplique las mismas reglas que el editor.
- **Calendario.** Ocultar los eventos pasados, usar el número real de días de cada mes y traducir los nombres de los meses.
- **Endurecimiento menor del parser HTTP.** Análisis más estricto de cabeceras, una ventana deslizante para autenticaciones fallidas, rechazo de peticiones GET truncadas, keep-alive opcional.
- **Casos límite de los addons.** Un límite de sesión de vista que también alcance a los procesos lanzados mediante `openvt`, una línea base persistente para el addon SMART entre reinicios y una documentación más clara de los límites de recursos para runtimes con mucha memoria virtual.
- **Verificar el traspaso de vistas en hardware real.** El traspaso de la terminal a los addons de vista y `run_as` bajo el endurecimiento de systemd, en una consola física.
- **Despliegue.** Gestionar la unidad del kiosk y el drop-in de kmscon desde el paquete, una trampa de errores general que haga rollback y la eliminación de unidades que se quitaron del repositorio.
- **Dependencias.** Migrar fuera de `serde_yaml`, que ya no tiene mantenimiento (el aviso se acepta actualmente en `deny.toml`).

## Más adelante / en estudio

Ideas más grandes que primero requieren una decisión de diseño.

- **Transporte cifrado.** Agentes sobre una VPN como opción documentada, o TLS opcional con un certificado aportado por el usuario. Hoy el agente habla HTTP plano y depende de una red de confianza o de una VPN; consulta [docs/decisiones.es.md](docs/decisiones.es.md).
- **Modo de vista gráfico.** Un frontend que dibuja píxeles para hardware viejo sin aceleración de GPU, junto al TUI. Solo existe un estudio: [docs/dev/modo-grafico.es.md](docs/dev/modo-grafico.es.md).
- **Addons `kind: action`.** Acciones con confirmación que no toman la pantalla. El diseño existe; no está implementado y el cargador lo rechaza.
- **Control interactivo de procesos.** Terminar procesos (`SIGTERM`, `SIGKILL`) desde el panel, después de ordenar y filtrar.
- **Más canales de alerta.** Telegram, Discord y un webhook JSON genérico, con anti-rebote y límites de frecuencia.
- **Métricas históricas.** Un pequeño almacén local (base de datos embebida o búfer circular) para 24 horas y 7 días, una vista de tendencias y pronóstico de disco lleno.
- **Descubrimiento y empaquetado.** Descubrimiento de agentes por mDNS, una barra de pestañas que siga la entrada y salida de nodos e imágenes listas para computadoras de placa única pequeñas con pantalla.
- **Extensiones para flotas.** Una vista general de varios servidores e informes de auditoría o disponibilidad se han mencionado como posibles extensiones. No hay ningún compromiso.

## No previsto

- **Un navegador como interfaz del kiosk.** Es demasiado pesado para las máquinas a las que apunta Sentinux. Una vista web aún podría ser útil como vista remota (móvil o PC), pero no como la pantalla propia del servidor.
- **Plugins como bibliotecas dinámicas.** El binario es estático y Rust no tiene una ABI estable. Los addons son programas externos.
