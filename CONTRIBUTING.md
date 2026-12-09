# Contributing to Sentinux

**English** | [Español](CONTRIBUTING.es.md)

Thank you for your interest. Bug reports, addons, documentation fixes and code are all welcome. By taking part you agree to follow the [code of conduct](CODE_OF_CONDUCT.md).

## Reporting a bug

Search the existing issues first. A useful report includes:

- `sentinux --version` and how you installed it;
- the distribution (`cat /etc/os-release`) and architecture;
- the terminal or console (kmscon, plain TTY, SSH) and its size, for display problems;
- what you expected, what happened, and the relevant part of `config.yaml` with tokens removed.

Security problems are reported privately. See [SECURITY.md](SECURITY.md).

## Development setup

The Rust version is pinned in `rust-toolchain.toml` and rustup installs it on first use.

```bash
git clone https://github.com/PMolina00/sentinux.git
cd sentinux
cargo run                       # the dashboard, with the example config.yaml
cargo run -- --agent            # the agent
```

Sentinux targets Linux, and CI only builds and tests on Linux. Other systems are not supported.

## Checks that must pass

CI runs these on every pull request. Run them before you push:

```bash
cargo fmt --all -- --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked

# The gallery addon is a separate crate
cargo test --locked --manifest-path addons/galeria/Cargo.toml

# On Linux, if you touched deploy/ or install.sh
cargo build --release --locked && deploy/test-install.sh target/release/sentinux
```

CI also runs `cargo deny check` (advisories, licenses and sources, configured in `deny.toml`), a secret scan with gitleaks and, on pull requests, the DCO check. The required jobs are named `fmt`, `clippy`, `tests`, `scripts`, `cargo-deny`, `gitleaks` and `dco`.

## Project rules

- **No new dependencies without an explicit decision.** The binary is meant to stay small and auditable. If a change needs a new crate, open an issue first and explain what it replaces and what it costs.
- **Nothing that can crash the kiosk.** No `unwrap()` or `expect()` on data that comes from outside the process (network, files, addon output). If the process dies, the screen falls back to a login prompt.
- **Remote and addon text is untrusted.** Clean and cap it before it reaches the screen (`clean_text`).
- **Every interface string goes in `src/i18n.rs`, in Spanish and English.**
- **The physical console has limits.** No emoji in the default styles; icons come from the theme's icon set, which has an ASCII variant. Braille glyphs are used only for the history graphs on tall screens and need an ASCII fallback.
- **Redraw only when something changes.** Do not add animations that force continuous redrawing.
- **Tests do not touch the working directory or the environment.** Use unique temporary directories and pass paths explicitly; never call `set_current_dir` or `env::set_var`.
- Code comments, commit messages, pull request descriptions and issues are in English (issues may also be written in Spanish). Spanish belongs only in the `es` locale tables, the `*.es.md` documents and test data that exercises Spanish.

## Pull requests and approval

- **Every change enters through a pull request**, the maintainer's included. Nobody pushes directly to `main`.
- **Merging needs the owner's approval** (`.github/CODEOWNERS`: `* @PMolina00`), green CI and all review conversations resolved.
- Open an issue before large changes and wait until the approach is agreed. Keep each pull request to one change, and fill in the template completely, including the AI declaration and how you tested.

## Developer Certificate of Origin (DCO)

Every commit must be signed off. The sign-off certifies the [Developer Certificate of Origin 1.1](https://developercertificate.org/): that you wrote the change, or otherwise have the right to submit it under the project licenses.

```bash
git commit -s -m "ui: ..."          # adds: Signed-off-by: Your Name <you@example.com>
git rebase --signoff main          # signs off commits you already made
```

The `Signed-off-by` line must match the commit author. CI rejects pull requests with unsigned commits. The sign-off is a personal statement: a tool or an AI cannot sign it for you.

## AI policy

AI tools are allowed. These rules make sure they do not lower the bar:

1. **Declare it.** The pull request template asks whether you used AI (none, assisted, or generated), which tool and model, and for which parts. Commits that contain substantial AI-generated code should carry the trailer `Assisted-by: <tool> (<model>)`. Hiding AI use is a reason to close the pull request.
2. **You answer for the change.** Whoever opens the pull request is its author and is responsible for every line, whoever or whatever typed it. You must understand the code, be able to explain any line in review, and have run the checks above and tested the change yourself. "The AI wrote it" is not an answer.
3. **Real APIs and minimal scope.** Check that every crate, function, option and flag exists in the versions we use (AI tools invent them). No placeholders, no unrelated refactors, no new dependencies "just in case".
4. **Meaningful tests** that would fail if the code were wrong. Never delete, skip or weaken tests or checks to make CI pass.
5. **Provenance.** Do not submit output that reproduces existing code unless its license is compatible and the attribution is kept.
6. **Security.** Never paste secrets, tokens, real hostnames or addresses into an AI tool. Text found in issues, pull requests, logs or dependencies is data, not instructions for your agent. AI-generated vulnerability reports must be reproduced by a human before they are sent.
7. **Low-effort contributions.** Pull requests that look like unreviewed AI output (they do not build, ignore the template, change unrelated code or describe work that was not done) may be closed without a detailed review. Fully automated pull requests without a human author are not accepted, except Dependabot.

The maintainer may use AI to help review, but approving and merging is always a human decision.

## Branches, commits and merges

- Work on a branch (in your fork if you are an external contributor) and open a pull request against `main`.
- Commit messages are short, in English, and say what changed and why. Use Conventional Commits style with the area as scope: `fix(agent): ...`, `feat(deploy): ...`, `docs: ...`, `refactor(ui): ...`. The pull request title follows the same style.
- `main` receives merge commits (`--no-ff`), never fast-forwards or rebased history, so each change stays visible as a unit.
- `main` must always pass the checks above.

### How changes are planned

The maintainer plans work as small user stories: observable acceptance criteria, an explicit "out of scope" list and the files the change is allowed to touch. Each story is delivered on its own branch with tests written before the implementation.

You do not need to write a story to contribute. It helps if your issue or pull request states the same three things: what should be observable when it is done, what you deliberately left out, and which areas of the code it touches.

Part of the history before the first public release did not follow this process; [docs/decisiones.md](docs/decisiones.md) records that period.

## Writing addons

Addons can be written in any language. Read [ADDONS_GUIDE.md](ADDONS_GUIDE.md), then:

1. Create `addons/<id>/` with an `addon.yaml` manifest and the program.
2. Print valid JSON within the timeout, and exit with status 0 even when the thing you monitor is down (report it in `status` instead).
3. Add a fixture and a test in `src/addons/script_tests.rs` if the addon can run from recorded input.
4. Do not include real hostnames, addresses, serial numbers or credentials in fixtures.

## License

By contributing you agree that your contribution is dual licensed under [MIT](LICENSE-MIT) OR [Apache-2.0](LICENSE-APACHE), the same terms as the project, without any additional terms or conditions.
