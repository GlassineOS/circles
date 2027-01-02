# Feature Specification: Proposing something to a linked person

**Feature Branch**: `003-proposals`
**Created**: 2027-01-02
**Status**: Draft, for the maintainer to read. Nothing is built.
**Input**: "If Alice has a create_event tool via her planner app, Bob should be able to see a
'Create Event' button/form when interacting with her connection. Ultimately, it could also show up
in Bob's assistant for agentic use." And: "maybe the entire framing should be built around 'Propose
XYZ' then. Alice needs to confirm anyway, so there can never be an expectation of immediate action."

## Context

Apps already offer tools to the assistant on the same device: a declaration and a small program
(GlassineOS/assistant, `docs/tools.md`, version 1). The calendar can add an event that way. This
spec lets a linked person **propose** such an action. It is a message like a doodle: it waits for
sleeping devices, and the other person looks at it when they like. Nothing happens on their device
before they say yes.

It isn't a call. Nobody waits for an answer, and no answer starts a next step.

### How it fits what is there

- **The protocol gets one general addition: a message can refer to an earlier one.** It names no
  capability. Versions without it ignore it.
- **Each kind of proposal is a capability of its own**, such as "events". So the switches of each
  link, and how two devices tell each other what is switched on, stay as they are in
  [spec 001](../001-linked-accounts/spec.md).
- **These are the first capabilities from other packages.** Spec 001 accepts only Circles' own
  (FR-011) until doodles and files work. FR-201 replaces that sentence.
- **The program that does the work is the app's existing tool.** The assistant doesn't have to be
  installed.

### Words

- **Kind**: what can be proposed, for example an event.
- **Proposal**: one message of a kind, with its details filled in.
- **Reply**: a message that refers to a proposal: "accepted", "declined" or "withdrawn".
- **Open**: a proposal that has none of these and hasn't ended.

## User scenarios

### Scenario 1 – An event for Lena (Priority: P1)

**Given** Clara and Lena are linked and Lena has switched on "Events" for Clara, **When** Clara
opens Lena in Circles, picks "Propose an event", fills in a title, a day and a time and sends it,
**Then** Lena is told that Clara proposes something, without it covering what she is doing. **When**
she opens it, **Then** she reads what would be added to her calendar, and that it comes from Clara.
**When** she accepts, **Then** the event is in her calendar, and Clara reads "Accepted".

### Scenario 2 – Days later (Priority: P1)

**Given** Clara proposes "tomorrow, 10:30" on Monday and Lena's reader sleeps until Tuesday
morning, **When** Lena opens the proposal, **Then** it says Tuesday, 10:30, and not Wednesday.

### Scenario 3 – Lena changes something (Priority: P1)

**Given** an open proposal for 9:30, **When** Lena changes it to 10:30 and accepts, **Then** she
is asked about exactly what will be added, 10:30 is in her calendar, and Clara reads that it was
accepted with 10:30 instead of 9:30.

### Scenario 4 – No (Priority: P1)

**Given** an open proposal, **When** Lena declines it, **Then** it is gone from her list, and Clara
reads "Declined" when the devices next meet. Lena saw before she tapped that Clara will be told.

### Scenario 5 – Clara takes it back (Priority: P1)

**Given** Lena's device has the proposal and she hasn't answered, **When** Clara withdraws it and
the devices meet, **Then** it disappears from Lena's list. **When** Lena had accepted before her
device learned of it, **Then** the event stays, Lena is told that Clara had withdrawn it, and
Clara that it was accepted.

### Scenario 6 – It is too late (Priority: P1)

**Given** a proposal for Tuesday, 10:30, **When** Lena opens it on Wednesday, **Then** she reads
that the time has passed. She can change it or put it away.

### Scenario 7 – Not switched on (Priority: P1)

**Given** Lena hasn't switched on "Events" for Clara, **When** Clara opens Lena in Circles,
**Then** "Propose an event" isn't there. **When** Clara's device sends one all the same, **Then**
Lena's refuses it and she sees nothing of it.

### Scenario 8 – Power cut while accepting (Priority: P1)

**Given** Lena taps "Accept", **When** her device loses power at any moment, **Then** after the
restart the event is in her calendar once or not at all. If not, the proposal is still open. Clara
never reads "Accepted" for an event that isn't there.

### Scenario 9 – Between one's own devices (Priority: P2)

**Given** Clara's tablet and reader are linked as "Me" and she has switched on "Add without
asking" for events on the reader, **When** she sends an event from the tablet, **Then** it is
added when the two meet, and the reader's list shows what was added.

### Scenario 10 – Through the assistant (Priority: P3, a later step)

**Given** scenario 1's link, **When** Clara tells her assistant "Propose lunch to Lena on Friday at
noon", **Then** she is asked whether to send exactly this to Lena. **When** she says yes, **Then**
the assistant says that it was proposed, and is done. Lena's answer appears in Circles only.

## Requirements

### Kinds

- **FR-201**: A package can offer a kind by adding to its tool's declaration what Circles needs:
  the kind's id and version, its name, the wording "Propose …", and its fields. Only declarations
  installed with the system count, as in FR-011. A tool without this addition can't be proposed.
  Switching off the Wi-Fi, for example, has none.
- **FR-202**: A field is one of: text, a day, a moment, a number, yes or no, or one of a fixed list.
  Each has a name, a limit, and whether it has to be filled in. Circles makes the form from it.
- **FR-203**: Only actions can be proposed. Nobody can ask for information with this, such as when
  Lena is free.
- **FR-204**: A kind is off for every link at first, also for "Me" (FR-013). It is listed, switched
  off, where a person sees what is switched on while linking.
- **FR-205**: A person can propose a kind only if it is installed on both devices in the same major
  version and the other has switched it on for them. All words on screen come from the own
  device's declaration, never from the other device (FR-012).

### Proposing

- **FR-206**: What is sent holds only the filled-in fields, at most 16 KiB *(guess)*. It never holds
  words that depend on when they are read: a day is a date, and a moment has its time zone.
- **FR-207**: The sender sees each proposal as: waiting, no answer yet, accepted (with what was
  changed), declined, ended, or withdrawn.
- **FR-208**: The sender can withdraw a proposal as long as it has no answer. If it may have
  arrived, the withdrawal is sent as a reply.

### Receiving

- **FR-209**: The receiving device checks the link, the switch, every field and every limit before
  any program of an app runs. What doesn't fit the declaration is refused.
- **FR-210**: An arriving proposal runs nothing. The app's program is first asked what would happen
  when the person opens the proposal, and that changes nothing. FR-216 is the only exception.
- **FR-211**: The person sees who proposes it, in Circles' own words and apart from the proposed
  text, and then what would happen, in the app's words.
- **FR-212**: The person can change every field before accepting. After a change, what would happen
  is worked out and shown again. What runs is exactly what was shown last.
- **FR-213**: The app's program learns that the request comes from another person and not from the
  one at the device. It never treats the text as that person's own words.
- **FR-214**: A linked account can have at most 20 open proposals here. More are refused without
  bothering the person.
- **FR-215**: If the app can't do it, the person reads why, and the proposal stays open. The sender
  isn't told.
- **FR-216**: For a "Me" link, and only there, a person can switch on for each kind that it is done
  without asking. This is off at first. Circles lists what was done that way.
- **FR-217**: Accepting is done by a person in Circles. No assistant and no other program is
  offered a way to accept.

### Replies

- **FR-218**: A reply refers to the proposal itself, never to another reply. It counts only over
  the same link, for the same kind and from the side that may send it: "accepted" and "declined"
  from the receiver, "withdrawn" from the sender. Any other is dropped.
- **FR-219**: The order of arrival doesn't matter. If "withdrawn" comes before its proposal, the
  device remembers that for 30 days and never shows the proposal.
- **FR-220**: The receiver's device decides. An "accepted" that was given before the withdrawal
  arrived counts, and nothing that was done is undone.
- **FR-221**: "Accepted" is sent only after the app has reported that it is done. It holds the
  fields as they were accepted, and nothing else. The app's own answer isn't sent, because it can
  name other things, such as the calendar.
- **FR-222**: A decline is sent to the sender, without a reason. The button says that the sender
  will be told. A proposal that is only left alone sends nothing, and the sender goes on reading
  "No answer yet".
- **FR-223**: An accepted proposal is done once. Circles gives the app the same mark each time it
  asks for the same proposal, and an app that has done it already only says so.

### Ending

- **FR-224**: A proposal ends 14 days *(guess)* after it has arrived, unless its kind says less.
  Each device counts for itself, without a right clock. If they differ, FR-220 holds: a late
  "accepted" still counts for the sender.
- **FR-225**: Until it arrives, the end from FR-022 holds. Replies are messages with such an end
  too. If one never arrives, the sender goes on reading "No answer yet" and then "Ended".
- **FR-226**: Removing a link, or switching a kind off, closes its open proposals on this device.
  What was accepted stays.

### The assistant, later

- **FR-227**: The assistant can only make a proposal. The person is asked first and sees to whom it
  goes and everything in it.
- **FR-228**: Neither the answer nor any other text from the other person is given to the
  assistant by Circles.

## Contracts

| Contract | Owned / consumed | Change |
|---|---|---|
| Link between two accounts ([docs/protocol.md](../../docs/protocol.md)) | owned | An optional `ref` in `offer`: the 16-byte id of an earlier message of the same link. The protocol passes it on and gives it no meaning. The sealed envelope in [docs/helper.md](../../docs/helper.md) gets it too. |
| Service and app ([docs/service.md](../../docs/service.md)) | owned | Kinds, forms, open proposals |
| Proposal and replies | owned | New, version 1, to be written in `docs/` |
| Tool declaration and program (GlassineOS/assistant, `docs/tools.md`) | consumed | To be agreed there: the addition of FR-201, who asks (FR-213), and the mark of FR-223 |

What was checked in the code on 2027-01-02:

- The protocol has receivers ignore keys they don't know, and the assistant ignores additions to a
  tool. So both additions are possible without a new version.
- **The calendar would add an event twice** if it is asked twice: each run makes a new id. It needs
  the mark of FR-223 first.
- The calendar's tool works with times without a zone. Circles has to turn a moment into the
  device's own time before it asks.

An id is forgotten by the protocol once a message is settled (protocol.md, 8.3). So Circles keeps
the ids of proposals itself, as long as a reply can come.

## Device scope and risk

Device-neutral. Nothing is flashed or changed in boot, recovery or updates.

- **Text from someone else reaches an app's program**, which runs as the person and isn't
  sandboxed. Bounds: FR-205, FR-209, FR-210. A fault in such a program could be used by a linked
  person. A package that offers a kind has to test with hostile text.
- **A misleading proposal**, for example a title that looks like a message from the system. Bound:
  FR-211.
- **Accepted text stays in the app.** If the assistant reads the calendar later, it reads a title
  that someone else wrote, as with any invitation. What changes something still asks the person.
- **A stolen "Me" device** can add things without a question where FR-216 is on.
- **A nuisance.** Bounds: FR-214, switching the kind off, removing the link.

## Acceptance

- Two simulated devices with a made-up kind that uses every sort of field: each P1 scenario, with
  sleep, breaks and a power cut at every step of accepting.
- All orders in which a proposal, its withdrawal and its answer can arrive, each also twice.
- Replies for another link's proposal, for an unknown one, from the wrong side and to a reply.
- Hostile fields: too long, wrong type, control characters, text that changes its direction, values
  that aren't in the list.
- A decline arrives as "Declined", also after sleep and breaks. A proposal that was opened and left
  alone sends nothing.
- An older Circles with a newer one: doodles and files work, proposals aren't offered.
- In the calendar's repository: the same request twice gives one event.
- On a device, with the maintainer's go: scenarios 1 to 5 with two devices.

## Out of scope

- Asking for information, calls that wait for an answer, and replies that start something.
- Proposing another time back and forth. Lena changes it and accepts, or proposes one herself.
- Later changes: an accepted event isn't kept the same on both sides.
- Proposals to several people that show who accepted.
- Doodles and files that answer something. The protocol's addition would allow it.

## First version

One kind, "Propose an event", with the form and the list of open proposals in Circles: scenarios 1
to 8. Then "Me" without asking, then the assistant.

## Decided

By the maintainer, 2027-01-02:

1. **"Events" starts switched off**, for friends too (FR-204). It is shown among the switches when
   two people link, so that they know it is there.
2. **A decline is answered** (FR-222). The sender isn't left waiting.
3. **Start small**: the form is in Circles only. "Propose to …" in the calendar can follow.

## Success criteria

- **SC-201**: With both devices awake on one network, a proposal is there within 5 seconds of
  sending, and the answer as fast.
- **SC-202**: In 1000 simulated proposals with breaks, sleeps and power cuts, nothing is done twice
  or without a yes, and no "Accepted" is wrong.
- **SC-203**: A package can offer a second kind without a change to Circles.
