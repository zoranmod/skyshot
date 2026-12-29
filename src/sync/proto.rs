//! The wire: random bytes, keys, sealed frames, the announcement and the messages.
//! (Why it is built this way: docs/SYNC.md.)

use chacha20poly1305::aead::{Aead, KeyInit};
use chacha20poly1305::{ChaCha20Poly1305, Key, Nonce};
use hmac::{Hmac, Mac};
use sha2::Sha256;
use std::io::{Read, Write};

type HmacSha256 = Hmac<Sha256>;

pub const MAGIC: &[u8; 4] = b"SKYS";
/// The protocol's version: computers that differ here ignore each other. (2: the
/// announcement's tag covers its port and its "Add device" mark; the handshake no longer
/// shows the group's id.)
pub const VERSION: u8 = 2;

pub type Id = [u8; 16];

/// What makes a group: its id (not secret) and its key (secret).
#[derive(Clone, PartialEq)]
pub struct Group {
    pub id: [u8; 8],
    pub key: [u8; 32],
}

pub fn random<const N: usize>() -> [u8; N] {
    let mut b = [0u8; N];
    getrandom::getrandom(&mut b).expect("the system gave no random bytes");
    b
}

pub fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

pub fn unhex<const N: usize>(s: &str) -> Option<[u8; N]> {
    // (by bytes, two at a time: a letter that is not a hexadecimal digit is refused, whatever
    // it is, without cutting a string in the middle of a character)
    let b = s.trim().as_bytes();
    if b.len() != N * 2 {
        return None;
    }
    let digit = |c: u8| (c as char).to_digit(16).map(|d| d as u8);
    let mut out = [0u8; N];
    for (i, o) in out.iter_mut().enumerate() {
        *o = digit(b[i * 2])? << 4 | digit(b[i * 2 + 1])?;
    }
    Some(out)
}

pub fn hmac(key: &[u8], parts: &[&[u8]]) -> [u8; 32] {
    let mut m = <HmacSha256 as Mac>::new_from_slice(key).expect("any key length");
    for p in parts {
        m.update(p);
    }
    m.finalize().into_bytes().into()
}

/// Compares in constant time (a tag, a confirmation).
pub fn same(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

pub fn hkdf(key: &[u8], salt: &[u8], info: &[u8]) -> [u8; 32] {
    let mut out = [0u8; 32];
    hkdf::Hkdf::<Sha256>::new(Some(salt), key).expand(info, &mut out).expect("32 bytes fit");
    out
}

/// Seals frames in one direction: ChaCha20-Poly1305 with a counter as the nonce.
pub struct Sealer {
    cipher: ChaCha20Poly1305,
    counter: u64,
}

fn nonce(counter: u64) -> Nonce {
    let mut n = [0u8; 12];
    n[4..].copy_from_slice(&counter.to_le_bytes());
    *Nonce::from_slice(&n)
}

impl Sealer {
    pub fn new(key: &[u8; 32]) -> Sealer {
        Sealer { cipher: ChaCha20Poly1305::new(Key::from_slice(key)), counter: 0 }
    }

    pub fn seal(&mut self, plain: &[u8]) -> Vec<u8> {
        let n = nonce(self.counter);
        self.counter += 1;
        self.cipher.encrypt(&n, plain).expect("sealing cannot fail")
    }

    /// Opens the next frame from the other side; None when it was not sealed with this key, or
    /// not in order: the connection is then dropped.
    pub fn open(&mut self, sealed: &[u8]) -> Option<Vec<u8>> {
        let n = nonce(self.counter);
        self.counter += 1;
        self.cipher.decrypt(&n, sealed).ok()
    }
}

/// A frame: its length (4 bytes, big-endian), then its bytes.
pub fn write_frame(w: &mut impl Write, data: &[u8]) -> std::io::Result<()> {
    let mut buf = Vec::with_capacity(4 + data.len());
    buf.extend_from_slice(&(data.len() as u32).to_be_bytes());
    buf.extend_from_slice(data);
    w.write_all(&buf)?;
    w.flush()
}

/// A frame of at most `max` bytes: before the other side has proved anything, only small
/// frames are taken, so that a stranger cannot make this computer set aside memory.
pub fn read_frame_max(r: &mut impl Read, max: usize) -> std::io::Result<Vec<u8>> {
    let mut len = [0u8; 4];
    r.read_exact(&mut len)?;
    let len = u32::from_be_bytes(len) as usize;
    if len > max {
        return Err(std::io::Error::new(std::io::ErrorKind::InvalidData, "frame too large"));
    }
    let mut data = vec![0u8; len];
    r.read_exact(&mut data)?;
    Ok(data)
}

/// What a computer says about itself on the local network every few seconds.
pub struct Announce {
    pub id: Id,
    /// The TCP port it accepts connections on.
    pub port: u16,
    /// "Add device" is open on it: a newcomer may join through it.
    pub pairing: bool,
    /// It proved that it holds the key of the receiver's group.
    pub member: bool,
}

const ANNOUNCE_LEN: usize = 4 + 1 + 16 + 2 + 1 + 16 + 8;

pub fn announce(id: &Id, port: u16, pairing: bool, group: Option<&Group>) -> Vec<u8> {
    let salt: [u8; 16] = random();
    let mut out = Vec::with_capacity(ANNOUNCE_LEN);
    out.extend_from_slice(MAGIC);
    out.push(VERSION);
    out.extend_from_slice(id);
    out.extend_from_slice(&port.to_be_bytes());
    out.push(pairing as u8);
    out.extend_from_slice(&salt);
    match group {
        Some(g) => out.extend_from_slice(&announce_tag(g, &salt, id, port, pairing)),
        None => out.extend_from_slice(&[0u8; 8]),
    }
    out
}

/// Members' proof on an announcement: it covers everything a receiver acts on.
fn announce_tag(g: &Group, salt: &[u8], id: &Id, port: u16, pairing: bool) -> [u8; 8] {
    let t = hmac(&g.key, &[b"announce 2", &g.id, salt, id, &port.to_be_bytes(), &[pairing as u8]]);
    t[..8].try_into().unwrap()
}

pub fn read_announce(b: &[u8], group: Option<&Group>) -> Option<Announce> {
    if b.len() != ANNOUNCE_LEN || &b[..4] != MAGIC || b[4] != VERSION {
        return None;
    }
    let id: Id = b[5..21].try_into().ok()?;
    let port = u16::from_be_bytes([b[21], b[22]]);
    let pairing = b[23] & 1 != 0;
    let salt = &b[24..40];
    let tag = &b[40..48];
    let member = group.map(|g| same(&announce_tag(g, salt, &id, port, pairing), tag)).unwrap_or(false);
    Some(Announce { id, port, pairing, member })
}

/// What goes through a connection, once it is sealed.
pub enum Msg {
    /// The first message each way.
    /// `pictures`: this computer takes screenshots (Picture) too; one that does not say so is
    /// never sent one (its frames are only as large as a clip).
    /// `pin`: it shows a picture another computer of the group asks it to pin (Pin); one
    /// that does not say so is never sent one (a Skyshot before 2.0 does not know it).
    Hello { name: String, version: String, pictures: bool, pin: bool },
    Ping,
    /// Text that was copied on the sending computer, with LF line ends.
    Clip { text: String },
    /// A screenshot Skyshot copied on the sending computer, as a PNG.
    Picture { png: Vec<u8> },
    /// What the sending computer's clipboard history holds (sent once, after Hello), so that
    /// the other one can send what it lacks: whether it takes text and pictures for it, and
    /// for each entry whether it is a picture, its name and when it was copied.
    /// `since`: when the sender last cleared its history (0: never); it takes nothing copied
    /// up to then. Each entry also says whether it is pinned and since when; `unpinned` are
    /// entries the sender unpinned and no longer holds; `pins`: the sender knows the pinned
    /// messages below (a Skyshot before 1.8 does not, and is sent none). `keeps`: how many
    /// entries the sender keeps, its pinned ones apart (0 from a Skyshot before 2.4, which
    /// does not say).
    Have { text: bool, pictures: bool, since: u64, pins: bool, keeps: usize, items: Vec<(bool, String, u64, bool, u64)>, unpinned: Vec<(bool, String, u64)> },
    /// Text from the sender's history that the other one lacks: it goes into the history at
    /// its own time, and not onto the clipboard.
    Past { at: u64, from: String, text: String },
    /// A screenshot from the sender's history that the other one lacks, likewise.
    PastPicture { at: u64, from: String, png: Vec<u8> },
    /// A pinned text (pinned at `pin_at`): the other computer holds it pinned too. Sent when
    /// the histories are brought up to date, and at once when something is pinned.
    PinnedText { at: u64, pin_at: u64, from: String, text: String },
    /// A pinned screenshot, likewise.
    PinnedPicture { at: u64, pin_at: u64, from: String, png: Vec<u8> },
    /// The entry with this name was unpinned at `at`.
    Unpin { picture: bool, id: String, at: u64 },
    /// A picture pinned on the sending computer's screen, to be pinned on this one's too (the
    /// user chose this computer for it there). It goes to no clipboard and into no history.
    Pin { png: Vec<u8> },
    /// A computer of the group (`id`, 32 hex digits; it may be the receiver itself) was given
    /// this name on the sending computer: it is called so on every computer of the group.
    Rename { id: String, name: String },
    /// A computer of the group (`id`, 32 hex digits; it may be the receiver itself) was taken
    /// out of it on the sending computer: the others forget it and do not let it back in; it
    /// leaves the group (and asks whether to clear its clipboard history).
    Remove { id: String },
}

/// The largest screenshot that is shared, as a PNG.
pub const PICTURE_MAX: usize = 25 * 1024 * 1024;

/// The longest copied text that is shared, in bytes.
pub const CLIP_MAX: usize = 1 << 20;

pub fn encode(m: &Msg) -> Vec<u8> {
    match m {
        Msg::Hello { name, version, pictures, pin } => {
            let mut out = vec![1u8];
            out.extend_from_slice(serde_json::json!({ "name": name, "version": version, "pictures": pictures, "pin": pin }).to_string().as_bytes());
            out
        }
        Msg::Pin { png } => {
            let mut out = Vec::with_capacity(png.len() + 1);
            out.push(11u8);
            out.extend_from_slice(png);
            out
        }
        Msg::Picture { png } => {
            let mut out = Vec::with_capacity(png.len() + 1);
            out.push(4u8);
            out.extend_from_slice(png);
            out
        }
        Msg::Ping => vec![2u8],
        Msg::Have { text, pictures, since, pins, keeps, items, unpinned } => {
            let mut out = vec![5u8];
            let list: Vec<serde_json::Value> = items.iter().map(|(p, id, at, pinned, pin_at)| serde_json::json!([p, id, at, pinned, pin_at])).collect();
            let gone: Vec<serde_json::Value> = unpinned.iter().map(|(p, id, at)| serde_json::json!([p, id, at])).collect();
            out.extend_from_slice(serde_json::json!({ "text": text, "pictures": pictures, "since": since, "pins": pins, "keeps": keeps, "items": list, "unpinned": gone }).to_string().as_bytes());
            out
        }
        Msg::PinnedText { at, pin_at, from, text } => pinned(8, *at, *pin_at, from, text.as_bytes()),
        Msg::PinnedPicture { at, pin_at, from, png } => pinned(9, *at, *pin_at, from, png),
        Msg::Remove { id } => {
            let mut out = vec![13u8];
            out.extend_from_slice(serde_json::json!({ "id": id }).to_string().as_bytes());
            out
        }
        Msg::Rename { id, name } => {
            let mut out = vec![12u8];
            out.extend_from_slice(serde_json::json!({ "id": id, "name": name }).to_string().as_bytes());
            out
        }
        Msg::Unpin { picture, id, at } => {
            let mut out = vec![10u8];
            out.extend_from_slice(serde_json::json!({ "picture": picture, "id": id, "at": at }).to_string().as_bytes());
            out
        }
        // (when it was copied, the name of the computer it was copied on, then the thing itself)
        Msg::Past { at, from, text } => past(6, *at, from, text.as_bytes()),
        Msg::PastPicture { at, from, png } => past(7, *at, from, png),
        Msg::Clip { text } => {
            let mut out = vec![3u8];
            out.extend_from_slice(text.as_bytes());
            out
        }
    }
}

fn past(kind: u8, at: u64, from: &str, body: &[u8]) -> Vec<u8> {
    let name: String = from.chars().take(64).collect();
    let mut out = Vec::with_capacity(body.len() + name.len() + 11);
    out.push(kind);
    out.extend_from_slice(&at.to_le_bytes());
    out.extend_from_slice(&(name.len() as u16).to_le_bytes());
    out.extend_from_slice(name.as_bytes());
    out.extend_from_slice(body);
    out
}

/// A pinned entry: as `past`, with when it was pinned after when it was copied.
fn pinned(kind: u8, at: u64, pin_at: u64, from: &str, body: &[u8]) -> Vec<u8> {
    let mut out = past(kind, at, from, body);
    out.splice(9..9, pin_at.to_le_bytes());
    out
}

/// A name in the history: 24 lowercase hex digits, nothing else.
fn is_name(id: &str) -> bool {
    id.len() == 24 && id.bytes().all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
}

/// The parts of a Past or PastPicture message after its kind: (at, from, the thing itself).
fn unpast(b: &[u8]) -> Option<(u64, String, &[u8])> {
    let at = u64::from_le_bytes(b.get(..8)?.try_into().ok()?);
    let n = u16::from_le_bytes(b.get(8..10)?.try_into().ok()?) as usize;
    let name = std::str::from_utf8(b.get(10..10 + n)?).ok()?.chars().take(64).collect();
    Some((at, name, b.get(10 + n..)?))
}

/// The most entries of a history that are read from a Have: as many as a history can hold.
/// (It was 200 while histories kept up to 1000: everything past the 200th looked missing, and
/// was sent again at every connection.)
pub const HAVE_ITEMS: usize = crate::history::MOST_ITEMS + crate::history::MAX_PINNED;
/// The largest Have: `HAVE_ITEMS` entries of about 70 bytes each, and the unpinned ones, with
/// room to spare. (64 KiB held only about a thousand.)
pub const HAVE_MAX: usize = 256 * 1024;

/// None for a message this version does not know (a newer computer may send more kinds).
pub fn decode(b: &[u8]) -> Option<Msg> {
    match b.first()? {
        5 if b.len() <= HAVE_MAX => {
            let v: serde_json::Value = serde_json::from_slice(&b[1..]).ok()?;
            let flag = |k: &str| v.get(k).and_then(|x| x.as_bool()).unwrap_or(false);
            let yes = |x: Option<&serde_json::Value>| x.and_then(|x| x.as_bool()).unwrap_or(false);
            let num = |x: Option<&serde_json::Value>| x.and_then(|x| x.as_u64()).unwrap_or(0);
            let items = v
                .get("items")?
                .as_array()?
                .iter()
                .take(HAVE_ITEMS)
                .filter_map(|i| {
                    let id = i.get(1)?.as_str()?;
                    is_name(id).then(|| (yes(i.get(0)), id.to_string(), num(i.get(2)), yes(i.get(3)), num(i.get(4))))
                })
                .collect();
            let unpinned = v
                .get("unpinned")
                .and_then(|x| x.as_array())
                .map(|a| a.iter().take(200).filter_map(|i| { let id = i.get(1)?.as_str()?; is_name(id).then(|| (yes(i.get(0)), id.to_string(), num(i.get(2)))) }).collect())
                .unwrap_or_default();
            // (a number no history keeps is taken as not said)
            let keeps = usize::try_from(num(v.get("keeps"))).ok().filter(|k| *k <= crate::history::MOST_ITEMS).unwrap_or(0);
            Some(Msg::Have { text: flag("text"), pictures: flag("pictures"), since: num(v.get("since")), pins: flag("pins"), keeps, items, unpinned })
        }
        8 | 9 => {
            let (at, rest) = (u64::from_le_bytes(b.get(1..9)?.try_into().ok()?), b.get(9..)?);
            let (pin_at, from, body) = unpast(rest)?;
            if b[0] == 8 {
                Some(Msg::PinnedText { at, pin_at, from, text: copied_text(body)? })
            } else {
                (body.len() <= PICTURE_MAX && body.starts_with(b"\x89PNG")).then(|| Msg::PinnedPicture { at, pin_at, from, png: body.to_vec() })
            }
        }
        10 if b.len() <= 1024 => {
            let v: serde_json::Value = serde_json::from_slice(&b[1..]).ok()?;
            let id = v.get("id")?.as_str()?;
            is_name(id).then(|| Msg::Unpin { picture: v.get("picture").and_then(|x| x.as_bool()).unwrap_or(false), id: id.to_string(), at: v.get("at").and_then(|x| x.as_u64()).unwrap_or(0) })
        }
        6 => {
            let (at, from, body) = unpast(&b[1..])?;
            Some(Msg::Past { at, from, text: copied_text(body)? })
        }
        7 => {
            let (at, from, body) = unpast(&b[1..])?;
            (body.len() <= PICTURE_MAX && body.starts_with(b"\x89PNG")).then(|| Msg::PastPicture { at, from, png: body.to_vec() })
        }
        1 => {
            let v: serde_json::Value = serde_json::from_slice(&b[1..]).ok()?;
            let s = |k: &str| v.get(k).and_then(|x| x.as_str()).unwrap_or("").chars().take(64).collect::<String>();
            let flag = |k: &str| v.get(k).and_then(|x| x.as_bool()).unwrap_or(false);
            Some(Msg::Hello { name: s("name"), version: s("version"), pictures: flag("pictures"), pin: flag("pin") })
        }
        12 if b.len() <= 1024 => {
            let v: serde_json::Value = serde_json::from_slice(&b[1..]).ok()?;
            let id = v.get("id")?.as_str()?;
            let name: String = v.get("name")?.as_str()?.chars().take(64).collect();
            (id.len() == 32 && id.bytes().all(|c| c.is_ascii_hexdigit())).then(|| Msg::Rename { id: id.to_ascii_lowercase(), name })
        }
        13 if b.len() <= 1024 => {
            let v: serde_json::Value = serde_json::from_slice(&b[1..]).ok()?;
            let id = v.get("id")?.as_str()?;
            (id.len() == 32 && id.bytes().all(|c| c.is_ascii_hexdigit())).then(|| Msg::Remove { id: id.to_ascii_lowercase() })
        }
        11 if b.len() - 1 <= PICTURE_MAX && b[1..].starts_with(b"\x89PNG") => Some(Msg::Pin { png: b[1..].to_vec() }),
        2 => Some(Msg::Ping),
        3 => Some(Msg::Clip { text: copied_text(&b[1..])? }),
        4 if b.len() - 1 <= PICTURE_MAX && b[1..].starts_with(b"\x89PNG") => Some(Msg::Picture { png: b[1..].to_vec() }),
        _ => None,
    }
}

// Replacing invalid bytes changes the copy and can triple its size. Windows
// would also stop at an embedded zero while the history showed the rest.
fn copied_text(bytes: &[u8]) -> Option<String> {
    if bytes.len() > CLIP_MAX || bytes.contains(&0) { return None; }
    Some(std::str::from_utf8(bytes).ok()?.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seeded_shared_text_arrives_whole_or_is_refused() {
        for v in crate::samples(0x349a_2814).take(3000) {
            let text = format!("Ž 🌍\n{}{}", "文".repeat(v as usize % 24), v);
            let from = "Computer".to_string();
            let m = match v % 3 {
                0 => Msg::Clip { text },
                1 => Msg::Past { at: 7, from, text },
                _ => Msg::PinnedText { at: 7, pin_at: 9, from, text },
            };
            let mut bytes = encode(&m);
            assert_eq!(encode(&decode(&bytes).unwrap()), bytes);
            let n = bytes.len() - 2;
            bytes[n] = if v & 8 == 0 { 0 } else { 0xff };
            assert!(decode(&bytes).is_none(), "case {v}");
        }
        let mut damaged = past(6, 2, "A", b"hello");
        damaged[11] = 0xff;
        assert!(decode(&damaged).is_none());
    }

    #[test]
    fn frames_open_only_with_the_right_key_and_in_order() {
        let k: [u8; 32] = random();
        let (mut a, mut b) = (Sealer::new(&k), Sealer::new(&k));
        let one = a.seal(b"one");
        let two = a.seal(b"two");
        assert!(b.open(&two).is_none(), "out of order");
        let mut c = Sealer::new(&k);
        assert_eq!(c.open(&one).unwrap(), b"one");
        assert_eq!(c.open(&two).unwrap(), b"two");
        let mut wrong = Sealer::new(&random());
        assert!(wrong.open(&one).is_none(), "wrong key");
    }

    #[test]
    fn only_members_recognise_an_announcement() {
        let g = Group { id: random(), key: random() };
        let other = Group { id: random(), key: random() };
        let id: Id = random();
        let a = announce(&id, 47913, true, Some(&g));
        let seen = read_announce(&a, Some(&g)).unwrap();
        assert!(seen.member && seen.pairing && seen.port == 47913 && seen.id == id);
        assert!(!read_announce(&a, Some(&other)).unwrap().member);
        assert!(!read_announce(&a, None).unwrap().member);
        assert!(read_announce(&a[..10], Some(&g)).is_none());
        // (a changed port or "Add device" mark is no longer the member's word)
        let mut b = a.clone();
        b[22] ^= 1;
        assert!(!read_announce(&b, Some(&g)).unwrap().member);
        let mut c = a.clone();
        c[23] ^= 1;
        assert!(!read_announce(&c, Some(&g)).unwrap().member);
    }

    #[test]
    fn a_picture_to_pin_and_the_word_that_it_is_shown_go_through() {
        let png = [b"\x89PNG\r\n\x1a\n".as_slice(), &[7u8; 40]].concat();
        match decode(&encode(&Msg::Pin { png: png.clone() })) {
            Some(Msg::Pin { png: got }) => assert_eq!(got, png),
            _ => panic!("the picture to pin did not come through"),
        }
        // (what is not a PNG is not taken for one)
        assert!(decode(&[11u8, 1, 2, 3]).is_none());
        assert!(decode(&[11u8]).is_none());
        match decode(&encode(&Msg::Hello { name: "PC".into(), version: "2.0.0".into(), pictures: true, pin: true })) {
            Some(Msg::Hello { name, pictures, pin, .. }) => assert!(name == "PC" && pictures && pin),
            _ => panic!("no Hello"),
        }
        // (a Hello of a Skyshot that does not know pinning says nothing of it: not shown there)
        let old = [&[1u8][..], br#"{"name":"Old","version":"1.11.0","pictures":true}"#].concat();
        match decode(&old) {
            Some(Msg::Hello { pictures, pin, .. }) => assert!(pictures && !pin),
            _ => panic!("no Hello"),
        }
    }

    #[test]
    fn a_full_history_is_read_whole_with_how_many_it_keeps() {
        // (the largest a history can be, with numbers longer than any real time)
        let big = u64::from(u32::MAX) * 4;
        let items: Vec<(bool, String, u64, bool, u64)> = (0..HAVE_ITEMS).map(|i| (i % 2 == 0, format!("{:024x}", u64::MAX - i as u64), big + i as u64, i < crate::history::MAX_PINNED, big)).collect();
        let unpinned: Vec<(bool, String, u64)> = (0..100u64).map(|i| (i % 2 == 0, format!("{i:024x}"), big)).collect();
        let b = encode(&Msg::Have { text: true, pictures: true, since: big, pins: true, keeps: 1000, items: items.clone(), unpinned: unpinned.clone() });
        assert!(b.len() <= HAVE_MAX, "{} bytes", b.len());
        match decode(&b) {
            Some(Msg::Have { keeps, since, items: got, unpinned: gone, .. }) => {
                assert_eq!((keeps, since), (1000, big));
                assert!(got == items, "{} of {} entries read", got.len(), items.len());
                assert!(gone == unpinned);
            }
            _ => panic!("the Have was not read"),
        }
        // (a Skyshot before 2.4 says nothing of how many it keeps; nor is a number past any
        // history's limit taken)
        for json in [r#"{"text":true,"items":[],"unpinned":[]}"#, r#"{"text":true,"keeps":99999,"items":[]}"#] {
            match decode(&[&[5u8][..], json.as_bytes()].concat()) {
                Some(Msg::Have { keeps, .. }) => assert_eq!(keeps, 0),
                _ => panic!("the Have was not read"),
            }
        }
    }

    #[test]
    fn hex_round_trip() {
        let b: [u8; 16] = random();
        assert_eq!(unhex::<16>(&hex(&b)), Some(b));
        assert_eq!(unhex::<16>("zz"), None);
        // (32 bytes, but a two-byte letter where a digit should be: refused, no panic)
        assert_eq!(unhex::<2>("aé12"), None);
        assert_eq!(unhex::<2>("abçd"), None);
    }
}
