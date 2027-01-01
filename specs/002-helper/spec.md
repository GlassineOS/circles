# Feature Specification: A helper that keeps messages for sleeping devices

**Feature Branch**: `002-helper`
**Created**: 2027-01-01
**Status**: Draft. The maintainer decided the three open questions on 2027-01-01, see "Decided".
No plan or code yet.
**Input**: "Does our protocol allow queueing and relaying messages across the network so that 2
devices can communicate without ever talking directly? Delivered eventually, like in zigbee?"

## Context

Since [spec 001](../001-linked-accounts/spec.md) a message waits on the device that sent it. It
arrives when both devices are awake on one network. Two e-readers are rarely awake together, so a
doodle can wait for days although both are used every evening.

A **helper** is a device that is mostly awake, such as a desktop computer or a home server. It
takes a message from the sender, keeps it, and hands it on when the recipient is awake. It can't
read it.

This is the first part of the household step. The two people still link directly, by pictures: a
helper never introduces anyone. Each of them also links with the helper, so that it knows whose
messages to keep. A helper needs no screen for that: its command line prints the pictures' names.

What is taken from Zigbee is that a device with a power supply keeps messages for sleeping ones.
What isn't taken is passing them on over many devices. On a home Wi-Fi the router usually covers
the distance already, and each stop would wake another battery device.

### How it fits the protocol

- **The link protocol gets one general addition: a message can be sealed** for a linked account,
  and then arrives the same way whoever brings it. This names no capability and no helper.
- **Keeping is a capability** like doodles and files, `org.glassine.Keep`. The sealed message is
  the content of an ordinary message to the helper. Finding, linking, checking and delivery stay
  as they are.

### Words

- **Helper**: a linked account that keeps messages for others. It belongs to a person, or to a
  device without a screen (a **device helper**), which its administrator looks after.
- **Sealed message**: a message that only the account it is for can open. It shows its size and
  nothing about its content, capability or sender's name.
- **Box**: what a helper keeps for one account.
- **Receipt**: the recipient's sealed "it is stored here", which goes back the same way.

## User scenarios

### Scenario 1 – Never awake together (Priority: P1)

**Given** Clara and Lena are linked, and both use the computer in the hall as their helper,
**When** Clara draws a doodle at noon and puts her tablet to sleep, and Lena wakes her reader in
the evening, **Then** the doodle arrives although the tablet sleeps. **When** Clara next wakes her
tablet, **Then** she reads "Delivered", although Lena's reader sleeps again.

### Scenario 2 – Setting it up (Priority: P1)

**Given** Clara is linked to the computer in the hall, **When** its person switches on "Keep
messages for others" there and Clara switches on "Use as helper" for it, **Then** it is her
helper. Lena does the same. From the next direct meeting of Clara's and Lena's devices, messages
between them can go through it, without a further question.

### Scenario 3 – Clara sees where it is (Priority: P1)

**Given** scenario 1, **When** Clara looks at her doodle before Lena has it, **Then** she reads
that it waits at the computer in the hall. She can withdraw it. If Lena's reader has it already,
Clara is told that it was too late.

### Scenario 4 – They meet first (Priority: P1)

**Given** a doodle waits at the helper, **When** Clara's and Lena's devices are awake together
before Lena's has asked the helper, **Then** it is delivered directly, appears once, and the
helper's copy goes.

### Scenario 5 – The helper disappears (Priority: P1)

**Given** a doodle waits at the helper, **When** the helper breaks, is reset or is sold, **Then**
nothing is lost: Clara's device still has the doodle and delivers it at the next direct meeting,
or through another helper.

### Scenario 6 – A curious helper (Priority: P1)

**Given** Jonas is the helper's administrator, **When** he looks at everything it has stored,
**Then** he finds neither a doodle nor a file name nor what kind of message it is. He can see that
Clara's account left something for Lena's, when, and how big it is. This is said where the helper
is switched on.

### Scenario 7 – A dishonest helper (Priority: P1)

**Given** a helper that was taken over, **When** it changes a message, hands it on twice, hands it
on late or gives it to someone else, **Then** Lena gets each message at most once and unchanged,
or not at all from there. Clara never reads "Delivered" for something that Lena doesn't have.

### Scenario 8 – Full (Priority: P2)

**Given** the helper's space for Clara is used up, **When** she sends another file, **Then** it
waits on her own device as in spec 001, and nobody gets an error.

### Scenario 9 – Ending it (Priority: P1)

**Given** scenario 1, **When** Clara removes Lena, **Then** what waits for Lena at the helper is
deleted when Clara's device next meets it, and Lena's messages to Clara can no longer be opened by
her device. **When** the helper's person switches keeping off, **Then** everything kept there is
deleted at once, and scenario 5 applies.

### Scenario 10 – A home server without a screen (Priority: P1)

**Given** a home server that Jonas administers over SSH, **When** he starts linking in its
command line and Clara picks the server under "Add someone", **Then** the command line prints
seven numbered words, such as "1 Dog, 2 Key", and Clara taps those pictures in this order on her
tablet. Both confirm, and the server is linked. Clara switches on "Use as helper" for it. After a
restart of the server it keeps messages again without anyone logging in.

### Scenario 11 – Somebody in between, at the command line (Priority: P1)

**Given** scenario 10, **When** an attacker on the network pretends to be the server to Clara and
Clara to the server, **Then** the printed words aren't all in Clara's grid in the right order, and
no link is made, as between two screens.

## Requirements

### Being a helper

- **FR-101**: An account keeps messages for others only after its person has switched this on. It
  is off at first, for every link. On a device helper the administrator switches it on once, and
  it then holds for every link made there.
- **FR-102**: The person sets how much space is given. The start is 1 GiB *(guess)*, and never the
  last 10 % of the storage. One sender gets at most a quarter of it.
- **FR-103**: The person sees for whom something is kept and how much, and can delete it all.
- **FR-104**: A helper only keeps messages between two accounts that are both linked to it and
  both use it.
- **FR-105**: Being a helper never keeps a device awake. Circles says that a device which sleeps
  is of little use as one.
- **FR-106**: A helper hands a message on only to the account it is for. There is one stop: it
  never gives one to another helper.

### A device without a screen

- **FR-122**: A device helper runs as a system service from the device's start, without anyone
  logged in. It has an account of its own that belongs to the device and not to a person, and its
  own system user without further rights. Only that user can read its key.
- **FR-123**: A device helper only keeps messages. It offers and takes nothing else, neither
  doodles nor files for itself, and the people who link with it see that.
- **FR-124**: It is linked from a command line, with the protocol and the proof of spec 001: no
  code, no password and no shorter comparison. Either side can show: the command line prints the
  seven as numbered words, or lists the sixteen of the grid as numbered words and takes seven
  numbers. "One is missing" is always one of the answers.
- **FR-125**: The words are the names that the app writes under its pictures. They are always
  printed, and no two are the same in one language. Where the terminal can show it, an emoji
  stands beside the word, never instead of it. The language can be chosen in the command, because
  the server's may differ from that of the person who taps.
- **FR-126**: Only the device's administrator can link, unlink, switch keeping on or off, and set
  the space. The device can be found for linking only while the command runs, within the time
  limits of spec 001.
- **FR-127**: Linking needs a person: the command refuses when its input or output isn't a
  terminal, and no option confirms in advance.
- **FR-128**: Names and other text from the network are printed without control characters, so
  that nobody can steer the administrator's terminal with them.
- **FR-129**: The command line also shows the links, for whom something is kept and how much
  (FR-103), and whether the service runs.

### Using a helper

- **FR-107**: A person switches on for each link whether it is their helper. This is off at first.
- **FR-108**: Two linked accounts tell each other their helpers at a direct meeting, in such a way
  that only an account linked to the same helper learns which one it is.
- **FR-109**: A message goes to a helper only if the recipient isn't here, and the capability
  allows it. Something that may not arrive late never does (spec 001, FR-023).
- **FR-110**: The sender keeps its own copy until it has the receipt or the recipient's own answer
  in a direct meeting. A helper's word alone never makes a message "Delivered".
- **FR-111**: A message appears once, whichever ways it took.
- **FR-112**: A message keeps the end it had when it was sent. The helper deletes it then, or when
  the recipient has it, or when the sender withdraws it. It needs no right clock for that.
- **FR-113**: The switches of spec 001 hold for what comes through a helper: what Lena has
  switched off for Clara isn't taken. A file from a friend is asked about first, and is fetched
  from the helper only after the yes.

### Sealing

- **FR-114**: Only the recipient's device can open a sealed message. It knows then that it comes
  from the sender and is unchanged.
- **FR-115**: Who steals the recipient's keys later can't open what had already been received.
  What is still in the box then can be opened by them, and the help says so.
- **FR-116**: Sealing uses a published protocol in an existing, audited library. How it is put
  together with links is our own work, goes into [docs/protocol.md](../../docs/protocol.md)
  first, and is reviewed from outside before a release.
- **FR-117**: When a device's home is put back from an older copy, sealed messages may become
  unreadable, but never insecure without notice. The next direct meeting makes new keys, and the
  messages arrive then.
- **FR-118**: Accounts linked before this feature can use it after one more direct meeting. They
  don't link again.

### What others learn

- **FR-119**: The helper learns which two of its links exchange something, when and how big. It
  doesn't learn the capability, a file's name or the content. This can't be avoided with one stop,
  and is said before a helper is switched on.
- **FR-120**: Clara doesn't learn who else uses the helper.
- **FR-121**: A hidden account (spec 001, FR-064) gives nothing to a helper and fetches nothing.

## Proposal for the sealing, to be checked

**Olm**, the protocol Matrix uses between two devices, in vodozemac. Circles already depends on
that library for linking. Each message has a key of its own, which is thrown away after use. Two
linked accounts meet directly at least once, so they can start it there, and no server has to hand
out keys.

- A file is encrypted with a random key, and only that key goes into the Olm message.
- vodozemac 0.12.0 keeps the keys of at most 40 skipped messages for each chain. A message that comes
  after many later ones can't be opened then. It isn't lost: FR-110 covers it.
- Open: what an older copy of a home does to the sender's side (FR-117). Using one message key
  twice has to be ruled out, for example by new keys at every start of the service after a restore
  that can be noticed, and whether it can always be noticed isn't known.

Looked at and not proposed: sealing to the account's long-lived key (fails FR-115), and keys of our
own making.

## Device scope and risk

Device-neutral. Nothing is flashed or changed in boot, recovery or updates.

- **Someone else's storage fills up.** Bounds: FR-102, FR-112.
- **More knowledge in one place**: FR-119. Way out: no helper, then everything is as in spec 001.
- **A fault in the sealing** would show messages to the helper's administrator. Bound: FR-116.

## Acceptance

- Three stores in a simulation, with breaks, sleeps, power cuts at every step and both ways at
  once: 1000 messages, none lost, doubled or falsely "Delivered".
- A helper that changes, repeats, holds back, swaps and invents messages.
- A search of everything the helper stores for the content, the capability and the file name.
- An older copy of each side's home put back.
- Linking from the command line, both ways round, over SSH, on a plain text console and in both
  languages, and with somebody in between. A name full of control characters.
- All 64 names are different from each other, in every language that Circles is translated into.
- On devices, with the maintainer's go: scenario 1 with two devices that are never awake together.

## Out of scope

- Carrying messages between two homes ("Clara's tablet takes Jonas's doodle along to Lena"). It is
  the same sealed message with a helper that moves, and can follow.
- More than one stop, helpers on the internet, and helpers chosen by Circles itself.
- Announcements from an administrator, and stolen devices.

## Decided

By the maintainer, 2027-01-01:

1. **Devices without a screen can be helpers from the start**, linked from a command line with the
   pictures' names (FR-122 to FR-129).
2. **Each person switches the helper on themselves** (FR-107), also for "Me" links, because of what
   the helper learns (FR-119).
3. **Doodles and files both go through it**, within the space that is given (FR-102).

## Success criteria

- **SC-101**: With a helper that is awake, a doodle is at the recipient within 30 seconds of its
  waking up, whatever the sender does.
- **SC-102**: No message is lost when the helper is switched off for good at any moment.
- **SC-103**: Standby draws no more on a device that uses a helper than without one, within what
  can be measured.
