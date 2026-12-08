# addons.d: legacy script addons / addons legados

**English.** These are examples of the legacy addon format (API 0): loose scripts that the kiosk runs
when they have the execute bit. `ejemplo_ups.sh` and `ejemplo_backup.py` print made-up data.
`install.sh` copies them without the execute bit, so none of them runs until you enable it with
`chmod +x`. New addons should use the manifest format in `addons/<id>/`; see
[ADDONS_GUIDE.en.md](../ADDONS_GUIDE.en.md).

**Español.** Son ejemplos del formato legado de addons (API 0): scripts sueltos que el kiosk ejecuta
cuando tienen bit de ejecución. `ejemplo_ups.sh` y `ejemplo_backup.py` muestran datos inventados.
`install.sh` los copia sin bit de ejecución, así que ninguno corre hasta que lo actives con
`chmod +x`. Los addons nuevos deben usar el formato con manifiesto de `addons/<id>/`; ver
[ADDONS_GUIDE.md](../ADDONS_GUIDE.md).
