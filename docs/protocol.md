# Contract: link between two accounts, version 1

Status: third draft, 2027-01-01, after outside AI reviews of the first two. A first version that
follows it can be installed for trying out. Everything here can still change. No expert has
reviewed it: [review.md](review.md) is the way in for one. Belongs to [spec 001](../specs/001-linked-accounts/spec.md)
(what and why) and [tech-stack.md](tech-stack.md) (with which parts). Where they disagree about
bytes, order or limits, this file counts.

It covers finding, linking, checking and delivery. It names no capability: doodles and files get
contracts of their own. MUST, MUST NOT and MAY are meant strictly. A number marked *(guess)*
hasn't been measured or tried.

Section 11 lists where the code differs, and section 12 what is unsolved. A reviewer may want to start there.

## 1. Parties and terms

- **Service**: holds the account's private key, links and outbox. One for each logged-in account.
- **Outside process**: reads strangers' mDNS packets and handshakes. It has no files and no secret
  that matters. Finding is one instance, new for each turn, so that whoever takes one over has to
  start again. Each opening of "Add someone" is another. The service treats what it says like a
  stranger's words.
- **First**: the side that picked the other from its list, and in section 5 the side that opened
  the connection. **Second**: the other one.
- **Turn**: the time for which one announcement is used.
- **Seeker**, **announcer**: in section 5, the side that asks and the side that answers.
- `random(n)`: n bytes from the system's generator.
- `H(a, b, ...)`: SHA-256 over all parts, each preceded by its length as an unsigned 64-bit
  big-endian number.
- `hex(x)`: lowercase. `|` inside quotes is that character.

**Near:** an IPv4 address is near if it lies in the network of one of the device's own interfaces,
and isn't the network's own or its broadcast address. Loopback and point-to-point interfaces (VPN)
don't count. Both sides of every connection MUST be near, for the one who connects and the one who
is called, and **the service checks that itself**. Otherwise one forged announcement makes every
device nearby call a host on the internet. The device's own addresses aren't near either: links
between two accounts on one device aren't planned.

All times are counted on a monotonic clock. Nothing depends on the date, and no message carries
one.

## 2. Keys and secrets

| What | Size | Lives | Held by |
|---|---|---|---|
| Account key, X25519 | 32 bytes | as long as the account on this device | private half: the service only |
| Temporary keys of a connection | 32 bytes | one connection | who runs that connection |
| Temporary key of an attempt at linking | 32 bytes | one attempt | the service |
| Recognition secret, one per link and direction | 32 bytes | worked out when needed | both services |

**Recognition secrets are not stored, sent or changed.** Both sides work them out from the account
keys:

```
K = X25519(own private account key, other's public account key)      all zeros: refuse the key
s = HKDF-SHA256(K, no salt, "circles-recognise-1" || announcer's public key || seeker's public key, 32 bytes)
```

By `s` the seeker recognises the announcer. Each direction has its own, so that a question can't
be thrown back. Both sides always have it, whatever was lost or restored. When a link is removed,
the account no longer uses it.

Nothing is ever encrypted to an account key alone: every connection has temporary keys.

## 3. Encoding and framing

**Frame on TCP:** length as an unsigned 16-bit big-endian number, then that many bytes. The
exceptions are the fixed sizes of section 5.2. Length and content MUST go out in one write: apart,
TCP waits for a confirmation between them. With small buffers that stopped a transfer for over 10
seconds. A length of 0, or above the limit for that moment, ends the connection before anything is
allocated.

**Contents of a conversation:** CBOR, deterministic encoding (RFC 8949, section 4.2). Each message
is an array of two: its kind as a text string, and a map with text keys. Fixed-size values are
byte strings.

A receiver MUST refuse: indefinite lengths, tags, floating point, a key twice, more than 5 levels,
more than 4096 values (keys count), trailing bytes, a missing key, a value of another type or size. It MUST ignore a key it doesn't
know. An unknown kind is ignored.

**Messages of linking** have a fixed layout and size each (section 4.3), and no CBOR.

**Names** are 1 to 64 bytes of UTF-8 without control characters, line breaks or characters that
change the direction of text. A name is never proof of anything, and the screen shows it as the
other side's words.

## 4. Linking

### 4.1 Being found

While "Add someone" is open, and only then, the outside process listens on a random TCP port and
registers a DNS-SD service over mDNS:

| Part | Value |
|---|---|
| Type | `_circles-add._tcp.local.` |
| Instance and host name | `hex(random(8))` each, new for every opening of the page |
| TXT `v` | `1` |
| TXT `name` | the name the person chose for this page |

- It MUST NOT probe whether the names are free (RFC 6762, section 8.1): forged answers keep that
  failing for ever.
- Only IPv4 addresses are announced in version 1, and none of the loopback interface.
- Every announcement is an entry of its own in the other side's list, also when two show one name.

**An announcement is a hint.** Anyone can send altered copies. After a pick, the addresses and
ports seen for it are called all at once, at most 32 and only if near, for up to 6 seconds
*(guess)*. Of those that answer within 300 ms of the first, any one is taken. Wi-Fi that saves power
can lose the first packet, and the next ones follow after 1 and 3 seconds: a shorter limit failed
between two real devices.

### 4.2 Channel

First connects. The two outside processes run `Noise_NN_25519_ChaChaPoly_BLAKE2s`, prologue
`circles-link-1`, with empty payloads, and then pass on messages between the two services. This
keeps names and keys from listeners; the pictures stop everybody else. `hh` is the handshake hash,
which the service gets from its outside process.

**Who only connects takes no place.** Second keeps up to 8 connections that have sent `start`, one
for each address, and its person chooses among the names. Handshake and `start` have 3 seconds.
After the choice all others are closed.

### 4.3 Order

| # | From | Kind | Layout | Size | The receiving service |
|---|---|---|---|---|---|
| 1 | first | `start` | 1, attempt (16), NAME | 82 | shows its person who asks |
| 2 | second, after a yes | `commit` | 2, H("circles-commit", "circles-link-1", hh, attempt, S) | 33 | keeps it |
| 3 | first | `key` | 3, F | 33 | works out the pictures |
| 4 | second | `key` | 3, S | 33 | checks S against 2, then works out the pictures |
| 5 | second, after its person's choice | `identity` | 4, NAME, account key (32), mac (32) | 130 | checks it, then asks its own person |
| 6 | first, after its person's choice | `identity` | the same | 130 | checks it |

- The first byte is the kind. NAME is one byte of length and 64 bytes, filled up with zeros.
  Another size, kind or filling is refused, by the outside process and again by the service.
- F and S are the temporary public keys of this attempt, `attempt` is random(16). **Their private
  halves are in the services.** So someone who takes over an outside process learns no secret and
  can't link themselves unnoticed. They can send to the network and reach local ports, until the
  process ends.
- First refuses an `identity` with another name than the one its person picked, second one with
  another name than in `start`.
- Any other order, a second message of a kind, a failed check, one's own account key, or a key with
  which X25519 gives all zeros (a point of low order) ends the attempt.

### 4.4 Pictures and MAC

This follows Matrix's `m.sas.v1`, with a binding of our own:

```
info     = hex(H("circles-sas", "circles-link-1", hh, attempt, F, S))
K        = X25519(own temporary private key, other's temporary public key)
pictures = the first 42 bits of HKDF-SHA256(K, no salt, info, 6 bytes), as 7 numbers of 6 bits
mackey   = HKDF-SHA256(K, no salt, "circles-identity|" ROLE "|" info, 32 bytes)
mac      = HMAC-SHA256(mackey, hex(H("peer", name, account key)))
```

ROLE is `first` or `second`, for the side that sends the MAC. The numbers point into the table of
64 emoji in Matrix's specification, with its translated names. The MAC is needed: the service has
the account key from the outside process.

### 4.5 Comparing

1. First's screen shows the seven pictures. Second's shows a grid of 16 different ones, and its
   person taps the seven in order.
2. Only when message 5 has arrived do they change places.
3. The grid has all of the right pictures and random others, in random order. A picture can come
   twice in the seven.
4. Taps can be taken back until the seventh. The screen MUST NOT say whether a tap was right.
5. **"A picture is missing" is always there**, as large as a picture, and says what to do then.
6. Seven wrong taps, or a missing picture, end the attempt.

**Why not choose among rows:** each side counts for itself. Someone in the middle needs only one
careless person, who picks the right one of three rows 1 time in 3. That one of two does is 5 in
9. In the grid, on average fewer than 2 of the 7 pictures on the other screen are there under
attack. All 7 are there by chance about once in 16,000 attempts; the tapped order is refused even
then. Who taps blindly is right 1 time in 16^7.

Without its person's choice a side never sends its `identity`.

### 4.6 Confirming

Each person sees the other's name, picks the ring and sees what is switched on. For "Me" the login
password is asked. Then their service stores the link as **waiting**, durably, and both outside
processes end.

- Until 5 minutes *(guess)* after message 6, a waiting link is announced and looked for like any
  other (section 5). Nothing after `hello` happens on it until it is active. **Then it is
  deleted.** Longer would be worse: this device would show itself on every network to whoever
  holds that key, and the other person may have stopped because something was wrong.
- `hello` has the ring that its person picked. Since a side sends it only for a stored link,
  receiving one shows that the other person has confirmed, and the conversation itself shows that
  they hold the private key. The link is then **active**, durably, and the conversation goes on.
  The ring is "me" only if both said so.
- Meanwhile Circles shows "waiting for NAME to confirm", with a way to withdraw.
- If the network fails for the rest of that time just after one `hello` has arrived, one side has
  an active link and the other none. It looks like a silent removal, and linking again repairs it.
- **The key is linked already:** nothing about that link changes, and the person is told.

**Time limits:** 2 minutes from the choice of 4.2 to message 6, then the 5 minutes above for both
confirmations and the first conversation. A restart of the service ends an attempt and deletes a
waiting link. One attempt at a time.

### 4.7 Both pick each other

While the page is open, a device can be picked and can pick. If both persons pick each other before
either answers, both have said yes. Each side then knows two attempts: its own, and one from a
`start` with the name its person picked. **The one with the lower `attempt`, compared as bytes, goes
on**, the other is closed, and nobody is asked again. The name decides nothing but this order: the
pictures are compared all the same.

## 5. Finding and connecting

### 5.1 Announcement

An account with at least one link that isn't hiding announces while the device is awake:

| Part | Value |
|---|---|
| Type | `_circles._tcp.local.` |
| Instance and host name | `hex(random(8))` each, new every turn |
| Port | a random one, new every turn |
| TXT `v` | `1` |

**That is all of it.** It says that somebody here uses Circles. So a recording of it is worth
nothing.

- A turn ends after 15 minutes *(guess)*, on waking, and on a change of network: another own
  address, another gateway, or the connection was lost. Nothing else starts a turn, or it would
  show what else happened. The port of the turn before stays open for one more turn, except after
  a change of network.
- No probing, IPv4 only, not on the loopback interface, as in 4.1.

An account without links, or one that hides, has no listener, no announcement and no search.

### 5.2 Asking who is there

**Every account with links asks every near announcer once for each announcement, whether it has
something to send or not.** Asking only when there is work would show that there is. Asking only
those it hopes to find would show whom it knows.

After a new link, everybody near is asked once more: whoever is linked now was a stranger when they
were asked. It shows nothing that the linking hasn't shown already.

Who was recognised is remembered with address and port until their turn ends. When there is
something to do for them then, a message to offer, an accepted one to fetch, an answer to give, a
link that waits, the seeker asks that one address again and goes on.

| # | From | Bytes | Content |
|---|---|---|---|
| 1 | seeker | 32 | `c` = random(32) |
| 2 | announcer | 784 | `n` = random(16), then 96 proofs of 8 bytes, sorted by value |
| 3 | seeker | 56 | `connect` (8), then message 1 of the Noise handshake (48) |
| 4 | announcer | 48 | message 2 |

```
prove   = the first 8 bytes of HMAC-SHA256(s, "prove"   || 0x00 || c || n || A || B)      s: seeker recognises announcer
connect = the first 8 bytes of HMAC-SHA256(s, "connect" || 0x00 || c || n || A || B)      the same s
```

A and B are the IPv4 addresses of seeker and announcer, 4 bytes each, as this side sees them on
the connection. Someone who relays between two networks changes them, and nothing is recognised.

- **2:** one proof for each link of the announcer, and random ones up to 96. An account has at
  most 96 links. Everybody who asks gets an answer of this size. To all but a linked account it is
  random.
- **3, recognised:** the handshake is `Noise_KK_25519_ChaChaPoly_BLAKE2s` with the prologue
  `circles-1` || c || n, empty payloads.
- **3, not recognised, or nothing to do:** random(8) and a real message 1 of the same handshake
  between two key pairs made for this and thrown away. Random bytes would show: only about one in
  four can be a key at all. The seeker then waits for message 4 as it would for a real one.
- **4:** if `connect` fits no link, the announcer does the same work with keys made for this,
  sends nothing, and closes. The same for a failed handshake.

The announcer proves first, but only to someone who already knows the secret. The seeker shows
itself only to someone who answered its own fresh question. So neither a recorded announcement,
nor a recorded answer, nor a recorded opening does anything. From then on each frame is one Noise
transport message of at most 65535 bytes.

### 5.3 How often

- Without a full answer, an announcer is asked twice more. At most 32 are asked in 5 minutes, in
  random order, 8 at a time *(guess)*. Connecting has 3.5 seconds, each further
  step 5.
- After a failed conversation: 5 seconds, then 30, then 5 minutes *(guess)*.
- After a good one that left something the other side doesn't take now: 5 minutes, or something new.
  Without that rule the two would call each other without a pause.
- When another conversation with them was going on: 1 second *(guess)*. It may have begun before what
  waits now.
- When a person switches something on or off for a link, the other side is called once, so that what
  waited for it comes at once.
- An announcer answers at most 10 questions a second for each address, and has at most 16
  connections before `hello`, 4 of them for one address *(guess)*. When full it takes no new ones.
  Dropping the oldest would let a flood push out the real peer.

### 5.4 One conversation for each link

- A connection counts as a conversation only after the seeker's `hello` was read. Before that it
  MUST NOT keep others out.
- If both have connected, the connection opened by the account with the lower public key stays,
  compared as bytes. The other is closed.

## 6. Conversation

### 6.1 Sending and reading

**A side MUST go on reading while it writes.** Otherwise two sides that both have much to send
wait for each other for ever. A side that waits for bytes, or can't get rid of its own, for 10
seconds *(guess)* ends the conversation.

**What waits to be written MUST have a limit.** An account could otherwise ask for the same bytes again
and again without reading them, and fill the memory. More than 4 MiB *(guess)* ends the conversation.
An honest side asks for the next piece only when it has the last one (8.2), and stays far below.

### 6.2 Order

Each side sends, in this order:

1. `hello`. The announcer sends its own only after it has read the seeker's.
2. `outstanding`, one or more
3. `offer` for each message the other can take, then whatever the other side asks for
4. `idle`, when the other side has answered every offer and nothing is on its way here

`idle` is final: afterwards a side only answers. When both have sent it, both close. A side that
gets something new to do after its `idle` connects again.

### 6.3 Messages

| Kind | Content | Meaning |
|---|---|---|
| `hello` | `v`: highest version, `ring`: `me` or `friend`, `caps`: list of `{id, major, roles}` | what this account switched on for this link; roles are what this side does: `send`, `receive` |
| `outstanding` | `ids`: up to 2000, `last`: true or false | section 8.3 |
| `offer` | `id`: 16 bytes, `cap`, `major`, `len`, `hash`: 32 bytes, `about`: map of at most 1 KiB, and optionally `ref`: 16 bytes | "I have this for you". `about` belongs to the capability. `ref` is the id of an earlier message of this link, in either direction |
| `want` | `id`, `from`, `len` | "send me these bytes", at most 256 KiB |
| `chunk` | `id`, `from`, `data`: 1 to 60,000 bytes | |
| `ack` | `id`, `hash` | stored safely |
| `later` | `id` | the person is being asked |
| `refused` | `id`, `why`: `declined`, `off`, `too-big`, `no-room`, `too-many`, `damaged` | final for this id |
| `gone` | `id` | no longer there: ended or withdrawn |
| `idle` | – | |

`caps` has at most 64 entries. An id is a reversed domain name of at most 128 bytes. Lengths and
offsets are unsigned and at most 2^48. `hash` is `H(content)`. An unknown `why` counts as
`declined`.

### 6.4 Versions

The prologue says which version is in use. TXT `v` only helps to choose and can be forged. If both
`hello` name a higher version than the one in use, the conversation ends: someone changed the
announcement.

Two sides use a capability if both list it with the same major version, one with `send` and the
other with `receive`. Everything about it is checked again by the receiving side for each message.

**A message can refer to an earlier one** with `ref`. The protocol passes it on and gives it no
meaning: it doesn't check that there is such a message. A capability can say that messages with `ref`
go either way, whatever the roles, as long as both sides list it: so an answer can reach a side that
only sends. Who doesn't know `ref` ignores it. It can't be changed later: what the first `offer` of an id
said counts.

## 7. Removing a link

The link, its outbox, ids and open questions are deleted at once, in one transaction. From then on
`prove` for it is never sent, and `connect` with its secret fits nothing. The other side gets what
a stranger gets. It isn't told.

The secret comes from the keys, so linking the same two accounts again brings the same one back.
That is harmless: it only works while both use it.

## 8. Delivery

### 8.1 Sender

1. The content is copied and stored with a fresh random id, the capability, its length, its hash
   and its remaining time. Only then is it "sent". At most 1000 messages wait for one link; more
   are refused to the person.
2. It is offered in every conversation in which the other side can receive it.
3. It leaves the outbox on `ack` with the right hash, on `refused`, at its end, when withdrawn, or
   with the link. An `ack` with another hash ends the conversation and changes nothing.
4. The remaining time is at most 30 days. It is counted while the service runs, and written down
   at least once an hour *(guess)*. Time asleep counts where the system can tell; time switched
   off may not. If an `ack` was lost, a message that ended may have arrived all the same. The
   sender is told so before sending it again.
5. A `want` for an id that isn't there is answered with `gone`.

### 8.2 Receiver

For each `offer`, in this order:

| Case | Answer |
|---|---|
| Stored before, same hash | `ack` |
| Known id with another hash, length or capability | end the conversation |
| Capability not switched on for this link | `refused: off` |
| Too long for the capability, no room, too many waiting | `refused` with the reason |
| Declined before | `refused: declined` |
| Needs a yes that isn't there yet | `later`. It is asked once, however often it is offered |
| Else | `want`, from the first byte that is missing |

- Before the first `want`, the receiver stores id, capability, length and hash. It then takes only
  what it asked for, in order: another `chunk` ends the conversation.
- It asks for at most 256 KiB at a time, and for one message at a time. So a small one doesn't
  wait behind a big one for long: smaller messages first.
- What counts as "there" is only what was synced: first the bytes, then how many. After a restart
  the rest is cut off. Else a tail that never reached the storage spoils the whole.
- When all bytes are there, it checks the hash. If wrong, it throws the content away and may ask
  again, 3 times in all, then `refused: damaged`.
- Content and id are stored **in one step, durably**, and only then does `ack` go out. For a
  database that is one transaction. For files: write under a temporary name in the target folder,
  sync, rename, sync the folder, commit the id, `ack`.
- After an accepted question the content is fetched in the same conversation, or the receiver
  connects as in 5.2.

### 8.3 Forgetting ids

The receiver has to remember what it stored, or a lost `ack` makes a message appear twice. It
can't do that by time: a sender that was switched off for a year may offer the message again. So
the sender says what is still open:

- `outstanding` names **every** id in the outbox for this link, also those it doesn't offer now.
  The last one has `last: true`.
- The receiver then forgets every stored, declined or waiting id that isn't among them. Open
  questions and half-received content with such an id go too. That is how a withdrawn or ended
  message disappears there.
- A stored id among them is answered with `ack` at once.
- Ids that come up later in the conversation are new, and stay until the next `outstanding`.

An id is never used again. More than 1000 ids in all, or 10,000 messages in one conversation
*(guess)*, ends it.

## 9. Errors

- Every broken rule ends the conversation, or the attempt. The other side gets no reason; its
  person sees only what happened, for example "Linking didn't work". The local log says which
  rule, without names or content.
- What was stored before the error stays. The next conversation goes on from there.
- A conversation is never repaired. There is no message for errors.
- There is no longer pause than in 5.3. Someone on the network can break any connection, and a
  longer one would let them turn a moment into a day.

## 10. Properties a test must show

**P** marks what the prototype's tests show already.

1. In linking, a changed, repeated, left-out or reordered message never gives a link. With someone
   in the middle, both see different pictures. **P** *(changed messages and someone in the
   middle)*
2. The same when the attacker is the outside process. **P**
3. A side that hasn't chosen never vouches. A key without a MAC from this attempt is refused.
   **P**
4. A recorded announcement, answer or opening gives an attacker the same as no recording. **P**
5. Unknown tag, removed link and failed handshake can't be told apart, by content or size, and
   hardly by time.
6. Nobody without a link can keep the real peer out of a conversation by connecting.
7. Nothing in the packets of two turns is the same, except the network address and constants.
   **P**
8. A cut at every step of section 8, on either side, gives each message exactly once. **P**
9. An `ack` lost before a year switched off doesn't make a message appear twice. **P** *(without
   the year)*
10. 20 large messages each way at the same time all arrive, with small buffers too. **P**
11. A link that the other person never confirms is gone after its time, and nothing recognises it
    from then on. **P**
12. After the link is removed, everything of section 7 is gone.
13. An announcement with an address that isn't near draws out no connection. **P** *(the rule for
    addresses)*
14. A device asks the same, with something to send and without. **P**
15. With someone in the middle, the grid hardly ever has all the pictures of the other screen.
    **P**
16. Different addresses on the two sides: nothing is recognised. **P**

Fixed values for `H`, `s` and both tags are in `crates/core/src/channel.rs`, checked against a second
implementation. Those for the commitment, `info`, pictures and MAC are still missing: the library makes
its own temporary keys.

Sealed messages, which a third device can carry, are designed in [helper.md](helper.md), part A. They
aren't part of this version.

## 11. Where the code differs

`crates/core` and `crates/service`, 2027-01-02:

| Section | Code |
|---|---|
| 4.2 | A connection takes one of the 8 places as soon as it is open, not only after its `start`. Each step has 5 seconds and not 3 for all. So 8 addresses that only connect can keep others out for some seconds, again and again |
| 4.6 | No login password is asked for "Me" |
| 6.4 | A higher version in both `hello` isn't noticed yet. There is only version 1 |
| 2 | The private key is in the account's database, readable by the account only |

[review.md](review.md) lists what the tests show for each property of section 10. The prototype's
differences are in [prototype.md](prototype.md).

`ref` and its use by proposals ([proposals.md](proposals.md)) came on 2027-01-02, after the reviews that
[review.md](review.md) lists.

## 12. Unsolved

1. **Someone who relays live.** With one device near Clara and one near Lena, both passing on
   every byte at once, they can make the two devices recognise each other, and learn that they are
   linked. They can't read anything. The addresses in the proofs (5.2) stop that between most
   networks. They don't where both use the same range, as many home routers do by default: there
   the relay can take the right addresses.
2. **A conversation can be seen**, and with it which two addresses talk, when and how much. For a
   household the pattern may be the same every day. Message 4 comes only when the recognition
   worked.
3. **A stolen account key finds old traces.** Someone asks every device they meet and keeps the
   answers. If they later copy Lena's key and links, they can work out which answers came from
   Clara's device, so where and when it was there. That goes on until Clara removes the link.
   Every secret that both sides can work out at any time has this weakness. What was said stays
   unreadable.
4. **Is the recognition secret sound?** It comes from the same two account keys as the Noise KK
   handshake, with another label. An AI review found no attack, and no proof either. It is our own
   construction, and a human expert has to look at it before a release.
5. **People.** Seven taps are acceptable to the maintainer. Whether others understand what to do
   when a picture is missing needs a try before a release. Wrong taps never make a link, so this
   is about being clear, not about safety.
6. **Two accounts on one device can be counted.** Both announce from one network address. A shared
   process for all accounts would hide that, but is a system service. To be looked at again with
   the household step.
7. **Being a Circles device is visible**, and where few have it, that alone says a lot. The sizes
   and times of frames show what kind of thing is sent.
8. **Flooding.** Forged announcements can crowd out the real ones, and connections can fill the
   places. Someone on the network can always jam it.
9. **IPv6-only networks** don't work in version 1. IPv6 addresses can identify a device, so this
   needs care.
10. **All numbers marked** *(guess)*.
