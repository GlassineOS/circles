# Feature Specification: Linked accounts, doodles and files

**Feature Branch**: `001-linked-accounts`
**Created**: 2026-12-31
**Status**: Draft
**Input**: "Make GlassineOS devices discoverable and able to interact: the spirit of KDE Connect,
but more flexible and less opinionated. Clara must be able to add her friends, before and without
an administrator setting anything up."

## Context

Circles connects people and devices that trust each other. Seen from one person there are four
rings, and each may be empty:

1. **Me**: my own accounts on my devices.
2. **Household**: devices an administrator connected.
3. **Friends**: people I added.
4. **Nearby**: everyone else, who can only ask to be added.

This spec builds the rings that need no administrator: Me, Friends and Nearby. A link joins one
person's account on one device to an account on another device. It carries **capabilities**:
things one side offers and the other can use. Two come with it, doodles and files. Other packages
can bring their own in a later step.

There are two layers. The **protocol** finds, links and checks accounts and delivers messages. It
knows no capability by name and gives none a meaning. **Capabilities** are everything else. The
handling of stolen devices will be one too, in the household step.

A ring gives a new link its starting choices and nothing else. Being in a closer ring never gives
more than the person switched on: Clara may take doodles from her friend Lena and not from Jonas,
who lives with her.

E-readers sleep most of the time. Two linked devices are often not awake together, so whatever is
sent waits with the sender until it can arrive.

Depends on: [0004](https://docs.glassine.org/decisions/0004-domain-and-ids/) (ids),
[0018](https://docs.glassine.org/decisions/0018-secrets/) (secrets),
[0019](https://docs.glassine.org/decisions/0019-app-identity/) (app identity).

### Words

- **Account**: one person's login on one device. The same person on two devices has two accounts.
- **Link**: the trust between two accounts, made by both.
- **Capability**: a named, versioned contract with roles, for example sending and receiving a
  doodle.
- **Message**: something that happened, such as a doodle or a file. It is delivered once and has
  an end.
- **Outbox**: the messages an account has sent that haven't arrived yet.

## User scenarios

### Scenario 1 – Clara adds Lena (Priority: P1)

**Given** Clara, who is not an administrator, and Lena, each logged in on their own device on one
Wi-Fi, with nothing set up on either, **When** both open "Add someone", Clara picks Lena's device,
Lena agrees, and first Lena and then Clara taps the seven small pictures of the other's screen, in
order, in a grid of 16 on her own, **Then** each sees the other's name, picks "Friend", sees what
will be switched on, and confirms. Each now has the other among their friends. Nobody was asked
for an administrator's password.

### Scenario 2 – A doodle (Priority: P1)

**Given** the link of scenario 1 and both devices awake on one Wi-Fi, **When** Clara draws a
doodle and sends it to Lena, **Then** Lena is told that a doodle from Clara is there, without it
covering what she is doing, and Clara sees "Delivered".

### Scenario 3 – Lena's reader is asleep or elsewhere (Priority: P1)

**Given** Lena's device is asleep, off or on another network, **When** Clara sends a doodle,
**Then** it is in her outbox with the words "Lena will get this when you're next on the same
Wi-Fi". **When** both devices are next awake on one network, **Then** it arrives once, without
either of them doing anything.

### Scenario 4 – A file, with a yes (Priority: P1)

**Given** the link of scenario 1, **When** Lena sends Clara a file, **Then** Clara sees who sends
it, its name and its size, and nothing is stored until she accepts. **When** she accepts later,
while Lena's device sleeps, **Then** the file comes as soon as both are awake again. **When** she
declines, **Then** Lena sees that it wasn't accepted.

### Scenario 5 – My own two devices (Priority: P1)

**Given** a person with a tablet and a reader, **When** they link the two as in scenario 1 and
pick "Me" on both, **Then** doodles and files go between them without a question each time.

### Scenario 6 – Jonas can't see it (Priority: P1)

**Given** Jonas has an account on Clara's device, **When** he opens Circles there, **Then**
nothing shows that Clara has links, with whom, or what she sent. **When** Lena looks at what
Clara's device offers, **Then** she sees only what Clara switched on for her. Someone who studies
the network can tell that a second person on the device uses Circles, but not who, nor what for.

### Scenario 7 – A stranger on the same Wi-Fi (Priority: P1)

**Given** a stranger's device in a café, **When** Clara has "Add someone" closed, **Then** the
stranger learns no name of hers or her device's, can't ask her for anything, and nothing appears
on her screen.

### Scenario 8 – Someone in the middle (Priority: P1)

**Given** an attacker who can read and change everything on the Wi-Fi, **When** Clara and Lena
link their accounts, **Then** either they are linked to each other or the linking fails and both
are told. The attacker is never linked in Lena's place, except by luck, within the bounds of
FR-008.

### Scenario 9 – Changing her mind (Priority: P1)

**Given** the link of scenario 1, **When** Clara switches doodles off for Lena, **Then** no doodle
from Lena reaches her from then on, and files work as before. **When** she removes Lena, **Then**
Lena's device is a stranger's at once, and what waited for Lena in the outbox is gone.

### Scenario 10 – Different versions (Priority: P2)

**Given** Lena's device has a newer Circles, with a capability that Clara's doesn't know, **When**
they are linked, **Then** doodles and files work as before, and the new one isn't offered to
either.

### Scenario 14 – The wrong Lena (Priority: P1)

**Given** a stranger in a café calls their device "Lena" and answers before Lena does, **When**
Clara looks on Lena's screen for the pictures, **Then** they aren't there, or some are missing
from her grid. She says so, and nothing is kept.

### Scenario 15 – Removed means gone (Priority: P1)

**Given** Clara removed Lena, **When** Clara's device is on a network with Lena's, **Then**
nothing that Circles sends tells Lena's device that Clara's is there. It sees that somebody uses
Circles, as a stranger would.

### Scenario 16 – A minute with an unlocked device (Priority: P1)

**Given** someone has Clara's unlocked device in hand for a minute, **When** they try to link
their own device to it as "Me", **Then** it asks for her login password. Where her login has none,
the link can be made, and Circles shows her for 7 days that it is new, with a way to remove it.

## Requirements

### Availability

- **FR-001**: Circles is installed and ready on every device with a graphical session. A person
  who is not an administrator can use everything in this spec.
- **FR-002**: An administrator can switch Circles off for the whole device. Circles then says so
  to whoever opens it. Links and the outbox are kept.
- **FR-003**: An account that never opened Circles sends nothing to the network and answers
  nothing.

### Linking

- **FR-004**: An account can be found by strangers only while its "Add someone" page is open. The
  page shows the name the other will see, which the person can change. It closes by itself after 5
  minutes without use.
- **FR-005**: To link, both devices work out the same seven small pictures, each with its name,
  and the persons compare them. Nothing about them is secret: someone who sees or hears them gains
  nothing.
- **FR-006**: A link can be used only when both persons have confirmed it. If only one has,
  Circles shows on that device that it waits for the other, by name, with a way to withdraw. It
  becomes usable by itself when the other confirms and the devices meet, and is dropped after 5
  minutes. Nothing else is sent over it until then. If the network fails at the last moment, one
  side can have a link that the other lacks; linking again repairs it.
- **FR-007**: Before confirming, each person picks the ring ("Me" or "Friend") and sees what is
  switched on with it. "Me" holds only when both picked it; else both are told and it is "Friend".
- **FR-008**: An attacker in the middle has one try for each attempt at linking, with a chance of
  at most 1 in a million million. One careless person must not be enough, so nobody can confirm by
  picking one of a few choices. An attempt ends after 2 minutes, wrong pictures, or a restart of
  Circles, and the next needs an action by both persons. An account takes part in one at a time.
- **FR-056**: The person can't confirm without looking: one screen shows the seven pictures, the
  other has a grid of 16 from which the person taps them in order. "A picture is missing" is
  always there and says what to do then. Then the two change places. Each person's choice counts
  for their own device only.
- **FR-057**: Linking as "Me" asks for the person's login password where the login has one. A new
  "Me" link is shown as new in Circles for 7 days, on both devices, with a way to remove it.
- **FR-009**: Every link knows the other account by a key, never by a name or a network address. A
  changed name or address doesn't break a link, and another account with the same name isn't taken
  for it, not even one on the same device.
- **FR-055**: An account's key belongs to one device. When a home is copied or restored to another
  device, the account there starts with new keys and no links, says so, and is linked again. The
  links of the first device stay as they are.
- **FR-010**: Each person can give a linked account a name of their own, which only they see. Two
  linked accounts with the same name are told apart on screen.

### Capabilities

- **FR-011**: A capability is described by a declaration installed with the system: its id,
  version, roles, name and purpose for the person, whether it asks each time, and how long its
  messages may wait (FR-022, FR-023). Nothing at run time can add one. In this step only Circles'
  own are accepted.
- **FR-065**: Two devices with different versions of Circles use what both know. A device ignores
  a kind of thing it doesn't know, without an error for the person, so that later steps can add
  some.
- **FR-012**: Two devices use a capability only when both have it installed in the same major
  version with matching roles. What a person reads about it comes from their own device's
  declaration, never from the other device.
- **FR-013**: A person switches each capability on or off for each link. The start is: "Me",
  doodles and files on, without asking; "Friend", doodles on, files on with a question each time.
  Any other capability starts off, for "Me" too, and also when an update brings it later.
- **FR-014**: A capability runs as the person it belongs to and can't do more than they can. This
  spec has none that belong to the device.
- **FR-015**: Each request is checked on the receiving device against the link and its switches
  before anything of the capability runs. The sending device's opinion doesn't count.
- **FR-016**: The protocol treats every capability alike. Doodles and files use only what a
  declaration can ask for, and each can be taken out without a change to the protocol or to the
  others.
- **FR-058**: Sandboxed apps can't reach links, keys or the outbox. Any other program that runs as
  the person can use their links as they can (0019), and the help says so.

### Sending and waiting

- **FR-017**: What is sent is encrypted for the account it is for. Nobody on the network can read
  or change it unnoticed. That something is sent, how much, and between which two addresses, can
  be seen.
- **FR-059**: Each connection has keys of its own. Someone who recorded the network and gets an
  account's key later can't read what was sent.
- **FR-060**: Linking and encryption use published, established protocols in existing libraries.
  How they are put together, and how linked accounts recognise each other, is our own work and is
  reviewed from outside before a release.
- **FR-018**: What can't be delivered waits in the sender's outbox, through restarts, and is
  delivered when both accounts are logged in and both devices awake on one network. The person can
  see and withdraw it.
- **FR-019**: The outbox holds what was sent as it was at that moment, whatever happens to the
  original later. When there is no room for that, sending fails at once and says why.
- **FR-020**: Something is "Delivered" only once the receiving device has stored it safely. It
  appears there once, however often the connection breaks or either device loses power. This holds
  as long as the storage keeps what it reported as written.
- **FR-021**: A broken transfer goes on from where it stopped.
- **FR-022**: Every message has an end: the time its capability declares, at most 30 days. There
  is no message without one. At its end it is taken out of the outbox, and the sender is told and
  can send it again. If the last confirmation was lost, it may have arrived, and the words say so.
  The time is counted by the device that holds the message (FR-024); time spent switched off may
  not count.
- **FR-023**: A capability that may not arrive late is never put in the outbox: it works now or
  says that it can't.
- **FR-024**: No device needs the right time for linking, waiting or delivery.

### Cleaning up messages

- **FR-040**: A message leaves the outbox at the first of these: the recipient's device has stored
  it, it was declined, its end has come, the sender withdraws it, or the link is removed or
  blocked. Each device cleans up its own storage and needs no other device for it. A message to
  several accounts is kept for each of them separately.

### Doodles

- **FR-025**: In Circles a person can draw a doodle with a pen or, on a device without one, a
  finger, and send it to a linked account that takes doodles.
- **FR-067**: On an e-ink screen that can show the pen's ink itself, the line appears under the pen
  before the app has drawn it, as wide as the chosen line, and only on the canvas. A finger's line
  is black and white while it is drawn and gets its soft edges once no finger has drawn for a
  moment, without a flash. What is sent is the same with either.
- **FR-026**: A doodle is a picture of at most 1 MiB. It is shown whole on any screen size, in
  grey where the screen has no colour. It has one simple format, and anything else is refused.
- **FR-061**: What strangers send is read only by a part of Circles that can reach neither the
  person's files nor their keys. The exceptions have fixed sizes: a question and an opening when
  connecting, and the four messages of linking. Received pictures are read only by a part that can
  reach neither files nor the network. The rest of what linked accounts send is read by Circles'
  main part, with a limit on every size.
- **FR-027**: Received doodles are kept in Circles until the person deletes them, and can be saved
  as a picture. An account keeps at most 200 per link; the oldest makes room.

### Files

- **FR-028**: A person can send one or more files to a linked account that takes them, from
  Circles.
- **FR-029**: An accepted file goes to the person's downloads folder. It never replaces a file,
  never lands anywhere else whatever its name says, and is never opened or run by itself.
- **FR-030**: A file that doesn't fit is refused before it is sent, and both are told.
- **FR-062**: A linked account can have at most 20 file questions waiting; more are refused
  without bothering the person. Files taken without a question, as from "Me", never use the last
  10 % of the storage, and one over 1 GiB is asked about.

### Privacy

- **FR-031**: On the network, an account with links can be recognised only by the accounts it is
  linked to. To others it shows neither a name nor anything by which it could be recognised on
  another day or network, also not to someone who recorded what it sent. That a device uses
  Circles can be seen, but not that something waits to be sent. That two devices talk can be seen
  too. Two limits: someone who passes on everything between two places at the same moment can
  sometimes find out that two accounts are linked; and someone who steals a linked account's key
  can find out from old recordings where this one was. The name shown while "Add someone" is open
  (FR-004) is the exception. This is about what Circles sends: the device's network address and
  host name are the system's to change.
- **FR-063**: What lets a linked account recognise this one belongs to that link alone, and isn't
  used any more when the link is removed. From then on nothing Circles sends tells the other that
  this account is on a network, although it isn't told of the removal (FR-033).
- **FR-064**: A person can hide. Their account then shows itself to nobody, linked or not, and
  sends and takes nothing until they stop hiding.
- **FR-066**: A person can give their account new keys, for when the old ones may have been
  copied. All its links end, and Circles lists whom to link with again. It also says that those
  persons should remove the old link, because whoever has the old key can still use it with them.
- **FR-032**: Another account on the same device that isn't an administrator can't learn of a
  person's links, outbox or received items.
- **FR-033**: Removing a link works at once and without the other device. The other person isn't
  told.
- **FR-034**: Nothing goes to the internet, and no server is needed. Circles connects only to
  devices on the same network, whatever an announcement says.
- **FR-035**: Names, contents and file names aren't written to system logs.

### Being a good neighbour

- **FR-036**: Circles never keeps a device awake, never asks to be woken, and looks for others
  only while the device is awake. A transfer cut by sleep goes on after it.
- **FR-037**: Where the Wi-Fi keeps its devices apart, as guest networks often do, or drops what
  devices send to all others, "Add someone" says that this can be the reason when it finds nobody.
- **FR-038**: Something that arrives never covers what the person is doing.
- **FR-039**: Every text the person reads is in the device's language where there is a
  translation, else in English.

## Contracts

| Contract | Owned / consumed | Version | Spec location |
|---|---|---|---|
| Link between two devices: finding, linking, checking, delivery | owned | 1 | [docs/protocol.md](../../docs/protocol.md), draft |
| Capability declaration, and how a capability's program is called | owned | 1 | to be written here |
| `org.glassine.Doodle` | owned | 1 | [docs/service.md](../../docs/service.md) |
| `org.glassine.File` | owned | 1 | [docs/service.md](../../docs/service.md) |
| Secret Service, for account keys | consumed | – | docs, decision 0018 |
| App identity | consumed | – | docs, decision 0019 |

The declaration follows the form of the assistant's tool declaration (GlassineOS/assistant,
`docs/tools.md`, version 1), but is a contract of its own: tools are written for a model, have 15
seconds and 64 KiB, and stay on the device.

## Device scope and risk

Device-neutral. Nothing is flashed, partitioned or changed in boot, recovery or updates.

**The reader image isn't ready for this** (2026-12-31): it has no provider of the Secret Service,
no shell to show that something arrived, and no on-screen keyboard. Linking needs no keyboard. The
other two have to be there, or be done another way, before scenarios 1 to 5 can run on the Tolino.

- **A new door on the network.** Every device gets a service that strangers on the same network
  can reach while a person adds someone, and that linked accounts can reach later. Failure: a
  fault in it lets someone in. Bounds: FR-003, FR-004, FR-014, FR-015, FR-061. Way out: FR-002.
- **Full storage.** Doodles, accepted files and the outbox take room. Bounds: FR-019, FR-022,
  FR-027, FR-030, FR-062.
- **An older copy of a home put back on the same device** can bring back what had been deleted,
  and a message can then appear a second time.
- **A lost or stolen device** can act as its accounts towards each linked device until that person
  removes the link. Where the home isn't encrypted, or the login has no password (0018), its keys
  can be copied. In this step it gains little: on one network with a friend, it can send doodles
  and ask to send files; to a "Me" device it can send files without a question. The person tells
  their friends themselves. "Stolen" comes with the household step, before backup and
  debugging.
- **Someone close to the person** with a moment at an unlocked device can link their own. Bounds:
  FR-013, FR-057. Where the login has no password, only the notice helps.
- **A linked account learns when this one is on the same network.** That is how delivery works.
  Way out: FR-064, or removing the link.
- **Root on a device** can read and send as any account there. Circles doesn't protect against the
  administrator of one's own device, and its help says so.

## Acceptance

**In this repository, without a device:**

- Two and three simulated devices, with several accounts each, on a network the test controls:
  every P1 scenario, with loss, sleep at any moment, changed addresses and wrong clocks.
- An attacker in the middle that relays, changes and repeats messages, one that tries to make the
  pictures match, and one that has taken over the part that strangers reach.
- A recording of everything one device sent, played back to another: the answer is the same as to
  a stranger.
- Hostile input from a linked account and from a stranger: broken messages, false sizes, file
  names that point elsewhere, pictures that aren't.
- What two networks see of one device on two days: nothing in it matches. What a removed account
  sees: the same as a stranger.
- Power cut at every step of a delivery, on either side.
- Storage with 1000 messages for a device that never returns.
- The protocol's tests use made-up capabilities only. Between them they use everything a
  declaration can ask for.
- Doodles and files taken out in turn: the other and the protocol pass their tests.
- An older and a newer version of Circles with each other (scenario 10).
- From the first build on: built for 32-bit ARM with musl, and the tests run there in an emulator.

**Before a release:** a few people who don't know Circles tap the pictures, also when some are
missing, and stop then. And someone outside the project who knows the field reviews the link
protocol: how the published parts are put together.

**In the images repository:** scenarios 1 to 3 between two devices.

**On hardware, with the maintainer's go:** early, the libraries' own tests on the Tolino; later,
scenarios 1 to 5 between a Note Air and a Tolino Vision 3 HD, including sleep on either side;
drawing a doodle with pen and with finger, judged by eye.

## Out of scope

Later steps, listed so that this one doesn't stand in their way:

- **Standing values**: things that are true now and replace each other, and **capabilities from
  other packages**.
- **Household**: device-to-device trust made by an administrator, capabilities that belong to the
  device, `NAME.glassine.local`, the map at `glassine.local`, a mailbox on a device that is always
  on, handling of stolen devices, and announcements from an administrator to every device ("Merry
  Christmas!!"), which are messages with an end. Existing links stay as they are.
- **Backup and restore** to a device in the household.
- **Debugging** over a link, **tools for the assistant**, and a **mailbox on the internet**.

Not planned for any of these steps yet:

- Telling friends that two accounts are the same person; groups in which friends see each other.
- Phones and other systems; KDE Connect's protocol.
- Links between two accounts on one device.
- Limits an administrator sets per account, such as no new friends for a child.
- Sending from other apps, and capabilities of sandboxed apps.

## Success criteria

- **SC-001**: Two people who have never used Circles are linked within 2 minutes, without help.
- **SC-002**: With both devices awake on one network, a doodle is there within 5 seconds of
  sending.
- **SC-003**: After both devices are awake on one network again, what waited begins to arrive
  within 30 seconds.
- **SC-004**: In 1000 simulated deliveries with random breaks and sleeps, nothing is lost, doubled
  or damaged.
- **SC-005**: Standby draws no more with Circles on and 10 links than with it off, within what can
  be measured.
- **SC-006**: Waiting and progress cause at most one screen update every 5 seconds, and none while
  nothing changes.
- **SC-007**: After the last message's end, nothing is stored for a device that never returned but
  the link.

## Decided

By the maintainer, 2026-12-31:

- **Removing someone is silent** (FR-033). The other person isn't told, and goes on reading "will
  get this when you're next on the same Wi-Fi" until their messages end.
- **Keys belong to a device** (FR-055). A replacement device restored from a backup has to be
  linked again.
- **Drawing a doodle belongs in Circles** (FR-025), as one plain page, so that this step is useful
  by itself.
- **"Stolen" comes with the household step**, and so do standing values, which nothing in
  this step needs.
- **Linking compares seven pictures** (FR-005) and has no code: nothing can be overheard.
- **Honest limits** (scenarios 6 and 15, FR-006, FR-031): the spec says what can't be promised,
  after three outside AI reviews.
- **Tapping instead of choosing a row** (FR-056): with rows, one careless person was enough for an
  attacker. The maintainer finds seven taps acceptable (2027-01-01). Others try it before a
  release.
- **Open: the password for "Me"** (FR-057). GlassineOS has no way for a program without root to
  check a person's own login password. Its existing check is for root and for administrators.
- **The protocol stays generic** (FR-016). Capabilities from other packages come once doodles and
  files work.
