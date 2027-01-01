# GlassineOS/circles

Circles links people and their devices on a local network, so that they can send each other
doodles and files: in the spirit of KDE Connect, but generic, and without an administrator or
a server.

**Nothing to use yet.** There is no code here, only a design, and it isn't ready to build
security on. Nobody who knows cryptography has reviewed it.

| Read | For |
|---|---|
| [Spec 001](specs/001-linked-accounts/spec.md) | what the first step does and why: linking, doodles, files |
| [The link protocol](docs/protocol.md) | every message, size and rule, and what is unsolved (section 12) |
| [The tech stack](docs/tech-stack.md) | promises and their conditions, parts, doubts, questions for reviewers |
| [What the prototype showed](docs/prototype.md) | results, and what isn't shown |
| [The household step](docs/household.md) | notes for later, not a spec |

[`trial/index.html`](trial/index.html) is a page to try the comparison of pictures in a browser. Its
host section gives away the trick, so open it before the person does.

If you find a hole in the protocol, please open an issue. Nothing has shipped that it could harm.

GlassineOS is a hobby project, written largely with AI coding agents and not reviewed by
experts.

## License

The names and choice of the 64 pictures in `trial/index.html` come from the
[Matrix specification](https://github.com/matrix-org/matrix-spec), Apache-2.0.

GPL-2.0-or-later (`LICENSE`).
