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
     "new": false, "caps": {"org.glassine.Doodle": true}, "waiting": 2}
  ],
  "add": null,
  "doodles": [{"id": "ab…", "link": "3f…", "secs": 40, "seen": false}],
  "outbox": [{"id": "cd…", "link": "3f…", "cap": "org.glassine.Doodle", "secs": 10, "state": "waiting"}]
}}
```

- Every `id` is text, and means nothing to the app.
- `name` is what the other account calls itself, `shown` what the person calls it, or else `name`.
  Show `shown`.
- `active: false`: it waits for the other person to confirm. `here`: recognised on this network
  in this turn. `new`: a "Me" link younger than 7 days.
- `doodles`: received, newest first. `secs`: how long ago, for outbox too.
- `outbox`, newest first. `state`: `waiting`, or how it went: `delivered`, `refused`, `ended`.
  Those stay until the person has seen them (`outbox-clear`), and for at most a day.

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
for the log, not for the person, except `full` (1000 messages wait already). `doodle-get` is
answered with `{"doodle": N, "data": "<base64>"}`.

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
| `outbox-withdraw` | `id` | |
| `outbox-clear` | – | forgets what was delivered, refused or ended |

When the app's connection closes, "Add someone" closes.

## A doodle (`org.glassine.Doodle`, major version 1)

Exactly 524,288 bytes: 1024 rows of 1024 grey pixels, 4 bits each, the left one in the high bits.
0 is black, 15 is white. There is no header. Another size is refused.

Roles: `send` and `receive`. It has no `about`. It may wait 30 days.
