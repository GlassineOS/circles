# What the prototype showed

A throwaway program in Rust tried the protocol of [protocol.md](protocol.md) on 2026-12-31 and
2027-01-01. It isn't published and isn't a start for the real one. Three versions followed the
outside AI reviews. The last section here lists where it differs.

"Emulated" means that ARM programs ran in an emulator on a PC.

## The present version

Not tried on a real device.

- **16 tests** on x86-64, and emulated on arm64 and 32-bit ARM: linking with changed messages and
  someone in the middle, an outside process that belongs to the attacker, recognition, 1000
  deliveries with over 2000 cuts, processes killed on the way, 20 large messages each way at once.
- **The tests can fail:** faults put in on purpose were caught, 4 in the newest parts and 8
  before.
- **Two simulated devices and a stranger** on a virtual network, with 200 altered packets a
  second, 6 of 6 runs: linked, 5 doodles each way at once, each there once. No key and no device
  name was in any multicast packet.
- **A recording played back:** asked exactly once, with a doodle waiting and without, and never
  recognised.
- **The grid:** in 300 simulated attacks, on average 1.8 of the 7 pictures were in it, and never
  all.
- After those runs the device's own addresses were refused too. The 16 tests and one network run
  on x86-64 were repeated.

**An open failure on emulated 32-bit ARM:** in 4 of 41 runs of the tests, the database couldn't
read its file. The system's error was `EFAULT` on an ordinary read. Nothing was lost or doubled.
It never happened on x86-64, where a trace showed no failed read and no file closed twice. It is
probably the emulator. That isn't proven, so the tests have to run on a real 32-bit device before
a release.

## Earlier versions

- **The second version on a real arm64 tablet:** its 13 tests, the lockdown, and 3 of 3 runs over
  real Wi-Fi with a PC on the same router by cable. Pictures after 0.4 to 0.8 seconds, 5 doodles
  each way within 0.8 seconds. A script compared the pictures.
- **The first version on a real 32-bit e-reader:** its 10 tests, the lockdown, and one run over
  real Wi-Fi. It recognised friends in another way, since replaced.

## What went wrong, and is a rule now

1. A side that writes everything before it reads: with 5 doodles each way, both waited for ever.
2. Length and content in two writes: with small buffers a transfer stopped for over 10 seconds.
3. mDNS checks that a name is free. Forged answers keep that failing for ever.
4. Both connect at the same moment and send everything twice. One connection has to win.
5. The port stayed the same when the names changed, and tied them together.

## Not shown

- Real loss of power, sleep, power use, files, the end of a message, the key store, the app.
- Two devices that are both on Wi-Fi, other routers, IPv6.
- Whether a real and a made-up opening can be told apart by time.
- People tapping the pictures. [`trial/index.html`](../trial/index.html) is a page to try that.
- Security. The tests try the attacks we thought of.

## Where it differed from the protocol

| Section | Prototype |
|---|---|
| 3 | no strict decoding, byte arrays as lists of numbers, `chunk` says `offset` for `from` |
| 4.3 | no list to choose from: it takes the expected name and says no to others |
| 4.5, 4.6 | a script taps; no rings; the link is stored right after the pictures, and its 5 minutes start with the next program |
| 5.1, 5.3 | 4-second turns, a retry every second, no longer pauses, no limit of 32 asked, no limit for one address |
| 6.3 | no `later`, `about`, `ring` or version check |
| 8.1 | no end of a message |
| – | the lockdown's filter is written by hand; the real one uses `libseccomp` |
