# Orbimail

[Français](README.md) · **English**

All-in-one mail client for Windows and Linux: mail, calendars, contacts, tasks, notes, RSS feeds and team messaging in a
single window with tabs. An original application whose features are inspired by eM Client, Thunderbird and Betterbird, and
whose look comes from [Orbiterm](https://github.com/Kaguyu-M/orbiterm).

> Version 0.1: a first, still young version. Keep a copy of your messages on the server (IMAP).

| Area | Features |
|---|---|
| Accounts | IMAP (instant delivery), POP3, SMTP; unlimited accounts; settings found from the address, also for a domain hosted by OVH, Google, Microsoft, Gandi, Infomaniak…; password in the system keyring; aliases; **work / personal** profiles, each with its own quiet hours |
| Mail | unified inbox, conversations, smart folders, favourites, tags, pins, notes on a message, **snooze**, **no-reply alert**, ignored conversations, “Undo” after archiving, moving or deleting, offline reading |
| Search | full text and operators (`from:` `to:` `subject:` `in:` `tag:` `has:attachment` `is:unread` `after:7d` `larger:5M` `/expression/`, `-` to exclude) |
| Writing | rich or plain text editor, signatures per account, templates, quick texts (word + Tab), **undo send**, **scheduled sending**, mail merge, read receipt, forgotten attachment warning |
| Automation | rules on arrival, quick actions (Ctrl+1 to 9), command palette (Ctrl+K), editable shortcuts |
| Privacy | remote images blocked, **trackers** spotted and named, warning when a link does not lead where it says, one-click unsubscribe, **OpenPGP** and **S/MIME** signature and encryption, optional encrypted local copy, **learning junk filter** running on this computer, translation by the service of your choice |
| Calendar, tasks | CalDAV, local or online (ICS) calendars, day / week / month / list views, recurrence, reminders, invitations sent and received, quick add “Lunch tomorrow 12:30 @ Lyon” |
| Contacts | CardDAV and local address books, mailing lists, duplicate merging, birthdays, vCard and CSV import |
| Others | notes, all attachments in one view, RSS / Atom feeds, Teams / Slack / WhatsApp Web in tabs |
| Data | **move from Thunderbird and Outlook** (mail, contacts, calendars, tasks, account settings), import and export (mbox, eml, ics, vcf, csv), automatic backup, restore |
| Updates | new versions announced; on Windows, installed from the application once their signature is checked |
| Look | French and English, a clean modern style or the classic style, each in cream, brown, light grey, dark grey, cyberpunk or ASCII; light or dark violet in the modern style |

What is missing compared with eM Client, Thunderbird and Betterbird: [`docs/COMPARAISON.md`](docs/COMPARAISON.md) (in French).

## Installing from source

You need [Node.js](https://nodejs.org) 22 and stable [Rust](https://rustup.rs).

```bash
npm ci
npm run installer            # Windows: builds, installs for the user, starts
npx tauri build              # Linux: .deb and .rpm in src-tauri/target/release/bundle
```

`npm run installer` can be run again after each change: accounts, messages and settings are kept.

## Connecting an account

- **Most providers**: address and password are enough.
- **Domain at OVH**: full address and password of the address (the webmail one). The server is found by itself, also for the
  Email Pro and Exchange offers.
- **Gmail, iCloud, Yahoo**: create an *app password* (Orbimail gives the link).
- **Outlook.com, Microsoft 365**: “Microsoft” button of the add window, then sign in with the browser. The first time, Microsoft
  asks for a free application identifier: Orbimail opens the page and gives the steps. The “Google” button works the same way.
  Exchange (EWS, Graph) is not supported: the account must allow IMAP and SMTP.

## Moving from another program

File menu → “Move from Thunderbird or Outlook…”. The Thunderbird profile and the Outlook files (.pst) are found automatically or
chosen by hand; they are only read. A second import doubles nothing. Passwords are not taken over.

## Security

Passwords and keys: only in the system keyring (Windows Credential Manager, Secret Service on Linux). 
Messages kept offline are in a file of your profile, in clear at first. Settings → Security → “Encrypt the local copy…”
encrypts it (SQLCipher, AES-256), and the backups too. Write down the **recovery key** that is shown: it is needed if the
keyring is lost or to restore a backup on another computer, and nobody can recover it. The former clear file is deleted, but a
disk may keep traces of it: encrypting the disk too (BitLocker, LUKS) remains the best protection against theft.

## Licence

MIT. See [`LICENSE`](LICENSE).
