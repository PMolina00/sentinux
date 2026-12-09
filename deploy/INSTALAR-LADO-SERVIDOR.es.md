# Instalar el lado servidor del despliegue (a mano, una vez por host)

[English](INSTALAR-LADO-SERVIDOR.md) | **Español**

Este documento es un runbook dirigido a quien administre la flota de hosts de Sentinux. Describe un procedimiento que ya existe y está implementado en `deploy/`, pero que hay que ejecutar a mano una vez por host. Las verificaciones en hosts reales que se mencionan como pendientes siguen siendo pendientes del proyecto. El diseño del sistema de despliegue está en `docs/dev/despliegue.es.md`.

Los ejemplos usan una flota de cuatro hosts: `nodo1` (kiosk principal con panel físico), `nodo2` (segundo kiosk, con la galería), `nodo3` (servidor de almacenamiento, solo agente) y `nodo4` (servidor remoto en la nube, solo agente, aarch64, por WireGuard). `build` es la máquina desde la que se compila y despliega.

Estos pasos se ejecutan a mano en cada host (nodo1, nodo2, nodo3, nodo4). Nada de esto lo hace
`sentinux-deploy`: instalar un script que corre como root y autorizar una llave son decisiones
de seguridad que deben ser manuales y revisadas.

Orden recomendado: **nodo3** (solo agente, es el canario) -> nodo4 -> nodo2 -> nodo1 (kiosk principal).

Convenciones: `H` = nombre del host. El usuario de despliegue puede ser distinto en cada host; en los ejemplos es `deploy` en todos salvo que se indique otro (por ejemplo, un servidor en la nube puede traer un usuario por defecto distinto, como `ubuntu`). Todos los comandos "en la máquina de build" se ejecutan con el usuario con el que se compila y despliega (en los ejemplos, `dev`).

## 0. Requisitos previos

1. El repo está en `~/proyectos/sentinux` de la máquina de build, con este árbol (rama `main`) ya mergeado y el
   `sentinux-deploy` del repo instalado en `~/.local/bin` (si no, sigue "Preparar la máquina de build en 5 pasos"
   en `docs/dev/despliegue.es.md`).
2. **nodo3 y nodo2 tienen `agent.api_token` configurado** (el agente que expone el puerto 9095 fuera de
   loopback debe exigir token). Sin eso, no sigas: el despliegue funciona, pero el agente queda abierto.
3. Alias SSH `sx-nodo2` en `~/.ssh/config` de la máquina de build (en el ejemplo, los de los otros hosts ya existen). Copia el bloque de
   `sx-nodo1` y cambia el nombre y la IP:
   ```
   Host sx-nodo2
       HostName 100.64.0.10
       User deploy
       (resto igual que sx-nodo1: IdentityFile ~/.ssh/sentinux_deploy, IdentitiesOnly yes)
   ```
4. En la máquina de build, la llave de despliegue (si no existe): `sentinux-deploy --init` (ponle frase de paso).
   Anota la pública: `cat ~/.ssh/sentinux_deploy.pub`.

## 1. Instalar `sentinux-install` y la regla sudo (en cada host)

Desde la máquina de build copia los ficheros al host (ejemplo con nodo3; cambia `nodo3` por `H`):

```bash
cd ~/proyectos/sentinux/deploy
scp sentinux-install sudoers.d/sentinux-deploy nodo3:/tmp/
sha256sum sentinux-install        # anótalo para comprobar en el host
```

En el host (`ssh nodo3`):

```bash
# 1. El script: root:root, 0755, fuera del alcance del usuario de despliegue
sha256sum /tmp/sentinux-install   # debe ser IDÉNTICO al de la máquina de build
sudo install -o root -g root -m 0755 /tmp/sentinux-install /usr/local/sbin/sentinux-install

# 2. Directorios de configuración del host (el deploy NUNCA los borra)
sudo install -d -m 0755 /etc/sentinux /etc/sentinux/addons.enabled.d

# 3. sudoers: sustituye <USUARIO> y VALIDA antes de instalarlo
sed 's/<USUARIO>/deploy/' /tmp/sentinux-deploy > /tmp/sentinux-deploy.fix     # usa el usuario de despliegue de ESE host
sudo visudo -cf /tmp/sentinux-deploy.fix                                         # debe decir "parsed OK"
sudo install -o root -g root -m 0440 /tmp/sentinux-deploy.fix /etc/sudoers.d/sentinux-deploy
sudo -l | grep sentinux-install                                                  # debe listar la regla

# 4. Limpieza
rm /tmp/sentinux-install /tmp/sentinux-deploy /tmp/sentinux-deploy.fix
```

Verificación local (como root, sin tocar nada): `sudo /usr/local/sbin/sentinux-install estado` imprime un
JSON con `commit` vacío (aún no hay `VERSION`), `sha256` del binario actual y los addons.

## 2. Autorizar la llave con forced command (en cada host)

Averigua la IP desde la que entra la máquina de build (la ve el servidor): en el host,
`sudo journalctl -u ssh -n 30 | grep Accepted`. Para nodo3 es la IP LAN de nodo1 (sale por ProxyJump);
para nodo4 es `127.0.0.1`.

```bash
cp ~/.ssh/authorized_keys ~/.ssh/authorized_keys.bak-$(date +%F)
nano ~/.ssh/authorized_keys
```

Añade UNA línea nueva basada en `deploy/authorized_keys.example`, con tu `<IP_ORIGEN>` y la clave pública
de `~/.ssh/sentinux_deploy.pub`. La llave solo podrá ejecutar `sentinux-install` (no da shell).

### Verificación (desde la máquina de build)

```bash
ssh sx-nodo3 estado                  # JSON del host
ssh sx-nodo3 'id'                    # debe responder "subcomando desconocido", NO uid=...
ssh sx-nodo3 'estado; id'            # "caracteres no permitidos"
ssh sx-nodo3                         # sin orden: "falta la orden" y termina (no abre shell)
```

## 3. Roles y salud (solo si hace falta)

`sentinux-install` detecta el rol: `sentinux-agent.service` activa o habilitada = agente; el drop-in
`/etc/systemd/system/kmsconvt@tty1.service.d/sentinux-kiosk.conf` (o `sentinux.service`) = kiosk.
Si en un host la detección no acierta (por ejemplo, un kiosk que tiene la unidad del agente instalada pero apagada, como `nodo1`),
fuerza los roles:

```bash
echo "kiosk" | sudo tee /etc/sentinux/roles        # nodo1. nodo2: "kiosk agent". nodo3/nodo4: "agent"
```

Salud: para `agent`, `GET <URL de salud>` debe contestar (200, o 401/403 si exige token) y
mantenerse al menos 3 s dentro de una ventana de 10 s. La URL se resuelve sola, por orden:
`$SENTINUX_HEALTH_URL` > `/etc/sentinux/health-url` (una línea) > `agent.bind_address`/`agent.port` de
`/opt/sentinux/config.yaml` (bind `0.0.0.0` o vacío = `127.0.0.1`) > `http://127.0.0.1:9095/health`. En **nodo4**
(bind `10.0.0.4` por WireGuard) se deriva del `config.yaml`; compruébalo con
`sudo /usr/local/sbin/sentinux-install salud-url` (debe decir `http://10.0.0.4:9095/health`). Si tu config usa
otra forma, fíjala: `echo http://10.0.0.4:9095/health | sudo tee /etc/sentinux/health-url`.
Si el reinicio (`systemctl restart`) falla, el instalador no aborta: comprueba la salud y, si no responde, hace rollback; para `kiosk`, la unidad activa y el proceso
`/opt/sentinux/sentinux` vivo. Si falla, el instalador restaura la versión anterior solo.

## 4. Unificar el kiosk (nodo1 y nodo2)

nodo2 ya tiene el drop-in con `/usr/bin/kmscon`; nodo1 usa `kmscon` sin ruta. Para igualarlos
(reinicia la pantalla del kiosk unos segundos):

```bash
# en nodo1
sudo cp /etc/systemd/system/kmsconvt@tty1.service.d/sentinux-kiosk.conf /root/sentinux-kiosk.conf.bak-$(date +%F)
sudo install -m 0644 /ruta/a/deploy/kmscon-kiosk.conf /etc/systemd/system/kmsconvt@tty1.service.d/sentinux-kiosk.conf
sudo install -m 0755 /ruta/a/deploy/kiosk.sh /opt/sentinux/kiosk.sh
sudo systemctl daemon-reload && sudo systemctl restart kmsconvt@tty1
```
Vuelta atrás: restaurar el `.bak` y repetir `daemon-reload` + `restart`.

## 5. Primer despliegue

Desde la máquina de build (siempre canario primero: nodo3):

```bash
sentinux-deploy --estado                       # ver la deriva inicial
sentinux-deploy --hosts nodo3                  # solo nodo3
ssh sx-nodo3 estado | head -8                  # commit = el desplegado
sentinux-deploy                                # el resto (nodo3 ya tiene el commit, se salta)
sentinux-deploy --estado                       # todo "OK"
```
Los addons se activan con `addons-sync` según `deploy/hosts.yaml`. Si a un host le faltan binarios
(por ejemplo `mpv` en nodo2), el deploy AVISA; para instalarlos desde la lista cerrada de apt
(`curl mpv chafa jq kbd`): `sentinux-deploy --hosts nodo2 --instalar-deps`.

### Vuelta atrás de un despliegue

```bash
sentinux-deploy --revertir nodo2               # o: ssh sx-nodo2 revertir
ssh sx-nodo2 estado | grep commit
```
`revertir` es reversible (vuelve a ejecutarlo para ir y volver). Las 3 últimas releases viven en
`/opt/sentinux/releases/<commit>/`.

## 6. Quitarlo todo de un host (vuelta atrás completa)

```bash
# en el host
cp ~/.ssh/authorized_keys.bak-<fecha> ~/.ssh/authorized_keys     # o borrar la línea de sentinux-deploy
sudo rm /etc/sudoers.d/sentinux-deploy
sudo rm /usr/local/sbin/sentinux-install
# /etc/sentinux y /opt/sentinux se conservan; el binario actual sigue funcionando.
```

## 7. Firma minisign del binario (opcional, recomendado)

Una llave de despliegue robada permite instalar cualquier binario como root. Con firma, además hay que
tener la clave de minisign (separada, con frase de paso).

1. En la máquina de build: `minisign -G -p ~/.minisign/sentinux.pub -s ~/.minisign/sentinux.key` (instala el paquete
   `minisign` antes si no lo tienes; en Debian/Ubuntu es `apt install minisign`, **pendiente de verificar en hosts reales**).
2. En cada host: instalar `minisign` y copiar la pública: `sudo install -m 0644 sentinux.pub /etc/sentinux/deploy.pub`.
   Desde ese momento `sentinux-install` **rechaza** todo artefacto sin firma válida (falla cerrado).
3. Desplegar con `sentinux-deploy --firmar`.
Vuelta atrás: `sudo rm /etc/sentinux/deploy.pub`.

## 8. Seguridad de secretos (O4)

**Backups de configuración con permisos abiertos.** Pueden existir `config.yaml.bak-*` con modo 0644 (por ejemplo
en `nodo1`) y contener tokens:

```bash
sudo ls -l /opt/sentinux/config.yaml*          # busca modos distintos de -rw-------
sudo /usr/local/sbin/sentinux-install permisos             # solo informa
sudo /usr/local/sbin/sentinux-install permisos --corregir  # chmod 600 de config.yaml*, *.env, sentinux-tokens*
```
(Equivale a `sudo chmod 600 /opt/sentinux/config.yaml.bak-*`.) Después revisa si los `.bak` antiguos hacen
falta; los que no, bórralos tú (el instalador nunca borra ficheros que no gestiona). Para saber si un
backup contiene un token SIN imprimirlo: `sudo grep -c -i token /opt/sentinux/config.yaml.bak-X`.
Un token ya expuesto en un 0644 de una máquina de un solo usuario es de bajo riesgo, pero si el host tiene
más usuarios, **rota los tokens** (cambia `api_token` en el agente y en los kiosks que lo consultan).

**Archivo de tokens del equipo de administración (`sentinux-tokens.txt`).** Cífralo con `age` (ejemplo en Windows):
```powershell
winget install FiloSottile.age
age -p -o sentinux-tokens.txt.age sentinux-tokens.txt     # pide una frase de paso
# comprobar que descifra, y solo entonces borrar el original de forma segura:
age -d sentinux-tokens.txt.age | more
Remove-Item sentinux-tokens.txt
```
Guarda la frase en tu gestor de contraseñas, no junto al archivo.

## 9. Unidades systemd gestionadas (hardening del agente)

El paquete lleva `units/` y `sentinux-install instalar` las gestiona: compara (sha256) la unidad y
los drop-ins del paquete con los de `/etc/systemd/system`, escribe solo los que cambian, hace `daemon-reload` y reinicia.
Lo que había a mano (`sentinux-agent.service` + `sentinux-agent.service.d/hardening.conf`, y en nodo4 el
`After=wg-quick@wg0.service`) queda **sustituido** por la versión del repo (`deploy/units/` y `deploy/hosts/<host>/units/`);
la versión anterior se guarda en `/opt/sentinux/releases/<commit anterior>/units/` y **el rollback (automático o `revertir`)
la restaura**. Para desactivarlo en una ejecución: `sentinux-deploy --sin-unidades` (o `instalar ... --sin-unidades`).

Antes del primer despliegue con unidades, revisa la diferencia en cada host (solo lectura):

```bash
diff <(systemctl cat sentinux-agent.service) <(cat ~/proyectos/sentinux/deploy/units/sentinux-agent.service \
     ~/proyectos/sentinux/deploy/units/sentinux-agent.service.d/hardening.conf)   # en la máquina de build; orientativo
```

Prueba en este orden y mira `journalctl -u sentinux-agent -b` buscando `status=31/SYS` (syscall bloqueada),
"Permission denied" nuevos o OOM; el rollback automático devuelve la versión anterior si el agente no queda sano:

1. **nodo3** (solo agente, canario): `sentinux-deploy --hosts nodo3`. Lleva `MemoryMax=768M` para restic (estimación sin medir; conviene medirla).
2. **nodo4**: además de lo común, el drop-in `10-wireguard.conf` (`After=`/`Wants=wg-quick@wg0.service`).
3. **nodo2**: agente + kiosk. El kiosk (`kmsconvt@tty1`) NO usa esta unidad; solo el agente queda endurecido.
4. nodo1: la unidad del agente solo se actualiza si ya existe en el host.

Si un addon necesita algo bloqueado (p. ej. smartctl sobre NVMe pide `CAP_SYS_ADMIN`), crea un drop-in propio del host en
`deploy/hosts/<host>/units/sentinux-agent.service.d/zz-*.conf` (el prefijo `zz-` hace que se aplique después de `hardening.conf`).

## 10. Archivos por host (`config-sync`) y primera vez en nodo2

`sentinux-deploy` ejecuta `config-sync` tras instalar: copia `deploy/hosts/<host>/etc/...` a `/etc/...` **solo si el destino
no existe o su primera línea es `# gestionado-por: sentinux-deploy`**. Nunca pisa un archivo sin esa marca (lo reporta como
`SIN MARCA`) y retira (a `/opt/sentinux/retirados/`) lo listado en `deploy/hosts/<host>/retirar` solo con marca o hash conocido.

En nodo2 ya existen a mano `/etc/sentinux/galeria.yaml` y `/etc/tmpfiles.d/sentinux-galeria.conf`:
- El `tmpfiles` se retira solo (su sha256 está en `retirar`). El `d /run/sentinux/addons` lo cubre ahora `RuntimeDirectory=sentinux`.
- El `galeria.yaml` no lleva marca: para que el deploy lo adopte, muévelo antes
  (`sudo mv /etc/sentinux/galeria.yaml /etc/sentinux/galeria.yaml.manual`) y ejecuta `sentinux-deploy --hosts nodo2`.
  El archivo gestionado usa `vo: sdl` (ya no `--vo=sdl` en `mpv_extra`). Vuelta atrás: devuelve el `.manual` a su sitio.

## 11. Limpiar restos heredados

```bash
sudo /usr/local/sbin/sentinux-install limpiar --heredados        # solo lista lo que borraría
sudo /usr/local/sbin/sentinux-install limpiar --heredados --si   # borra y deja todo en 0600
```
Borra los binarios sueltos `/opt/sentinux/sentinux-*` y `sentinux.bak*` (solo ELF; nunca el activo ni `sentinux-tokens*`) y
conserva los 3 `config.yaml.bak*` más nuevos. Sin `--si` no borra nada.

## 12. Vigilancia de deriva en nodo4 (`sentinux-drift-check`)

`sentinux-deploy` ya escribe `/etc/sentinux/commit-esperado` en nodo4 tras un despliegue sin errores. En nodo4:

```bash
sudo install -m 0755 deploy/sentinux-drift-check /usr/local/bin/sentinux-drift-check
sudo install -m 0644 deploy/units/sentinux-drift-check.service deploy/units/sentinux-drift-check.timer /etc/systemd/system/
sudo nano /etc/sentinux/drift-nodos     # una línea por agente: nombre url [fichero_token]  (los nombres = hosts.yaml)
sudo systemctl daemon-reload && sudo systemctl enable --now sentinux-drift-check.timer
sudo /usr/local/bin/sentinux-drift-check; echo $?; cat /var/lib/sentinux/drift.json
```
Los nodos que vigila salen de `/opt/sentinux/hosts.yaml` (hosts con rol `agent`). Detecta agente caído y commit distinto;
"unidad no `enabled`" no se puede saber por HTTP: míralo con `sentinux-deploy --estado` (lo marca como deriva).
**Aviso por ntfy** (opcional): `echo http://192.0.2.17:8090/sentinux | sudo tee /etc/sentinux/drift-ntfy` (o `--ntfy <url>`). Solo avisa cuando cambia el conjunto de problemas (critical/warning) y una vez al recuperarse; el ultimo estado queda en `/var/lib/sentinux/drift-ntfy.estado`. Sirve igual instalado en nodo1 (que alcanza a los 4 agentes) que en nodo4.
Vuelta atrás: `sudo systemctl disable --now sentinux-drift-check.timer`.
