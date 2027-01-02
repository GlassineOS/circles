# GlassineOS/circles

Circles links people and their devices on a local network, so that they can send each other
doodles and files: in the spirit of KDE Connect, but generic, and without an administrator or
a server.

**A first version, for trying out.** Linking, doodles and files work. Don't rely on it for anything secret:
nobody who knows cryptography has reviewed it.

| Works | Not yet |
|---|---|
| linking two accounts by seven pictures | asking for the login password when linking as "Me" |
| doodles and files, also later when the other device was asleep or away | keys in the Secret Service: they are in a file only the account can read |
| switching doodles or files off for someone, removing, hiding | a helper that keeps messages for sleeping devices |
| | new keys for an account, and noticing that a home was copied to another device |
| | an administrator's switch for the whole device |

| Read | For |
|---|---|
| [For an expert reviewer](docs/review.md) | what we ask, who attacks, what we know is weak, what the tests show |
| [Spec 001](specs/001-linked-accounts/spec.md) | what the first step does and why: linking, doodles, files |
| [The link protocol](docs/protocol.md) | every message, size and rule, and what is unsolved (section 12) |
| [The service and the app](docs/service.md) | how the two speak, and the formats of a doodle and a file |
| [Proposals](docs/proposals.md) | how a linked person proposes something, such as an event; no screens yet |
| [The tech stack](docs/tech-stack.md) | promises and their conditions, parts, doubts, questions for reviewers |
| [What the prototype showed](docs/prototype.md) | results, and what isn't shown |
| [Sealed messages and helpers](docs/helper.md) | a settled design that isn't built: messages for sleeping devices |
| [The household step](docs/household.md) | notes for later, not a spec |

[`trial/index.html`](trial/index.html) is a page to try the comparison of pictures in a browser. Its
host section gives away the trick, so open it before the person does.

If you find a hole in the protocol, please open an issue. The only users so far are the maintainer's own devices.

## Parts, building, tests

- `crates/core`: the protocol and the store, without a network.
- `crates/service`: `glassine-circles-service`, one for each session. `glassine-circles-service lockdown`
  checks on a device that the process strangers reach is locked up.
- `crates/app`: `glassine-circles-app`, the window.

```sh
tools/run make check                  # format, lints, tests, in the development image
make nettest                          # two accounts and a stranger on a network of containers
tools/apptest TARGET_DIR OUT_DIR      # two real windows link and send doodles, with screenshots
tools/device-build armv7 make build   # for another processor, emulated (or aarch64)
```

GlassineOS is a hobby project, written largely with AI coding agents and not reviewed by
experts.

## License

The names and choice of the 64 pictures in `trial/index.html` come from the
[Matrix specification](https://github.com/matrix-org/matrix-spec), Apache-2.0.

GPL-2.0-or-later (`LICENSE`).
