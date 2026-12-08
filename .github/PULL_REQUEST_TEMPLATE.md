<!-- English or Spanish. / En inglés o español.
     Read CONTRIBUTING.md first. Every commit needs a DCO sign-off (git commit -s).
     Lee CONTRIBUTING.es.md. Cada commit necesita la firma DCO (git commit -s). -->

## What changes and why / Qué cambia y por qué

<!-- Link the issue: Fixes #123 / Enlaza el issue -->

## Scope / Alcance

- Areas touched / Áreas que toca: <!-- e.g. agent, ui, addons/smart, deploy, docs -->
- Out of scope (left out on purpose) / Fuera de alcance (dejado fuera a propósito):

- [ ] This pull request contains one change only / Este pull request contiene un solo cambio
- [ ] No unrelated refactors or reformatting / Sin refactorizaciones ni reformateos ajenos al cambio
- [ ] No new dependencies, or the decision is linked / Sin dependencias nuevas, o está enlazada la decisión

## AI use / Uso de IA

<!-- Mandatory. See "AI policy" in CONTRIBUTING.md. / Obligatorio. Ver «Política de IA» en CONTRIBUTING.es.md. -->

- [ ] None: no AI tools were used / Nada: no se usaron herramientas de IA
- [ ] Assisted: autocomplete, suggestions, review or small snippets I rewrote / Asistida: autocompletado, sugerencias, revisión o fragmentos pequeños que reescribí
- [ ] Generated: substantial parts were produced by AI and then reviewed and edited by me / Generada: partes sustanciales las produjo una IA y yo las revisé y edité

Tool and model / Herramienta y modelo:
Parts produced with AI / Partes hechas con IA:

- [ ] I understand every line of this change and can explain it in review / Entiendo cada línea de este cambio y puedo explicarla en la revisión
- [ ] I take responsibility for this change and have tested it myself / Respondo de este cambio y lo probé yo mismo

## Tests run / Tests ejecutados

<!-- Paste the commands you ran and their result, and how you tested by hand (terminal, kmscon, agent...). / Comandos ejecutados y su resultado, y cómo lo probaste a mano. -->

- [ ] `cargo fmt --all -- --check`
- [ ] `cargo clippy --locked --all-targets -- -D warnings`
- [ ] `cargo test --locked`
- [ ] `addons/galeria` (fmt, clippy, test) if touched / si se tocó
- [ ] `deploy/test-install.sh` if `deploy/` or `install.sh` changed / si cambió `deploy/` o `install.sh`
- [ ] New logic has tests; bug fixes have a regression test / La lógica nueva tiene tests; los arreglos tienen un test de regresión

## Checklist

- [ ] Every commit is signed off (`Signed-off-by`, DCO) / Cada commit está firmado (`Signed-off-by`, DCO)
- [ ] New interface strings are in Spanish and English in `src/i18n.rs` / Los textos nuevos de interfaz están en español e inglés
- [ ] No real hostnames, addresses, tokens or serial numbers / Sin hosts, direcciones, tokens ni series reales
- [ ] Documentation and `CHANGELOG.md` updated if behaviour changes / Documentación y `CHANGELOG.md` actualizados si cambia el comportamiento
