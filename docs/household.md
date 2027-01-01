# Notes for the household step (not a spec yet)

**Status**: collected 2026-12-31 from the draft of 001, to be worked into a spec. The numbers are those the
text had there. None of them is in 001 any more, except FR-011, which has changed.

What the step holds is listed in [spec 001](../specs/001-linked-accounts/spec.md), Out of scope.
Below is what was worked out for standing values, capabilities of other packages and stolen
devices, all taken out of 001 on 2026-12-31. The text is as it was, faults included.

## To solve before this becomes a spec

- **A stolen code made late may not work.** A friend's device that hasn't been met since doesn't
  know its key, and the thief won't pass it on. Proposed: make the code's key before the first
  link, or bring the account's signed statement about the key along with the notice; and show
  which friends know it (FR-044). Accounts linked in step 1 have no such key yet and need to meet
  once.
- **The thief can strike first.** They can mark the person's other devices as stolen from the one
  they have. Proposed: a marked device can still mark others, whatever FR-051 stops.
- **The notice must not give its carrier away** (FR-054, "carried"). Passing on the same sealed
  bytes on every network marks the carrier. Idea: a secret made for this one notice, known to
  those it is for, which the carrier uses for changing tags as in discovery; the notice itself is
  handed over only to who knows it.
- **A thief can poison a standing value.** With the account's key they set the highest count, and
  the owner can't replace it any more. A restored home can reuse old counts. Needs a key above the
  account's, or another rule than "the higher count wins".
- **Bringing values up to date first helps only with honest peers.** Nobody can prove that they
  told all.
- **A mailbox needs more than the account's key.** What is sealed to a long-lived key can be read
  by whoever steals it later. Look at published designs with keys used once, and at what a
  restored home does to them.
- **Friends linked in step 1 have to meet once more** before anything new can reach them.
- **It can be abused and can't be undone.** Weigh whether a block that ends with meeting in person
  would do.

## Scenarios

### Scenario 11 – A stolen tablet (Priority: P1)

**Given** Clara's tablet and reader are linked as "Me", Lena is linked to the tablet, and the
tablet is stolen, **When** Clara marks the tablet as stolen on her reader, and later the reader
and Lena's device are awake on one network, **Then** Lena's device takes nothing more from the
tablet and sends it nothing, and Lena is told why.

### Scenario 12 – Stolen, and no second device (Priority: P1)

**Given** Clara has only the tablet, and wrote down its stolen code, **When** it is stolen and she
enters the code in Circles on any other device, **Then** that device brings the news to Lena's as
in scenario 11.

## Requirements

### Stolen, a capability

- **FR-046**: "Stolen" is one subject, declared with other writers but without the account's own
  key, final, carried and kept (FR-054). The capability is on for every link (FR-053) and has the
  right to block (FR-052).
- **FR-047**: A key that may set it is a **stolen key**. Each account linked as "Me" makes one for
  the other. In addition a person can have a stolen code made at any time, which is shown once, to
  write down; Circles offers it after the first link and says that whoever finds it can block the
  account. The secret part of either is never kept on the device it is about.
- **FR-048**: The stolen keys of an account reach every link as a standing value, so they are
  there before anything else is taken over a new link (FR-043). Linking has no step of its own for
  them.
- **FR-049**: The person marks an account as stolen on a device linked to it as "Me", or on any
  device by entering the code.
- **FR-050**: When a valid notice arrives, the capability blocks the account and tells the person
  why. It can't be undone.
- **FR-051**: The marked device, when it learns of it, stops using the account and says so.
  Nothing on it is deleted. If it comes back to its owner, it starts with new keys and is linked
  again.

## Taken out of 001

### Scenario 13 – Back from the drawer (Priority: P1)

**Given** Clara's old reader, linked as "Me" to her tablet, was off for three years, and the
tablet got a new name twice meanwhile, **When** the two meet again, **Then** the reader learns the
present name before it takes anything else, and not the one between. In those three years nothing
piled up for it anywhere.

- **FR-052**: A declaration can ask for the right to block links on its own device. A person sees
  which capabilities have it. Blocking is the same act as when the person does it by hand: it
  works in both directions, drops what waited for the account, and keeps it from being linked
  again.
- **FR-053**: A declaration can say that its capability is on for every link and can't be switched
  off for one. The person sees that it is so.

### Standing values

- **FR-041**: For each account and each subject a capability declares, there is one standing value
  of at most 4 KiB. A newer one replaces the older everywhere it arrives, and an older one never
  replaces a newer.
- **FR-042**: A standing value waits for nobody. No device keeps anything longer, or keeps more,
  because another device hasn't been seen.
- **FR-043**: When two linked devices meet, they bring each other's standing values up to date
  before either takes anything else from the other. If that fails, nothing else is taken.
- **FR-044**: The sender can see which linked accounts have the present value. This is for the
  person to read, and nothing is cleaned up or kept because of it.
- **FR-045**: When a link is removed or blocked, the standing values that came over it are
  deleted, unless the subject is declared to be kept.
- **FR-054**: A subject can be declared with any of these, and the protocol applies them without
  knowing what the value means:
    - **other writers**: keys besides the account's own may set it. The account names them in a
      standing value, to which keys can be added and from which none can be taken away. A subject
      can also leave out the account's own key.
    - **final**: the first valid value stays, and nothing replaces it.
    - **carried**: any device that has it may bring it, linked or not, to every network it joins.
      Whoever has a link to the account can recognise and check it. To anyone else it says neither
      whose it is nor that it is the same one as on another day or network, so it doesn't give
      away its carrier.
    - **kept**: it outlives the link.
