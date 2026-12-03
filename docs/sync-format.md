# omatodo sync folder format (version 1)

omatodo syncs through a folder that another program (Syncthing, Nextcloud, Dropbox…) keeps the same on
every device. This document describes everything in it, so other programs (or a person with the
passphrase) can read and write it. Code: `core/src/sync/format.rs`, `core/src/sync/crypto.rs`.

## Layout

```
omatodo-sync/
  README.txt                    a short note on what this folder is
  key.age                       the folder key, encrypted with the passphrase
  history.age                   the id of the shared history, encrypted (the one trusted)
  history                       the same id as plain text, a note for people and tools
  devices/<device-id>/          written only by that device
    device.age                  its device file
    changes-000124.age          change files, numbered from 1 without gaps; never edited
    checkpoint.age              its checkpoint
    theme.age                   a computer's colors (for the phone)
    removed/<device-id>.age     devices this device removed (encrypted, see below)
```

A file is written under a temporary name (`.tmp-…`) and renamed when complete; readers ignore names they
don't know. A temporary file more than an hour old in a device's own folder is a write that was cut off;
that device removes it during its next round. A phone can't replace a file in one step: it removes the
old one first, so a rewritten file (`device.age`, `checkpoint.age`, `theme.age`) can be missing for a
moment, never partial; readers take that as not there yet. Only the device a folder belongs to writes in
it (a remover also deletes the removed device's folder).

Only what opens with the folder key is acted on: someone who can write in the synced folder but
has no passphrase can't remove a device or start another list. A removal mark is JSON,
`{"version":1,"history":"8Kq…","removed":"3fJ…","at_ms":1791676800000,"remover":"9aB…"}`, and counts
only for its history, the device its name says, and (when `remover` is present) the folder it lives
in. A folder made before the history was sealed gets `history.age` from the first device whose
history matches the plain note.

A new key (for a lost device) starts the folder over: `key.age` holds a new key, `history.age`
a new history sealed with it, and every device folder goes (nothing in them opens with the new
key). A device whose key no longer opens `history.age`, nor any other device's file, asks for the
new passphrase and merges its list back in.

## Encryption

Every `.age` file is in the [age format](https://age-encryption.org/v1) (`age-encryption.org/v1`).

- `key.age` holds an age X25519 identity (`AGE-SECRET-KEY-1…`), encrypted with the passphrase (age's
  scrypt recipient, work factor 2^16, so a phone can open what a fast computer locked; readers accept
  up to 2^18).
- Every other `.age` file is encrypted to that identity's public key.

With the `age` tool and the passphrase:

```bash
age -d key.age > key.txt
age -d -i key.txt devices/<device-id>/changes-000124.age
```

Because age authenticates every byte, a damaged or partly synced file fails to decrypt; readers retry
later and never use part of a file.

## Change files

UTF-8 text: a header line, then one change per line, each a JSON object.

```json
{"version":1,"history":"8Kq…","device":"3fJ…","number":124}
{"stamp":"1791676800000.0.3fJ…","uid":"9hX…","kind":"task","op":"create","fields":{"title":"Call mom","notes":"","status":0,"start":0,…}}
{"stamp":"1791676801000.0.3fJ…","uid":"9hX…","kind":"task","op":"update","fields":{"notes":"Ask about Sunday"},"base_notes":""}
{"stamp":"1791676802000.0.3fJ…","uid":"9hX…:Ty5…","kind":"link","op":"update","fields":{"present":true}}
```

- `kind`: `task` (to-dos, projects and headings), `area`, `tag`, `link` (a tag on a to-do), `checklist`.
- `op`: `create` (all fields), `update` (the changed fields), `delete`.
- `fields`: the item's columns, with these names: `index` (`idx`), `today_index` (`today_idx`) and the
  references `project`, `area`, `heading`, `template` (a repeat's template), `task` (a checklist
  item's to-do), which hold the other item's uid. Values are as stored: numbers, text, `null`; days are
  `YYYY-MM-DD`, times `HH:MM`, moments Unix seconds.
- Readers check every value: one of the wrong kind (a fraction where a whole number goes, text
  that isn't a day or a time) is left out, and a change that can't be applied at all is skipped
  and reported; neither stops the rest of the file.
- `base_notes`: on a notes change, the notes it started from.
- Never synced: `reminded_on` (each device shows its own reminders), settings.

A file whose header `version` is higher than the reader's is not applied ("update omatodo").
A file whose `history` differs from the folder's history (`history.age`) is ignored.

## Ids

- Items: random 128-bit ids (base58 or 32 hex characters; treat them as opaque text).
- A tag's id is derived from its name: base58 of the first 16 bytes of SHA-256 of `tag:<name in
  lowercase>`, so a tag made on two devices is one tag. Tags are never deleted (a delete for a tag
  is ignored), so a name is always the same tag on every device.
- A repeat's copy for a day: `instance:<template uid>:<YYYY-MM-DD>`, hashed the same way; a copied
  checklist item: `checklist:<copy uid>:<template item uid>`.
- A link's id: `<task uid>:<tag uid>`.

## Stamps and merging

A stamp is `ms.counter.device` (`.d` appended for automatic changes): wall-clock milliseconds, a
counter, and the device id: a hybrid logical clock. A device never stamps lower than any stamp it
has seen. Stamps compare by ms, counter, device, then automatic after not.

Applying a change, field by field: the value with the higher stamp wins; equal stamps keep the larger
value (compared as canonical JSON). A delete is final: later changes to that uid are dropped (links
are never deleted, only `present: false`). A change that refers to an item not yet seen waits until
it arrives. A reference to a deleted item is simply empty (its stamp stays, so a newer move still
wins): a to-do of a deleted project keeps its place in time (Anytime, Someday, a date) without the
project, a heading without its project is no longer shown, a to-do under a deleted heading stays in
its project. Nothing depends on whether the move or the deletion arrived first. Only a checklist
item goes with its deleted to-do (it never moves to another one), stamped as an automatic change
after the later of the two. When notes were edited on two devices, the lines are merged against
`base_notes`; lines changed on both sides keep both versions, the older first.

Applying the same changes in any order, any number of times, gives the same list.

## Checkpoints

JSON: the whole list as one device has it.

```json
{"version":1,"history":"8Kq…","device":"3fJ…","covers":{"Phone…":7},
 "items":{"9hX…":{"kind":"task","fields":{"title":["Call mom","1791676800000.0.3fJ…"],…}}},
 "tombstones":{"Gone…":"1791676900000.0.3fJ…"}}
```

`covers` says which change files of each device the checkpoint already includes. Tag links appear
whether on or off (an "off" link with its stamp carries a removal). `pending` (left out when empty)
holds the changes from covered files that still wait for an item they refer to, as change lines:
covering a file means carrying everything in it. A new device applies every
checkpoint in the folder (applying one is the same as applying its changes, in any order), then reads
each device's change files after the furthest checkpoint's `covers`. A device that finds files it
never read already trimmed applies a checkpoint that covers them; when none does, it waits, and asks
only if that lasts (see Trimming).

## Device files

JSON: `{"version":1,"device":"3fJ…","history":"8Kq…","name":"laptop","active_ms":1791676800000,"seen":{"Phone…":7}}` —
the device's id and history (optional for compatibility with earlier files; verified when present),
name, when it was last active (its own clock), and the highest change file it has read from each
device without a gap.

## Theme files

JSON, written by a computer when the colors it shows change:
`{"version":1,"current":"tokyo-night","palettes":{"tokyo-night":{"background":"#1a1b26","accent":"#7aa2f7",…},…}}`.
`palettes` holds every installed Omarchy theme's `colors.toml` colors exactly as written (only `#rrggbb`
values); `current` names the one omatodo shows there. A phone follows the most recently active
computer's `current` palette, or one the person picks; nothing else uses these files.

## Trimming

A device deletes one of its own change files once every device in the folder (minus removed ones)
has read it, after writing a checkpoint that covers it. A device that finds another device's oldest
remaining file newer than what it has read applies a checkpoint that covers the missing files; when
none does, it waits (the files or a checkpoint may still be on their way) and, if the gap lasts 10
minutes, asks. It never merges silently.
