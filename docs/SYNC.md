# Skyshot devices: clipboard and screenshots shared between computers

Status: design, agreed with the owner on 29 Nov 2026, with the Mac session's notes added the
same day (section "System notes"). Built on both systems: phase 1 (group, joining, finding,
connections) and phase 2 (copied text), tried between the owner's PC and Mac on 29 Nov 2026,
and the clipboard history (phase 4). After the independent audit of c958c58 the protocol is
version 2: the announcement's tag covers its port and its Add device mark, and the handshake
no longer shows the group's id; a connection counts only after a sealed Hello. Screenshots
(phase 3) are not built.

## What is in the program (1.6)

This comes first because the rest of the document is the design as it was agreed and built in
phases, and parts of it describe plans that were dropped. What Skyshot sends between the
computers of a group is exactly this:

- `Hello` (name, version, whether it takes screenshots), `Ping`,
- `Clip`: copied text, up to 1 MB,
- `Picture`: a screenshot copied with Skyshot (a PNG), up to 25 MB,
- and, after 1.6.0 (owner's choice, 30 Nov 2026), the clipboard histories are brought up to
  date when two computers connect: `Have` (sent once, after Hello: whether the sender takes
  text and screenshots, and for each entry of its history whether it is a picture, its name
  and when it was copied), then `Past` and `PastPicture` for what the other one lacks (when
  it was copied, the name of the computer it was copied on, the text or the PNG). What comes
  this way goes into the history at its own time and is not put on the clipboard. A name is
  24 hex digits of the SHA-256 of the PNG, or of the text with LF line ends. Newest first;
  when the other history is full, nothing older than its oldest entry; at most 150 MB of
  pictures for one connection. A Skyshot that does not know `Have` (1.6.0 and older) lets it
  be: nothing is brought up to date with it, and nothing else changes. "Clear all" stays each
  computer's own, and what was cleared stays cleared there: a computer remembers when it last
  cleared its history (`history-cleared` beside the list), says so in `Have` (`since`), is sent
  nothing copied up to that moment, and takes nothing that old if it is sent all the same.
  (The other computers keep their own lists; clearing does not travel.)

- Pinned entries (after 1.7.0): `Have` also says for each entry whether it is pinned and since
  when, lists what the sender unpinned and no longer holds (`unpinned`), and says that it
  knows pins (`pins`). `PinnedText` and `PinnedPicture` (kinds 8 and 9: when copied, when
  pinned, the computer's name, the text or PNG) carry a pinned entry the other one lacks, when
  they connect and at once when something is pinned; `Unpin` (kind 10: picture or not, the
  name, when) says an entry was unpinned. The later choice counts on both sides. A pinned
  entry is taken whatever its age and whenever the history was cleared. A Skyshot that does
  not say `pins` is sent none of these.

- With "Keep a clipboard history" off no other computer learns anything of what the history still
  holds: no `Have` is sent, so neither the list nor when it was
  cleared or what was unpinned, nothing is sent for the `Have` of another one, and `PinnedText`,
  `PinnedPicture` and `Unpin` do not go either. A pinned entry is a part of the history like any
  other: a pin says that it is to stay here, not that it may leave. There is no message that asks
  for an entry by its name. New copies (`Clip`, `Picture`) go as ever, and so does a picture the
  user pins on another computer's screen by hand (`Pin`), which is no part of the history. Turned
  on again, computers that were told nothing are met anew and the histories are brought up to date.

Not built, and not planned: sending saved files, PDFs or recordings; images copied in other
programs. Where a section below speaks of those, it is history. Each kind has its own switch
("Share copied text", "Share copied screenshots"); with a switch off, that kind is neither
sent nor taken, nor kept in the history when it comes, and the histories are not brought up
to date for that kind.

## What the owner asked for

- Several computers in any mix (two PCs and a Mac, two Macs and a PC, more), not just a pair.
- No account and no server. The computers talk to each other directly on the same network
  (home or office Wi-Fi or cable). Away from that network nothing is shared; that is accepted.
- Everything copied as text on one computer is on the clipboard of the others, by itself.
- Screenshots (and, if switched on, recordings) saved on one computer appear in the
  screenshots folder chosen on each of the others.
- A folder that OneDrive or iCloud already keeps in step stays a fine way to share pictures and
  needs no code: choose it in the panel on every computer. The two ways must not fight
  (see "File names").

## How it works, in one paragraph

The computers form a group. A group is one secret key that every member holds. A new computer
joins by typing a six-digit code that a member shows; the code is good for one try and two
minutes. Members find each other with small announcements on the local network, connect to each
other directly, prove that they hold the group's key, and from then on send each other what was
copied and what was saved, encrypted. There is no computer in the middle.

## Parts

### 1. Identity and the group

- Each computer has a random 16-byte id and a name (the computer's name at first, editable).
- The group is a random 32-byte key plus a random 8-byte group id. The first computer makes it
  when the owner switches sharing on.
- The key is not in `config.json`. On Windows it is `group.key` sealed with DPAPI
  (`CryptProtectData`). On a Mac it is `group.key` beside the settings, readable by this user
  only (0600): it was a login Keychain item until 29 Nov 2026, but an app signed without an
  Apple team is known to the Keychain by the hash of its code, so every build and every update
  asked for the login password (owner's choice: a private file instead; back to the Keychain
  once the app has a Developer ID). A key still in the Keychain is moved into the file once and
  taken out of the Keychain. With `SKYSHOT_CONFIG_DIR` set (tests), the key
  is a file in that folder instead, so that test instances and unsigned builds never prompt. `config.json` holds the device id and name, the switches, and the list
  of known devices (id, name, last seen).
- "Leave group" forgets the key. Removing one computer from the others means: leave on that
  computer; if it was lost, make a new group on the rest (a new key) and join them again.

### 2. Joining (pairing)

- A member chooses "Add device": it shows six digits and, for two minutes, answers joining
  requests. A newcomer chooses "Join" and types the digits.
- The digits never cross the network. Both sides run SPAKE2 (a password-authenticated key
  exchange, crate `spake2`) with the digits as the password. Someone listening or in the middle
  gets one guess in a million per code, and a wrong guess ends that code.
- With the key the exchange gives, the member sends the group id and the group key
  (ChaCha20-Poly1305). The newcomer stores them and is a member.

### 3. Finding each other

- Shared code with `std::net::UdpSocket`, the same on both systems: every member sends a small
  datagram to the local broadcast address and to one multicast group every few seconds and when
  it starts, on a fixed port.
- It carries: a magic word, the protocol version, the device id, the TCP port it listens on, a
  random salt, and a tag = the first 8 bytes of HMAC-SHA256(group key, salt and device id). Only
  members can tell that the sender is one of them; nobody else learns which group it is.
- While "Add device" is open, the datagram also says so, so that a newcomer finds the member.
- If a network drops broadcasts, a member's address can be typed by hand (later, if needed).
- First use asks the system for permission: Windows Firewall asks once to allow Skyshot on
  private networks; macOS asks for "Local Network" access (`NSLocalNetworkUsageDescription` in
  Info.plist, added by `mac/bundle.sh`), and with the macOS firewall on, also whether to accept
  incoming connections.
- Until the user answers, sending fails quietly. That is not an error that switches sharing
  off: announcing and connecting simply go on trying.

### 4. The connection

- TCP, one connection per pair of members. The one with the lower device id connects first;
  if it cannot reach the other (a firewall that refuses incoming connections), the other tries
  the opposite way. So it is enough that one side of each pair accepts connections.
- Both sides send 32 random bytes. The two session keys (one per direction) are
  HKDF-SHA256(group key, both randoms, a label). Every message is a frame: length, then
  ChaCha20-Poly1305 with a counter as the nonce. A side that does not hold the group key cannot
  produce one valid frame, and the connection is dropped at the first bad one.
- The first frame each way is Hello (device id, name, Skyshot version, protocol version).
- Known limit: no forward secrecy (a stolen group key reads recorded traffic). Accepted for a
  home network; noted here so it is a choice, not an accident.

### 5. What is sent

| Message | When | Limits |
|---|---|---|
| Clip (text) | the clipboard changed to text | up to 1 MB |
| Clip (picture, PNG) | the clipboard changed to a picture (phase 3) | up to 25 MB |
| File (screenshot) | Skyshot saved a screenshot | whole file, with its SHA-256 |
| File (recording) | Skyshot saved a recording, if switched on | whole file, in pieces |
| List / Want | on connecting: what each side has from the last 30 days, and what it lacks (phase 3) | names, sizes, checksums |
| Ping | every 10 s; no frame for 30 s means the connection is dead (sleep, a new Wi-Fi network): it is dropped, and announcing and connecting start again | |

Clipboard rules:

- Watching: `AddClipboardFormatListener` on Windows; the pasteboard's change count, looked at
  twice a second, on a Mac.
- Reading may not be allowed: since macOS 15.4 an app that reads the general pasteboard by
  itself gets a system question (`NSPasteboard.accessBehavior`, "ask" by default; the user can
  set it per app in System Settings). The change count can be watched freely, the content not.
  So the shared code's clipboard watcher answers one of three things: text, nothing new, or
  "not allowed". While it is not allowed, the Mac reads once to bring up the question and then
  not again until the setting changes; it does not ask at every copy.
- Writing a received clip needs no permission, so a computer that may not send can still
  receive. The Devices window shows this per computer ("receives only: allow pasteboard access
  in System Settings").
- Never sent: what a password manager marked as private
  (`ExcludeClipboardContentFromMonitorProcessing`, `CanIncludeInClipboardHistory` = 0 on
  Windows; `org.nspasteboard.ConcealedType`, `TransientType` and `AutoGeneratedType` on a Mac,
  which can be seen without reading the content).
- Text travels with LF line ends; each system turns them into its own when it puts the text on
  its clipboard (CRLF on Windows). The no-echo checksum is taken over the LF text.
- No echo: a clip that arrived is remembered by its checksum, and the change it causes on this
  computer's clipboard is not sent back.
- Two computers copy at once: the later one wins on all.
- "Pause sharing" in the panel stops sending and receiving at once.

File names:

- A received file keeps its name and goes into this computer's own screenshots (or recordings)
  folder. If a different file of that name is already there, the sender's name is added:
  `Screenshot 7 (MacBook).png`. The same content is never stored twice (checksum).
- If the folder is one that OneDrive or iCloud already keeps in step, the checksum rule makes
  the two ways harmless together; the panel still says that one of them is enough.
- Deleting a file on one computer does not delete it on the others.

### 6. What the owner sees

- Panel: one new row, "Devices", with how many are connected. It opens a window in the look of
  the installer's window (`src/ui/devices.rs`, shared picture):
  - the list of computers with a dot (connected or not) and their names;
  - "Add device" (shows the six digits) and "Join a group" (six boxes to type them);
  - switches: "Share the clipboard", "Share screenshots", "Share recordings" (off at first),
    "Pause sharing";
  - "Leave group".
- A note on screen the first time something arrives from another computer, then silence.
- README and the panel say plainly what is sent and that it stays on the local network.

## Where the code goes

| Part | Where | Shared? |
|---|---|---|
| Messages, frames, keys, checksums | `src/sync/proto.rs` | shared |
| Announcements, connections, threads | `src/sync/net.rs` | shared (`std::net`) |
| Joining (SPAKE2) | `src/sync/pair.rs` | shared |
| What to do with a clip or a file; rules above | `src/sync/mod.rs` | shared |
| The window's picture | `src/ui/devices.rs` | shared |
| Watching and setting the clipboard | `src/win/clip.rs`, `src/mac/clip.rs` | own |
| Keeping the group key (DPAPI file, private file on a Mac) | `src/win/secret.rs`, `src/mac/secret.rs` | own |

`src/sync` depends on nothing in `src/win` or `src/mac`. What it needs from a system is a few
small functions each system gives (as `output::save_dialog` is): load and store the key, read
the clipboard (text, nothing new, or not allowed), write the clipboard, and wake the main
thread. A system that has not written them yet has stubs, so it still builds.
| The window, the panel row, waking the main thread | `src/win`, `src/mac` | own |

New crates: `spake2`, `chacha20poly1305`, `hkdf`, `sha2`, `hmac`, `getrandom` (all RustCrypto,
no C code). Measured: the Windows program grew from 1.15 MB to 1.36 MB with phase 1.

## System notes

- **Mac, App Nap:** Skyshot has no window most of the time, and macOS slows the timers of such
  apps. While sharing is on, the Mac side holds an activity (`NSProcessInfo beginActivity`)
  so that announcing and the pasteboard look are not delayed.
- **README and release notes:** "Your pictures and recordings never leave your computer" must
  change when sharing exists, to: they leave it only when sharing is switched on, and then
  only to your own computers on the local network.

## Phases

Each phase ends with both systems built, tried, `docs/FEATURES.md` updated, and the owner
trying it between his real computers. Nothing is released before that.

0. **Pictures through OneDrive or iCloud (no network code).** README says how. Done when the
   owner has the same folder chosen on two computers and sees a screenshot arrive.
1. **Group, joining, finding, connection.** The Devices window with "Add device" and "Join";
   computers show as connected. Nothing is shared yet. Done when three instances (see Testing)
   form a group and reconnect after a restart.
2. **Clipboard text.** The switch, the private-content rule, no echo, pause. Done when text
   copied on one computer can be pasted on the others within a second, and a password copied
   from a password manager does not arrive.
3. **Screenshots and clipboard pictures.** Files on save, the 30-day catch-up on connecting,
   the name rule; then recordings behind their switch. Done when a screenshot taken while one
   computer was off arrives after it comes on.
4. **Clipboard history in the panel** (the last ten). Optional.

## Testing

- Two or three instances on one computer: `SKYSHOT_CONFIG_DIR=folder` gives each its own
  settings, key and folders, and `SKYSHOT_SYNC_PORT` its own port. This lets each session test
  the shared code alone, without the other system. (A fake clipboard for these runs:
  `SKYSHOT_SYNC_CLIP=file`, so that tests do not touch the owner's clipboard.)
- Unit tests for the shared parts: frames, a wrong key, a wrong code, echo, the name rule.
- Windows with Mac for real can only be tried by the owner; say so in every report.

## Owner's decision on phase 3 (29 Nov 2026)

Only screenshots that Skyshot copies travel (clipboard and history), behind their own switch
"Share copied screenshots". Saved files (PNG, PDF, recordings in the folders) are not shared and
will not be built; the catch-up of missed files goes with them.

## Not in this design

- Sharing across the internet (needs a server; the owner does not want one for now).
- Phones.
- Deleting or renaming files across computers.
