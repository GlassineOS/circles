# Proposals

How a linked person proposes something and gets an answer
([spec 003](../specs/003-proposals/spec.md)), on top of [protocol.md](protocol.md). Status: built in
`crates/core` and `crates/service`, 2027-01-02. The app has no screens for it yet.

## A kind is a capability

Its id and major version are `kind` and `version` of the `propose` in the declaration of an
installed tool (GlassineOS/assistant, `docs/tools.md`). The service reads
`/usr/share/glassine/tools/*.json` when it starts. At most 40 kinds count. A wrong `propose` is left
out, and the log says why.

| Role | Listed in `hello` when |
|---|---|
| `receive` | the kind is switched on for this link |
| `send` | there is a proposal of ours that can still get an answer, or a message waits to go out |

With neither, the kind isn't listed. **So the other side learns that an app is installed here only when
the kind is switched on for them, or something is proposed to them.** Who has read a `hello` with
`receive` can propose. A device whose switches changed connects to say so.

## Messages

Content is one CBOR map (protocol.md, section 3) of at most 16,384 bytes. Keys that the reader doesn't know
are ignored. `about` is empty. Each message may wait 30 days.

| Message | `ref` | Content | From |
|---|---|---|---|
| Proposal | none | `fields` | who proposes |
| Accepted | the proposal | `reply`: `"accepted"`, `fields` as they were accepted | who got it |
| Declined | the proposal | `reply`: `"declined"` | who got it |
| Withdrawn | the proposal | `reply`: `"withdrawn"` | who proposed |

`fields` is a map from a field's name to its value, at most 16,000 bytes:

| Type | Value |
|---|---|
| `text`, `choice` | text |
| `day` | text, `2027-01-05`, years 1971 to 8999 |
| `moment` | text, `2027-01-05T10:30+01:00`, offset up to 14:59 |
| `day-or-moment` | one of the two |
| `number` | text, as a decimal number without `+` or leading zeros, at most 2^53 either way |
| `yes-no` | true or false |

## Receiving

- **What doesn't fit the declaration is refused** with `damaged`, and nothing is repaired: an unknown
  field, a missing one, a wrong type, text that is too long, blank, on several lines or that changes its
  direction. An "accepted" whose fields don't fit is refused too.
- 20 of one link and 100 of all can be open here. What was put away, is being done or is on its way
  counts. More are refused with `too-many`.
- A reply counts only for a proposal of the same link and kind, from the side that may send it. Any other
  is taken and dropped. The first "accepted" or "declined" stays.
- Replies are taken also when the kind is switched off.

## Doing it once

1. The app's `plan` says what would happen. The person sees it, and accepts exactly that.
2. Circles writes down the plan and that it was accepted. Only then it calls `do`, with a mark that the
   proposal got when it arrived.
3. `{"ok": true}`: "done" and the message "accepted" are written in one transaction.
4. `{"ok": false}`: it is open again, or gone if it was withdrawn meanwhile.
5. No proper answer: it isn't known whether it was done. It is asked again with the same mark after 5
   seconds, a minute, 10 minutes and then every hour, also after a restart.

## Limits of this

- If the app never answers, the proposal stays "being done" for 45 days after its end, and then goes
  without a word.
- If the link is removed while the app is at work, the event may be added and nobody is told.
- An app that is installed while the service runs counts from the next login.
