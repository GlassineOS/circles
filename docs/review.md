# For an expert reviewer

Status: 2027-01-02. Start here if you know cryptographic protocols and are willing to look at
Circles. Everything you need is in this repository. The request you got names the commit.

## What we ask

Circles links two people's devices on a local network, without a server, and lets them exchange
small pictures and files. The published parts are Noise, Matrix's SAS verification and HMAC. **How
they are put together is our own, and nobody who knows the field has looked at it.** The code and the
documents were written largely with AI agents, and the three reviews so far were by AIs too.

We'd like to know:

1. Is the composition sound, and where isn't it?
2. What has to change before people other than the maintainer use it?
3. Which of our claims are too strong?

A short answer to one question below helps as much as a full review. "Replace this part by X" is a
welcome answer. Nothing has to stay as it is: the only users today are the maintainer's own devices,
and the protocol may change without regard for older versions.

## Where to begin

| If you have | Read |
|---|---|
| little time | questions 1 to 4 below, with [protocol.md](protocol.md), sections 2, 4 and 5.2 |
| more | all of protocol.md, then `link.rs` and `channel.rs` |
| a lot | the rest of the code, in the order below |

[tech-stack.md](tech-stack.md) has the promises with their conditions (P1 to P9) and what earlier
reviews changed. [Spec 001](../specs/001-linked-accounts/spec.md) says what it is for.

| Code | Lines, about | What |
|---|---|---|
| `crates/core/src/link.rs`, `channel.rs`, `lib.rs` | 700 | linking, recognition, the secure channel, keys |
| `crates/service/src/adding.rs`, `outside.rs`, `node.rs`, `near.rs`, `wire.rs`, `sandbox.rs` | 1600 | who may connect, the process strangers reach, its lockdown |
| `crates/core/src/talk.rs`, `store.rs`, `cbor.rs`, `files.rs` | 1800 | a conversation, delivery, decoding, storage |

`core` opens no connection, so everything in it can be driven from a test. `tools/run make check` runs
the tests in a container, `make nettest` two accounts and a stranger on a virtual network. Both
need Docker.

## The protocol on one page

- **Keys:** one long-lived X25519 key for each account on a device. No signing key, no certificates.
- **Linking** (section 4): `Noise_NN` between two sandboxed processes, against listeners only. Inside
  it the order of `m.sas.v1`: the second side commits to its temporary key, the first sends its own,
  the second reveals. 42 bits become seven pictures of 64. One screen shows them, the other person
  taps them in order in a grid of 16, then the other way round. Only then does a side send its account key
  with a MAC from the same exchange.
- **Recognition** (section 5.2): announcements are empty. A seeker sends 32 random bytes. The
  announcer answers with a nonce and 96 tags of 8 bytes, one for each link and random ones. The tag's
  key is HKDF-SHA256 over the static-static X25519 of both account keys. If one fits, the seeker
  sends a tag of its own and opens `Noise_KK`, tied to question and nonce. If not, it sends the same
  between throwaway keys.
- **Conversation** (sections 6 and 8): strict CBOR over Noise; a message counts as delivered once the
  other side has stored it.

## Who attacks

| Attacker | Can | Should not |
|---|---|---|
| A stranger on the network | read, change, drop, repeat and make up everything; be in many places at once | link unnoticed, read, learn a name outside linking, recognise a device on another day |
| The outside process, taken over | everything a stranger can, and talk to the service in its own lines | get a key, link unnoticed |
| A linked person | speak the whole protocol; send broken or huge messages | reach another link, the files, or more than was switched on |
| A removed person | keep everything they noted | recognise this account again |
| Someone with a stolen account key | pose as that account | read what was recorded before |

**Given up, knowingly:** root and any program of the same user that isn't sandboxed; jamming; a live
relay between two networks with the same address range; who talks when; quantum computers.

## Questions, most important first

1. **The same static keys in two places.** `K = X25519(account, account)` goes into Noise KK
   (HKDF-BLAKE2s, by the handshake) and into the recognition secret (HKDF-SHA256, own label, both
   public keys). Is that safe side by side? We have no proof. What would you use instead that can't
   get out of step between two devices? (2, 5.2; `channel.rs`, `secret`)
2. **Question and answer as a whole.** Can anyone without a linked key learn which accounts are
   linked, or tell a real opening from a made-up one, by content, size, order or time? Are tags of 8
   bytes enough, with a fresh nonce for each question? (5.2)
3. **Our binding of the SAS.** The commitment and the derived bytes cover the channel's handshake hash,
   the attempt's id, both temporary keys and the version. The hash comes from a process that may belong
   to the attacker. Does the order still give one try in 2^42? (4.3, 4.4)
4. **The account key in linking** is vouched for by the MAC, but that its sender holds the private key
   shows only in the first `KK` conversation. Until then the link is "waiting", for 5 minutes at most.
   Is there a way to misuse that, for example by vouching for somebody else's key? (4.6)
5. **Recognition has no forward secrecy.** With a stolen account key and its links, recorded answers
   show where the other device was. We found no way out without state that can be lost. Is there one?
   (12.3)
6. **`KK` for the conversation.** Are its properties enough here, above all when a static key was stolen
   and the attacker poses as others towards its owner? Should the keys be renewed during long
   transfers?
7. **People.** Is "tap seven in order in a grid of 16, or say that one is missing" as good as we
   claim, or is there a better known way? (4.5)
8. **Linked accounts are parsed in the process that has the keys** (decoder in `cbor.rs`, Rust without
   `unsafe`, limits on sizes, depth and number of values). Acceptable?

A ninth, if you have time left: [helper.md](helper.md) is a design for messages that a third device
carries, sealed each by itself with Olm's first message. It isn't built. A word on whether the idea
holds would save us from building the wrong thing.

## What we already know

**Unsolved in the protocol:** section 12 of protocol.md. **Where the code differs from it:** section 11.

Found in our own reading, and left for your judgement:

- **Private keys aren't erased from memory**, and `Keys` can be copied. The account key is in the
  account's database, in a folder only the account can enter, and not in a key store.
- **Two encodings of one X25519 key** (the unused highest bit) count as two accounts. We see no gain
  for an attacker: the handshake covers the bytes, and the private key is still needed.
- **Tags are compared in ordinary time.** Each question has a new nonce and one try, so we think that
  nothing can be learnt step by step.
- **The time of an answer** grows a little with the number of links, and nobody has measured what can
  be told from it.
- **No limit on attempts at linking**, except that a person has to start and tap each one.
- **The lockdown's filter** doesn't look at the arguments of `clone` and `ioctl`, and allows netlink
  sockets. The outside process can send UDP to any address.

Found while this page was written, and fixed: linking refused an account key of zeros but not the
other points of low order. The link never worked, since recognition refuses such keys, but it was
stored for up to 5 minutes.

Found on 2027-01-02 while an AI review was checked against the code, and fixed: a linked account could ask for
the same waiting message thousands of times without reading the answers, and the service kept them
all in memory, up to 2.5 GB. From that review itself: a limit on the number of values in a message,
and frame numbers that only the channel counts.

## What the tests show

The numbers are those of protocol.md, section 10. "Core" is without a network, "net" on a virtual one.

| # | Property | Shown by | Gap |
|---|---|---|---|
| 1 | changed messages never link | core: `a_changed_message_never_links_to_someone_else`, `someone_in_the_middle_shows_in_the_grid` | repeated and left-out messages only in part |
| 2 | nor an attacker in the outside process | core: the same, since they change what the services get | not with the real processes |
| 3 | nobody vouches before choosing | core: `no_side_vouches_before_its_person_chose` | |
| 4 | recordings are worthless | core: `a_channel_opens_once_and_only_for_the_link` | a played-back announcement only in the prototype |
| 5 | failures look alike | core: equal sizes | **time isn't measured** |
| 6 | strangers can't keep a peer out | – | **no test** |
| 7 | nothing repeats between turns | net: `stranger`, for names and ids in multicast | not for everything in a packet |
| 8 | exactly once, with cuts | core: 1000 deliveries with cuts at random steps, the same for files | no real loss of power |
| 9 | a lost `ack` doesn't double | core: `a_lost_ack_doesnt_bring_it_twice_however_late` | |
| 10 | much both ways at once | net: 5 pictures of 512 KiB each way, a file of 40 MiB | 20 each way only in the prototype |
| 11 | unconfirmed links end | net: `unconfirmed` | |
| 12 | removed means gone | core: `removing_takes_everything_along`, net: `removed` | |
| 13 | only near addresses are called | core of `near.rs` | not with a forged announcement |
| 14 | asking doesn't show work | – | **only in the prototype** |
| 15 | the grid shows the middleman | core: 300 attacks | people haven't tried it |
| 16 | a relay with other addresses fails | core: `only_linked_accounts_recognise_each_other` | |

**Proposals** ([proposals.md](proposals.md)) came after the reviews above. An AI review of their design is
worked into the spec, and nobody outside has looked at the code. They are the first content from a linked
person that reaches a program of another package. Core: 1000 proposals with cuts and failures at random steps, each
done at most once and never without a yes, and fields meant to do harm. Net: `propose`, with a stop while
an app is at work.

Random bytes are thrown at both decoders. There is no coverage-guided fuzzing. Fixed values exist for `H`,
the recognition secret and both tags (`channel.rs`), **not for the commitment, the pictures and the
MAC**: the library makes its own temporary keys. There is no second implementation and no formal model.

On real devices: linking by hand and pictures both ways between an arm64 tablet and a 32-bit ARM
e-reader, over Wi-Fi.

## The libraries

| Part | Version | What we know of reviews |
|---|---|---|
| `snow` (Noise) | 0.10.3 | One audit by Trail of Bits: 10 findings, the worst of medium severity, 8 resolved and 2 informational ones open, [says who paid for it](https://1password.com/blog/strengthening-snow-for-the-open-source-community). The report's file name has 2024-03, so it was probably an older version |
| `vodozemac` (SAS) | 0.12.0 | Audited by [Least Authority in 2022](https://leastauthority.com/blog/audit-of-matrix-vodozemac/); we don't know whether SAS was in scope. In February 2026 a researcher reported several issues. [Matrix's answer](https://matrix.org/blog/2026/02/analysis-of-reported-issues-in-vodozemac/) disputes that they can be exploited, and says that SAS refuses all-zero results already |
| `x25519-dalek`, `hmac`, `sha2` | 3.0.0, 0.12.1, 0.10.9 | the recognition secret and the tags; HKDF is written out in `channel.rs` |
| `getrandom` | 0.3.4 | the system's generator |

`Cargo.lock` has the exact versions of everything.

## What to send back

Whatever is least work: issues, one text, or comments on a pull request. For each finding it helps to
have the attack or the failure, what it needs, how bad you think it is, and whether you know or
suspect it. Please also say what you did **not** look at. We'd list your findings and what became of them in
this file, with your name only if you want that.

We won't call Circles "reviewed" or "secure" because of it, only say what was looked at, by whom if they
agree, and at which commit.
