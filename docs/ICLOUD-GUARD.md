# iCloud database guard

BashMac is a separate program in its own repository. It is not affiliated with
Apple or North Pole Security.

## Why: one serial queue for the live iCloud database

`bird` serves the live CloudDocs/FileProvider database on a single serial
database queue. `brctl status` walks every item on that queue, and the request
stays queued after the client exits; killing the terminal does not cancel it.
On Dec 22, 2026, 24 queued calls of this kind stopped all downloads on an
affected Mac.
That is a live-queue lock, not a disk-space or network outage.

## Commands and what the guard does

| Command | Effect | Guard action |
| --- | --- | --- |
| `brctl status`, `dump`, `diagnose`, `monitor` | Walks or holds bird's single database queue; the request survives the client. | Refused at covered entry points; prints the alternatives below. |
| `fileproviderctl dump`, `diagnose`, `check`, `repair` | Same live provider database class. | Refused at covered entry points; prints the alternatives below. |
| `sqlite3` on `~/Library/Application Support/CloudDocs` or FileProvider | Reads or locks the live SQLite stores directly. | Refused at covered entry points; prints the alternatives below. Other SQLite paths are not affected. |
| `brctl download FILE` | Explicitly materializes one cloud-only file. | Allowed; this is the prescribed way to get a file. |
| `cat FILE`, `tail FILE` | Reading a `dataless` file triggers on-demand download from iCloud. | Local files pass through; a cloud-only (`dataless`) target is refused with the alternatives below. |
| `ls -lO FILE` | Reports local vs. `dataless` state without downloading. | Allowed; this is the prescribed check. |

Every refusal for an iCloud-locking command or a cloud-only file tells the agent
what to do instead:

- Is a file local: `ls -lO FILE` (the word `dataless` means it is only in iCloud).
- Get it: `brctl download FILE`, then wait until `ls -lO` no longer shows `dataless`.

## What is covered

See [How it works](HOW-IT-WORKS.md). This is a shell-entry guard, not a system-wide
filter: a program that opens iCloud's databases with its own code is outside it.
