# CLAUDE.md: GlassineOS/circles

Linking people and devices on a local network (see `README.md`). The design is in `docs/`, the code in
`crates/`: `core` has no network, `service` no drawing, `app` no keys.

- The protocol is generic: it names no capability and gives none a meaning. Doodles, files
  and later "stolen" are capabilities on top of it.
- No cryptography beyond what the protocol document says. A change to linking, recognition
  or the secure channel changes that document first, and says that it needs review.
- Never claim more than a test shows. What is unsolved stays listed.
- **Multi-device:** no device names in generic code.
- Nothing runs on a device without the maintainer's current go.
- Specs: Spec Kit 1.1.0 with the org preset (`.specify/`, setup in `.glassine/org/SPECS.md`).
  A feature starts with `specs/###-name/spec.md` before any plan or code; only `spec.md` is
  committed there. Interfaces this repository owns are in `docs/`.
- Text: sentence case, simple English.
- Commits carry an `Assisted-by:` or `Co-Authored-By:` trailer. Never add
  `Signed-off-by`. Run `.glassine/org/scripts/safety-scan.sh --staged` before committing.
- Organization guidance for coding agents, including the project knowledge search
  (run `git submodule update --init` if the import below is missing):

@.glassine/org/AGENTS.md
