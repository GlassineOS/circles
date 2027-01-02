# Design: sealed messages and helpers

Status: design settled 2027-01-01, **not built, and not planned for now**. Belongs to
[spec 002](../specs/002-helper/spec.md) (what and why). It builds on [protocol.md](protocol.md),
whose terms and rules hold here. How the published parts are put together is our own work: it
needs a human expert's review before a release. A number marked *(guess)* hasn't been measured.

Part A is general and names no capability. It moves into protocol.md when it is built. Part B is
one capability that uses it. Part C is the helper without a screen.

## The idea in short

- At a direct meeting, Lena's device gives Clara's a stock of one-time keys.
- For each message Clara's device takes one of them, makes fresh temporary keys, seals the message
  and throws its temporary keys away. Lena's device throws the one-time key away after opening.
- **No message builds on the one before.** So nothing has to stay in step, messages can arrive in any
  order, and a device put back from an older copy never encrypts two messages with one key.
- Lena's sealed receipt brings a new one-time key along. Two devices that never meet again don't
  run out.

## Part A: sealed messages

### A.1 Parts

| For | Part |
|---|---|
| Sealing a message | the first message of an Olm session (3DH, AES-256, HMAC-SHA-256), `vodozemac` 0.12.0 |
| Large content | ChaCha20-Poly1305 with a random key for each content, a crate that the secure channel uses already |

An Olm session is used for exactly one message and then thrown away. The usual way, one long
session for each link, is **rejected**: its state moves with every message, so an older copy of
the sender's home would use message keys a second time, and that can't always be noticed.

Also rejected: sealing to the account key alone (who steals it later can open everything), one
reusable key until the next meeting (the same for two devices that never meet), and keys of our own
making.

### A.2 Sealing sets

For each link an account has a **sealing set** of its own: a random id (16 bytes), an Olm identity
key and one-time keys. It is not derived from the account key. The other side learns the public
halves in a conversation (protocol.md, section 6), so it knows whose they are.

Three new kinds, sent after `outstanding` and before the first `offer`. Versions without them ignore
them:

| Kind | Content | Meaning |
|---|---|---|
| `seal-state` | `have`: id of the set I have from you, or nothing; `left`: how many of its keys I haven't used | |
| `seal-keys` | `set`, `identity`: 32 bytes, `keys`: 50 *(guess)* of 32 bytes | my new set |
| `seal-ok` | `set` | I have stored it and deleted the one before |

- A side answers `seal-state` with a new set if the other has none or another than the current one,
  if a key of it was used in either side's view, or if it is older than 30 days. So every meeting
  puts right what a restored copy or a lost message broke.
- The old set is kept until `seal-ok`, then deleted. What is still sealed with it is void. The
  sender has its own copy, and delivers it in this conversation or seals it again.
- Sets are exchanged on every link, also without a helper. It costs about 1.7 KB.

### A.3 Sealing

1. Take an unused key of the other side's set and note it as used, **durably, before anything else**.
   If there is none, the message waits on this device as before.
2. Make a one-time key of the own set for the receipt.
3. Start an Olm session with both, seal the envelope, throw the session away.
4. Store the sealed bytes. They are sent as they are, and never made a second time. If making them was
   cut off, they are thrown away and everything starts again at 1, with new keys.

**Envelope**, CBOR as in protocol.md, section 3:

| Key | Content |
|---|---|
| `v` | 1 |
| `from`, `to` | both account keys. Others than those of this link: refused |
| `id`, `cap`, `major`, `len`, `hash`, `about` | as in `offer`. **The id is that of the message in the outbox**, whatever way it takes |
| `reply` | one-time key for the receipt |
| `data` or `key` | the content up to 48 KiB, or the key of the body |
| `pad` | zeros, up to the next 4 KiB *(guess)* |

**Body**, for larger content: pieces of 64 KiB, filled up with zeros to a whole piece. Each is
ChaCha20-Poly1305 with the piece's number as nonce, and `more` or `last` as additional data. The key
is random(32), for this body only.

**Sealed message** = set id (16) || length of the sealed envelope (4) || sealed envelope || body.

### A.4 Opening

1. An unknown set or a used key: throw it away. That isn't an error, the sender still has the
   message.
2. Open the envelope and check it like an `offer` (protocol.md, section 8.2): switches, size,
   room, known ids. An id that is stored already is only answered with a receipt.
3. If the person has to be asked, keep the envelope's content and ask. The body is fetched after the
   yes.
4. Open the body piece by piece, check length and `hash`, store content and id as in 8.2.
5. **Only then delete the one-time key**, durably. After a cut in between, the message is opened
   again and recognised by its id.
6. Make the receipt.

An id is forgotten as in protocol.md, section 8.3. A copy that is still at a helper then can't come
back: the meeting in which it was delivered directly has replaced the set (A.2).

Once a question has been asked, its one-time key can go at once, as the body's key is stored with
the question.

### A.5 Receipt

Sealed like a message, with the key from `reply`, and without a `reply` of its own:

| Key | Content |
|---|---|
| `id`, `hash` | of the message |
| `result` | `stored`, or a reason as in `refused` |
| `next` | a new one-time key of the recipient's set, for the one that was used |

Only a receipt, or an answer in a direct conversation, takes a message from the outbox. A receipt
with another hash is thrown away.

### A.6 Where the keys are

The sets are in a file of their own, **which backups leave out**. A home put back then has no set,
and gets new ones at the next meeting. This matters for more than order: someone with an older copy
of the keys, and with what a helper set aside, could open messages that were received long ago.
A.2 to A.4 stay safe for the sender also if somebody copies the whole home by hand.

## Part B: keeping, `org.glassine.Keep`, version 1

The helper is a linked account. What it gets and hands on are ordinary messages of protocol.md, and
only the content of `put` and `give` is sealed. `about` says what they are:

| `about.do` | From, to | Further | Content |
|---|---|---|---|
| `with` | member, helper | – | list of the account keys it exchanges messages with here; replaces the one before |
| `put` | member, helper | `for`: account key, `left`: seconds | sealed message or receipt |
| `give` | helper, member | `from`: account key, `left` | the same bytes |
| `drop` | member, helper | `put`: id of that message | – |
| `taken` | helper, member | `put` | – |

### B.1 Which helper

When two linked accounts meet, each sends `seal-helpers`: exactly 8 values of 16 bytes, sorted.
For each helper it uses it is the start of `HMAC-SHA256(handshake hash, "helper" || helper's account
key)`, the rest are random. Who knows the same helper recognises it. Nobody else learns which it is,
or how many there are, and the values differ at every meeting. An account uses at most 8.

Of several common helpers one is used at a time: the one seen last. When it hasn't been seen for a
day *(guess)*, the next message goes to another.

### B.2 The helper's rules

- It keeps something only if **both have named each other** in `with`. Otherwise it answers
  `refused: no-room`, the same as when it is full. So nobody can find out who else uses it, and
  nobody's box is filled by someone they haven't named.
- When one takes the other from its list, everything between the two is deleted, both ways.
- Space: 1 GiB in all at first *(guess)*, a quarter of it for one sender, never the last 10 % of the
  storage. Receipts are small and always have room, up to 1000 for each member.
- It counts `left` down while it runs, as in protocol.md 8.1, and deletes at the end.
- It deletes after the recipient's `ack` and tells the sender `taken`. That shows as "handed on",
  **never as "Delivered"**.
- One stop: `put` is only for an account linked to this helper, and it never puts anything to
  another helper.

### B.3 The sender

1. A message goes to the helper if its recipient isn't found within 10 seconds *(guess)*, and its
   capability allows it to arrive late.
2. It stays in the own outbox until the receipt, its end, or its withdrawal.
3. When the two meet, it is delivered directly as always, and the helper gets `drop`.
4. Withdrawing sends `drop`. If the receipt says `stored`, the person is told it was too late.

## Part C: a helper without a screen

- A package of its own, without the app, that nothing installs by itself. A system service with its
  own system user, its data in `/var/lib`, started with the device.
- It has one account, named after the device, and offers only `org.glassine.Keep`. The code is the
  same `core`, with the same lockdown of the outside process.
- The command `circles-helper` talks to it over a socket that only root can open: `link`, `list`,
  `unlink`, `on`, `off`, `space`, `status`.
- `link` runs the linking of protocol.md, section 4, unchanged. In place of pictures it prints their
  numbered names, and the emoji beside them if the terminal says it uses UTF-8 and isn't the plain
  console. For the grid it lists 16 numbered names and takes seven numbers, or `0` for "one is
  missing". `--language` chooses the names.
- It refuses without a terminal, has no option that confirms, and prints names from the network only
  after the check of protocol.md, section 3.
- A person's account on the same device can't use it, because links within one device aren't planned
  (protocol.md, section 1). On a home server that hardly matters. On a desktop the person's own
  account is the helper.

## What can go wrong

| Event | What happens |
|---|---|
| The sender's home is put back from an older copy | Without the sets: messages wait for the next meeting. With them: a one-time key may be used twice, but with fresh temporary keys, so no message key is used twice. The first to arrive opens, the other doesn't and is delivered directly |
| The recipient's home is put back | New messages may not open and are delivered directly. A dishonest helper could hand on again what this copy doesn't have yet |
| The helper loses, changes, repeats or swaps | It doesn't open, or is recognised by its id. The sender has its copy |
| The helper keeps back a receipt | The sender reads "handed on" and not "Delivered", until they meet |
| The helper hands on late | The message appears late. What may not be late never goes there |
| All one-time keys are used, 50 messages without a receipt | Further ones wait on the sender's device |
| A reply comes before what it refers to, such as a withdrawal before its proposal ([spec 003](../specs/003-proposals/spec.md)) | **Not solved here yet.** The recipient has to remember the withdrawal for as long as a helper could still hand on the proposal. Between two devices directly it can't happen |
| A power cut at any step | A.3 step 4 and A.4 step 5: sealed again with new keys, or opened again and recognised |
| The recipient's keys are stolen | What is in the box opens, and what is sealed with the keys that are left, until the next meeting. What was received before doesn't |

## Checked

In a throwaway program with `vodozemac` 0.12.0, 2027-01-01:

- Two messages from a sender and its older copy, with one one-time key: other temporary keys, other
  session. The first opens, the second is refused, and so is the first when it is repeated.
- A message from another identity, and a changed one, are refused **and don't use up the key**: the
  real one still opens.
- 50 messages opened in reverse order.
- A recipient put back from an older copy opens an old message again, so leaving the keys out of
  backups is needed (A.6).
- Sealing adds about 160 to 170 bytes.

## To be looked at by an expert

1. **The composition**: Olm's first message as the only one of its session, the two account keys
   inside the envelope, and the sets told over the Noise channel.
2. **Who steals Lena's keys can also write to her as Clara.** Olm's key agreement doesn't prevent
   that. They can't write to anyone else as Clara.
3. **Olm shortens its check value to 8 bytes.** Guessing it is out of reach for someone who has to
   send each try to a device, which then does the work once for each. A limit on failed tries for
   each helper is still wise.
4. **No protection against quantum computers**, as in the rest of Circles. A helper's operator can
   set sealed messages aside for later.
5. **What the helper sees** can't be avoided with one stop: who, with whom, when, and the size to the
   next 4 or 64 KiB. It can also tell receipts from messages by their size and order.

## Tests, when it is built

Those of spec 002, and fixed values for the envelope, the body and `seal-helpers`, checked against a
second implementation.
