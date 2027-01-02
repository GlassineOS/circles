# Circles: proposed tech stack, fourth version

Status: proposal, 2027-01-01, revised after three outside AI reviews. A throwaway prototype of
linking, finding and delivery passes its tests on x86-64 and, emulated, on arm64 and ARMv7 with
musl. On a virtual network it does its work under the lockdown, against a stranger who alters
packets and one who plays back a recording. The version before this one also passed on a real
arm64 tablet, and over real Wi-Fi between that and a PC; this one hasn't run on a device yet. On
emulated ARMv7 a database read sometimes fails, probably the emulator's fault
([prototype.md](prototype.md)). Files, sleep and power use are untested. The exact rules, and what
is unsolved, are in [protocol.md](protocol.md).

**Since then** a first version was built and runs on real devices. This text is kept as the reasoning
behind it. [review.md](review.md) has the present state, for an expert.

## For reviewers

Attack this. Find where it breaks a promise below, what is still over-built, and which component
you would replace and at what cost. Rank findings by severity, with a concrete attack or failure
for each. Separate what you know from what you suspect, and check library claims against current
documentation. Don't praise.

## The product in short

GlassineOS is a hobby Linux distribution (Alpine-based: musl, OpenRC, no systemd) for e-ink
tablets, e-readers and PCs. It is written largely with AI agents, and no cryptographer is
involved.

Circles links **accounts** (one person's login on one device) so that they can exchange things on
a local network. Think KDE Connect, but generic. Two layers:

- The **protocol** finds, links and authenticates accounts and delivers **messages**: once each,
  always with an end, kept in the sender's outbox until the recipient has stored them. It carries
  named, versioned capabilities and knows the meaning of none.
- **Capabilities** are everything else. Step 1 has two, doodles (small pictures) and files, both
  built in.

Later steps, not to be blocked: capabilities from other packages, a household of devices with an
always-on mailbox, replicated "true now" values, stolen devices, backup, debugging access.

### Promises, with their conditions

- P1. A person who isn't an administrator can link with a friend, with no server and no internet.
  Condition: both are on one network that lets devices reach each other and passes multicast.
- P2. Linking resists an active attacker on the network, and one who took over the process that
  strangers reach: one try per attempt, 1 in 2^42. One careless person isn't enough for an
  attacker: tapping blindly is right 1 time in 16^7. Nothing in it is secret, so nothing can be
  overheard.
- P3. What Circles sends gives strangers no name and nothing to recognise a device by on another
  day or network, also not from a recording. That it is a Circles device, and when two of them
  talk, can be seen. Someone who relays live between two networks with the same address range can
  learn that two accounts are linked. Condition: the keys of linked accounts aren't stolen; with
  one, old answers show where the other account was. Exceptions: the chosen name while "Add
  someone" is open; and what the system sends (network address, DHCP host name, other services),
  which has to be solved in the system images.
- P4. After a link is removed, Circles sends nothing by which the other side could recognise this
  account. What they noted before, they keep.
- P5. Recorded traffic stays unreadable if an account's key is stolen later. Condition: the
  session was completed and its temporary keys are gone. Not against quantum computers.
- P6. A message is presented at most once. It is presented if both sides are awake together on one
  network before its end, and the storage keeps what it reported as written. Otherwise the sender
  is told that it ended.
- P7. No device needs a correct clock. A lifetime is counted by the sender's device; time switched
  off may not count.
- P8. Bytes from strangers are read only by a process without the person's files and without keys,
  except messages of fixed size: a question and an opening when connecting, and four kinds in
  linking. The other messages of linked accounts are parsed in the main service.
- P9. Published protocols and existing libraries. Putting them together is still ours, so it gets
  an outside review before any release.

**A target, not a promise:** no measurable extra standby drain. Circles looks for others only
while the device is awake, and never asks to be woken. To be measured on each device.

### Accepted limits

- Root can act as any account on its device. So can any unsandboxed program of the same user.
- Some devices log in without a password, so their key store is protected by file permissions
  only.
- Linked accounts learn when the other is on the same network, unless it hides.
- An old copy of a home put back on the same device can make a message appear again.

### Targets

An e-ink tablet (arm64, Snapdragon 636 class), an e-reader (32-bit ARMv7, i.MX6 SoloLite, touch
only), and PCs (x86-64). Mainline kernels.

## Overview

```
 Circles app ---Unix socket---+
                              |
                      +-------v---------+         +---------------------------+
                      | circles-service |<------->| circles-outside           |<-> multicast,
                      | keys, links,    | results | 1. discovery, while awake |    strangers
                      | outbox, files   |         | 2. linking, while the     |
                      +---+---------+---+         |    page is open           |
                          |         |             | no files, no private keys |
             linked peers |         |             +---------------------------+
                (TCP) <---+     SQLite, files,
                                Secret Service
```

Everything runs as the person, in their session. There is no root or system daemon. Each logged-in
account has its own service and port. Discovery and linking are separate instances of
`circles-outside`.

`circles-outside` has no secret that matters. In linking it runs the outer channel and passes on
messages of fixed size; the keys of the comparison are in the service. Whoever takes it over can
send to the network and reach local ports, but gets no secret. The service checks every address it
names, and each turn starts a new one.

## Components

"In use" means other GlassineOS repositories use it. Versions are the newest stable ones on
crates.io on 2026-12-31.

| Part | Proposal | In use | Why | Main alternative |
|---|---|---|---|---|
| Language | Rust, blocking threads | yes | memory safety for hostile input, few connections | tokio |
| Transport | TCP | – | enough for a few local peers; resume is ours anyway | QUIC |
| Secure channel | Noise, `snow` 0.10.3 | no | raw keys, no certificates; one audit (Trail of Bits, 2024, of an older version) | – |
| Linking | Matrix SAS verification, `vodozemac` 0.12.0 | no | published, has the commitment step, implemented in Rust | PAKE with a code: needs an audited library, and a code can be overheard |
| Discovery | mDNS/DNS-SD, `mdns-sd` 0.23.1, in `circles-outside` | no | widely supported; brings a thread of its own, no async | a multicast packet of our own |
| Wire encoding | CBOR, strict profile: limits before allocation, no duplicate keys. Our own small decoder (`cbor.rs`); the prototype's `ciborium` wasn't strict | no | compact, has byte strings | Protobuf |
| Storage | SQLite, `rusqlite` 0.44.0 bundled, WAL, `synchronous=FULL` | no | transactions | – |
| Key storage | freedesktop Secret Service, `oo7` 0.7.3. **Now: the account's database**, in a folder only the account can enter, because the e-reader has no Secret Service | interface yes | organization decision; async, so wrapped | blocking `zbus` |
| App to service | JSON lines on a Unix socket, `SO_PEERCRED` | yes | same as our assistant service | D-Bus |
| Start | with the session (`/etc/glassine/sway.d`): what waits has to arrive without the app being opened | yes | no systemd | session D-Bus activation |
| App UI | our `glassine-ui` with cairo on Wayland | yes | e-ink aware | GTK 4 |
| Sandboxing | Landlock (`landlock` 0.4.8) and seccomp with `libseccomp`, a C library that knows 32-bit ARM (`seccompiler` doesn't). Both are needed, and the process won't run without either. The filter keeps it from the session's sockets; Landlock does so too from ABI 9 | no | P8 | `bubblewrap`, which is in the images |
| Packaging | Alpine `apk` for three architectures | yes | | – |

Not taken: `iroh` 1.7.0. It would replace connections and discovery, but not linking, outbox or
permissions; it needs an async runtime, and its stable endpoint identity works against P3.

## How the pieces work

The exact messages, limits and order are in [protocol.md](protocol.md), with a list of what is
unsolved. It counts where this text differs.

### Keys

- One X25519 key per account and device. Step 1 signs nothing, so there is no signing key.
- Per link and direction a **recognition secret**, worked out by both sides from the two account
  keys. It is never stored, sent or changed, so nothing can get out of step.
- Later steps will need signing keys and keys used once for a mailbox. They can be sent over
  existing links. No later step may seal messages to the X25519 key alone, because that would lose
  P5.

### Linking

1. Both open "Add someone". Only then does the device announce itself to strangers, under a name
   the person chose.
2. The two outside processes open a `Noise_NN` channel, against listeners only. One person says
   yes to the other's request. Until then a request takes no place, so that a stranger can't block
   it.
3. Through it the two **services** follow the order of Matrix's `m.sas.v1`: one side commits to
   its temporary key by hash, the other sends its own, the first reveals. The derived bytes also
   cover the handshake hash of the channel, both roles, a random id of the attempt and the
   protocol version.
4. Both work out seven pictures (42 bits) from Matrix's published table of 64, which has names in
   many languages.
5. One screen shows them, and the other person taps them in order in a grid of 16. Then they
   change places. Each counts for its own device only.
6. Each sends its account's public key with a MAC from the same exchange.
7. Each person confirms, and their device keeps the link as waiting for at most 5 minutes. It
   becomes active in the first conversation (`KK`, which proves that each has the private key),
   because only a side whose person has confirmed can hold one.

`vodozemac` brings the exchange, the pictures and the MAC. The commitment and the order of
messages are our code.

### Finding each other

An account with links announces random names, a random port and the protocol version. Nothing
else, so a recording is worthless.

A device asks **every** announcer once for each announcement, with something to send or without:
it sends a fresh random question, and gets a random number and 96 short proofs, one for each link
of the announcer and random ones for the rest. A proof is an HMAC over question, number and both
network addresses with the recognition secret. If one fits, the device opens
`Noise_KK_25519_ChaChaPoly_BLAKE2s`, tied to question and number. If none fits, or there is
nothing to do, it sends an opening between two throwaway keys, which looks the same.

- **No check that a name is free.** Forged answers can keep it failing for ever, and random names
  don't need it.
- **An announcement is a hint.** Anyone can send altered copies. Only addresses on the device's
  own networks are called, and the service checks that.
- **One conversation for a link at a time.** When both connect at once, the connection of the
  lower public key stays.
- **A side reads while it writes, and sends length and data in one write.** Without the first, two
  devices with much for each other blocked for ever; without the second, small buffers stopped a
  transfer for over 10 seconds.

### Delivery

- Each message has a random 128-bit id. An acknowledgement names the id and the hash of the
  content. The same id with another hash is refused.
- **Doodles** go into the database, in one transaction with the id.
- **Files:** write to a temporary name in the destination folder, sync the file, rename, sync the
  folder, commit id and hash, and only then acknowledge. At start, what is left over from a cut is
  cleaned up.
- The sender keeps the message until the acknowledgement or its end, and names all its open ids in
  each conversation. The receiver forgets the others. Without correct clocks, a time limit for ids
  could make a message appear twice.
- Files go in chunks below Noise's 65535 bytes. Resuming asks for an offset and checks the hash of
  the whole.

### Doodles

No image codec: 1024 × 1024 grey pixels of 4 bits, uncompressed, no header: 512 KiB, always the same
size ([service.md](service.md)).

### Versions

The first encrypted message names the protocol version and the capabilities with theirs. Both use
what both know and ignore kinds they don't know. The version is also in the Noise prologue,
against downgrades.

### Tests

- Network namespaces with loss, delay and cuts; a deterministic simulation that cuts power at
  every step.
- Fuzzing of every parser of outside bytes. An attacker who relays, repeats, and tries to match
  the pictures.
- Captures from two simulated days and networks, compared for anything that matches.
- All libraries built for ARMv7 with musl, with their own tests, **before** anything is built on
  them.

## What the first review changed

- SPAKE2 with a 6-digit code and `XXpsk3` is gone. The comparison picture had no commitment step,
  so it could be forged by trying.
- Replicated values and capabilities of other packages are deferred. The "higher counter wins"
  rule could be poisoned with a stolen key.
- The process split follows who sends the bytes, not only network against files.
- P1 to P8 got their conditions, and standby became a target.

## What the second review changed

- Recognisable tags in the announcement, which could be recorded and played back elsewhere, gave
  way to question and answer.
- Its proposal had a number in the announcement. We moved that into the answer, so the
  announcement is empty.
- It wanted secrets changed once, with the last three kept. We derive them from the account keys
  instead.
- For announcers it doesn't know, it had the seeker send random bytes. Only about one in four
  random values can be a key, so we send a real opening between throwaway keys.
- The keys of the comparison moved from the outside process into the service.
- Half-confirmed links are kept and shown. The day-long pause after errors is gone.

## What the third review changed

- Choosing among three rows gave way to tapping in a grid. With rows, an attacker needed only one
  careless person of two: 5 in 9.
- Only addresses on the same network are called. A forged announcement could have made devices
  call the internet.
- A half-confirmed link lasts 5 minutes, not 7 days.
- Everybody is asked every turn, so asking no longer shows that something waits.
- Both network addresses are in the proofs, against relays between two networks.
- A new outside process each turn. No separate process for decoding doodles: they are uncompressed
  and of one size.
- P3 got its condition about stolen keys, and the spec a way to replace one.

Not taken: dropping the `NN` channel in linking, because listeners would get both account keys and
could then use "already linked" to test who knows whom; an mDNS packet of our own.

## Doubts

- **D1.** Is the recognition secret sound? It is HKDF-SHA256 over X25519 of the two account keys,
  with a label and both public keys. The same two keys are used in Noise `KK`.
- **D2.** Is question and answer sound as a whole? Can a seeker be told apart by which opening it
  sends, by time or by content?
- **D3.** Is the order of `m.sas.v1` still sound with our binding, and with the channel's hash
  coming from a process that may be taken over?
- **D4.** Do people stop when a picture is missing from the grid? Are seven taps too many?
- **D5.** Everybody asks everybody each turn, about 900 bytes for each pair. What does it cost in
  a busy café, and in battery?
- **D6.** The outside process does its work under Landlock and seccomp on x86-64, 64-bit and
  32-bit ARM devices, with a filter written by hand. Does anything change with `libseccomp`?
- **D7.** The e-reader's image keeps one network address per network, and no setting was found for
  the tablet. P3 needs changes there first.
- **D8.** `vodozemac` and Matrix's specification with its picture table are under Apache-2.0 and
  we use GPL-2.0-or-later, so the whole would be distributed under GPL-3.0 terms. Anything else to
  mind?
- **D9.** Does the storage of these devices really keep what it reports as written?
- **D10.** How does a program without root check the person's own login password, for linking as
  "Me"?

## Questions

1. Can you make a seeker or an announcer show which accounts it is linked with, other than by
   relaying live?
2. Is the derived recognition secret (D1) safe next to `KK`? If not, what would you use that also
   can't get out of step?
3. Is a parser for linked accounts in the main service acceptable (P8), given Rust, size limits
   and fuzzing?
4. What else would you cut from step 1?
5. What is missing that you needed?
