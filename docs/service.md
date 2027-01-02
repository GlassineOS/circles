# Contract: Circles' service and its app, version 1

The service (`glassine-circles-service`) runs once for each logged-in account and holds its key,
links and outbox. The app shows them. They speak over a Unix socket:
`$XDG_RUNTIME_DIR/glassine-circles/socket`, in a folder only the account can enter. The service
also checks that the other side is the same user (`SO_PEERCRED`).

Each side writes JSON, one object on one line of at most 2 MiB. Keys the reader doesn't know are
ignored.

## From the service

After connecting, and after every change, the whole **state** (never more than 5 times a second):

```json
{"state": {
  "v": 1,
  "me": {"name": "Clara", "hidden": false, "new_keys": false},
  "links": [
    {"id": "3f…", "name": "Lena", "shown": "Lena", "ring": "friend", "active": true, "here": true,
     "new": false, "caps": {"org.glassine.Doodle": true, "org.glassine.File": true}, "waiting": 2}
  ],
  "add": null,
  "doodles": [{"id": "ab…", "link": "3f…", "secs": 40, "seen": false}],
  "outbox": [{"id": "cd…", "link": "3f…", "cap": "org.glassine.Doodle", "secs": 10, "state": "waiting",
    "name": null, "size": 524288, "have": null, "why": null}],
  "files": [{"id": "ef…", "link": "3f…", "secs": 5, "state": "asks", "name": "book.epub", "size": 70000,
    "have": 0, "moving": false}],
  "folder": "Downloads",
  "kinds": [{"id": "org.glassine.Calendar.Event", "app": "Calendar", "name": "Events", "title": "Propose an event",
    "fields": [{"name": "title", "type": "text", "title": "What", "max": 200, "required": true}]}],
  "proposals": [{"id": "gh…", "link": "3f…", "mine": false, "kind": "org.glassine.Calendar.Event", "secs": 9,
    "state": "open", "seen": false, "label": "Lunch", "told": null, "why": null, "text": null,
    "withdrawn": false, "changed": false, "slow": false}]
}}
```

- Every `id` is text, and means nothing to the app.
- `name` is what the other account calls itself, `shown` what the person calls it, or else `name`.
  Show `shown`.
- `active: false`: it waits for the other person to confirm. `here`: recognised on this network
  in this turn. `new`: a "Me" link younger than 7 days.
- `doodles`: received, newest first. `secs`: how long ago, for outbox too.
- `outbox`, newest first. `state`: `waiting`, `asked` (the other person hasn't answered yet), or how
  it went: `delivered`, `refused`, `ended`. Those stay until `outbox-clear`, and for at most a
  week. `waiting` of a link doesn't count what is `asked`. `why` of `refused` is the
  protocol's word: `declined`, `no-room`, `too-many` (20 questions wait there already) and others. `have`:
  bytes that went over, while it moves. `name` is a file's; a doodle has none.
- `files` from others. `state`: `asks` (the person has to answer), `coming` (accepted; `moving` if
  right now), or `here`: it is in the folder that is called `folder`, under `name`.

- `kinds`: what can be proposed, from the installed apps, in the person's language. `fields` are as in
  the tool's declaration, without translations. Each kind is also in a link's `caps`: whether it is switched on for
  that person. A link's `can` lists the kinds that they switched on for us: only those can be proposed.
- `proposals`, newest first. `label`: the start of the first text field; `proposal-get` gives
  all. What is over stays until `proposal-forget`, and for at most a week.
  - `mine`: `waiting`, `open` (no answer yet), `withdrawing`, `accepted` (`changed`: with other fields),
    `declined`, `withdrawn`, `ended`, or `refused` (`why` is the protocol's word). A late answer
    brings one back.
  - Theirs: `open`, `away`, `doing` (`slow`: the app gave no answer yet and is asked again), or `done`.
    `told`: does the other person know? `waiting`, `told`, or `not`. `withdrawn`: they took it back, but
    it was accepted already. `open` with `why`: the app couldn't do it. `stale`: ask for a new plan.
    `failed`: `text` is what the app said. What was declined, withdrawn or has ended just goes.

`add` is `null` while "Add someone" is closed. Else `{"stage": …}` with:

| `stage` | More | On the screen |
|---|---|---|
| `looking` | `name` (ours, as others see it), `found`: `[{id, name}]`, `asks`: `[{id, name}]`, `secs` (since it opened) | who is there, and who asks us |
| `asking` | `name` | we picked them, and wait for their yes |
| `show` | `name`, `pictures`: 7 numbers from 0 to 63 | our seven pictures, for the other person to tap on theirs |
| `tap` | `name`, `grid`: 16 numbers | the grid, to tap the seven of the other screen in order |
| `confirm` | `name` | pick "Me" or "Friend", see what is switched on, confirm |
| `failed` | `why`: `pictures`, `time`, `network`, `same` (linked already) | what happened, and "Try again" |

The side that picked shows its pictures first, the other one taps first. Then they change places.
`taps` are picture numbers, not places in the grid. In every stage but `looking`, `name` is the other
person's. After `add-confirm` `add` is `null`, and the link is there with `active: false`. It also
becomes `null` by itself after 5 minutes without use.

Answers to a command: `{"ok": N}` or `{"error": N, "why": "…"}`, with the command's `n`. `why` is
for the log, not for the person, except `full` (1000 messages wait already), and for files `room`
and `no-file`. The answer to `file-send` comes when the copies are made, which can take long. `doodle-get` is
answered with `{"doodle": N, "data": "<base64>"}`, `proposal-get` with `{"proposal": N, "fields": {…}, "given":
{…} or null}` (`given`: as it was accepted), and `proposal-plan` with `{"plan": N, "summary": "…", "token": "…"}` or
with the error `app`, whose `text` is the app's own words or empty.

## From the app

`{"n": 1, "do": "…", …}`. `n` is the app's number for it.

| `do` | With | |
|---|---|---|
| `name` | `name` | the name others see, 1 to 64 bytes |
| `hide` | `on` | shows this account to nobody |
| `add-open`, `add-close` | – | the page opens, or closes |
| `add-again` | – | from `failed` back to `looking` |
| `add-pick` | `id` of `found` | |
| `add-accept`, `add-decline` | `id` of `asks` | |
| `add-tap` | `taps`: 7 numbers | |
| `add-missing` | – | a picture is missing |
| `add-confirm` | `ring`: `me` or `friend` | |
| `link-name` | `link`, `name` or null | the person's own name for it |
| `link-cap` | `link`, `cap`, `on` | |
| `link-remove` | `link` | at once, and the other isn't told |
| `doodle-send` | `links`: list of ids, `data`: base64 | |
| `doodle-get`, `doodle-seen`, `doodle-delete` | `id` | |
| `file-send` | `links`, `paths`: 1 to 100 absolute paths | all of them or none are copied |
| `file-accept` | `id` of `files` | fails with `room` |
| `file-decline` | `id` of `files` | also stops one that is `coming` |
| `file-forget` | `id` of `files` | takes it off the list; the file stays |
| `proposal-send` | `link`, `kind`, `fields` | fails with `off`, `too-many` (20 without an answer), `full` |
| `proposal-get` | `id` | |
| `proposal-withdraw` | `id` of ours | |
| `proposal-seen` | `id` | |
| `proposal-plan` | `id`, maybe other `fields` | what would happen; changes nothing. Show `summary`, whole |
| `proposal-accept` | `id`, `token` of the last plan | fails with `changed` if another was made since |
| `proposal-decline` | `id` | the other person is told: say so before |
| `proposal-away` | `id`, `on` | out of the way without an answer, or back |
| `proposal-forget` | `id` | off the list, if it is over |
| `proposal-clear` | – | everything that is over |
| `outbox-withdraw` | `id` | |
| `outbox-clear` | – | forgets what was delivered, refused or ended |

When the app's connection closes, "Add someone" closes.

## A doodle (`org.glassine.Doodle`, major version 1)

Exactly 524,288 bytes: 1024 rows of 1024 grey pixels, 4 bits each, the left one in the high bits.
0 is black, 15 is white. There is no header. Another size is refused.

Roles: `send` and `receive`. It has no `about`. It may wait 30 days.

## A file (`org.glassine.File`, major version 1)

Any bytes, also none, up to 1 TiB. Roles: `send` and `receive`. It may wait 30 days.

`about` is `{"name": text}`. The receiver takes only the last part of it, without leading dots and
characters that don't show, at most 200 bytes. If it is taken, the file becomes `name (2).txt`.

From a friend each file is asked about first. From "me" it is taken without a question unless it
is over 1 GiB or would leave less than a tenth of the storage free. The last 64 MiB are never used.

It goes into the folder of `XDG_DOWNLOAD_DIR` in `user-dirs.dirs`, else `~/Downloads`. Until all of
it is there, it is called `.circles-LINK-ID.part`. It is never opened.
