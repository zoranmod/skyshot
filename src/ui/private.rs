//! Finding private details in the words read from a selection, to hide them ("Hide private
//! details" on the toolbar): e-mail addresses, phone numbers, payment card numbers (only those
//! that pass the Luhn check, so that not every long number is taken for one) and bank
//! account numbers in the IBAN form (only those whose check digits are right). It works on
//! the words each system's text recognition found, line by line, and gives back the boxes of
//! the words that hold such a detail; the overlay lays a blur over each.

use crate::ui::words::Word;

/// Whether this system has the button yet (its text reading is wired to it).
pub const FINDS: bool = cfg!(windows);

/// What kind of detail a box hides.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind {
    Email,
    Phone,
    Card,
    Iban,
}

/// A detail found: its kind and the box over its words, (l, t, r, b) in the words' pixels.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Found {
    pub kind: Kind,
    pub rect: (f32, f32, f32, f32),
}

/// Every private detail in the words.
pub fn find(words: &[Word]) -> Vec<Found> {
    let mut out = Vec::new();
    for line in lines(words) {
        // The line as text, with where each word's characters lie in it.
        let mut text: Vec<char> = Vec::new();
        let mut spans: Vec<(usize, usize)> = Vec::new();
        for (k, w) in line.iter().enumerate() {
            if k > 0 {
                text.push(' ');
            }
            let a = text.len();
            text.extend(w.text.chars());
            spans.push((a, text.len()));
        }
        let mut taken = vec![false; text.len()];
        let mut hit = |a: usize, b: usize, kind: Kind, taken: &mut Vec<bool>| {
            if (a..b).any(|i| taken[i]) {
                return;
            }
            (a..b).for_each(|i| taken[i] = true);
            let ws: Vec<&Word> = line.iter().zip(&spans).filter(|(_, (sa, sb))| *sa < b && *sb > a).map(|(w, _)| *w).collect();
            if ws.is_empty() {
                return;
            }
            let l = ws.iter().map(|w| w.x).fold(f32::MAX, f32::min);
            let t = ws.iter().map(|w| w.y).fold(f32::MAX, f32::min);
            let r = ws.iter().map(|w| w.x + w.w).fold(f32::MIN, f32::max);
            let bo = ws.iter().map(|w| w.y + w.h).fold(f32::MIN, f32::max);
            out.push(Found { kind, rect: (l, t, r, bo) });
        };
        for (a, b) in emails(&text) {
            hit(a, b, Kind::Email, &mut taken);
        }
        for (a, b) in ibans(&text) {
            hit(a, b, Kind::Iban, &mut taken);
        }
        for (a, b, digits) in number_runs(&text) {
            if (13..=19).contains(&digits.len()) && luhn(&digits) {
                hit(a, b, Kind::Card, &mut taken);
            } else if phone(&text[a..b], &digits) {
                hit(a, b, Kind::Phone, &mut taken);
            }
        }
    }
    out
}

/// The words put into lines by where they stand, each line left to right.
fn lines(words: &[Word]) -> Vec<Vec<&Word>> {
    let mut ws: Vec<&Word> = words.iter().filter(|w| !w.text.trim().is_empty() && w.w > 0.0 && w.h > 0.0).collect();
    ws.sort_by(|a, b| (a.y + a.h / 2.0).total_cmp(&(b.y + b.h / 2.0)));
    let mut rows: Vec<(f32, f32, Vec<&Word>)> = Vec::new();
    for w in ws {
        let mid = w.y + w.h / 2.0;
        match rows.last_mut() {
            Some((m, h, row)) if (mid - *m).abs() < h.min(w.h) * 0.6 => row.push(w),
            _ => rows.push((mid, w.h, vec![w])),
        }
    }
    rows.into_iter()
        .map(|(_, _, mut row)| {
            row.sort_by(|a, b| a.x.total_cmp(&b.x));
            row
        })
        .collect()
}

/// Where e-mail addresses are in the text, as (start, end) in characters.
fn emails(t: &[char]) -> Vec<(usize, usize)> {
    let local = |c: char| c.is_ascii_alphanumeric() || "._%+-".contains(c);
    let domain = |c: char| c.is_ascii_alphanumeric() || ".-".contains(c);
    let mut out = Vec::new();
    for (i, c) in t.iter().enumerate() {
        if *c != '@' {
            continue;
        }
        let mut a = i;
        while a > 0 && local(t[a - 1]) {
            a -= 1;
        }
        let mut b = i + 1;
        while b < t.len() && domain(t[b]) {
            b += 1;
        }
        // (a full stop that ends the sentence is not part of it)
        while b > i + 1 && t[b - 1] == '.' {
            b -= 1;
        }
        let dom: String = t[i + 1..b].iter().collect();
        let tld_ok = dom.rsplit('.').next().map(|s| s.len() >= 2 && s.chars().all(|c| c.is_ascii_alphabetic())).unwrap_or(false);
        if a < i && dom.contains('.') && tld_ok && !dom.starts_with('.') {
            out.push((a, b));
        }
    }
    out
}

/// Runs of digits joined by the separators numbers are written with (a space, a dash, a dot,
/// a slash, brackets), with a leading + or ( kept: (start, end, the digits alone).
fn number_runs(t: &[char]) -> Vec<(usize, usize, String)> {
    let sep = |c: char| " -./()".contains(c);
    let mut out = Vec::new();
    let mut i = 0;
    while i < t.len() {
        if !(t[i].is_ascii_digit() || ((t[i] == '+' || t[i] == '(') && i + 1 < t.len() && t[i + 1].is_ascii_digit())) {
            i += 1;
            continue;
        }
        // (a number that is the end of a word, as "A1234", is not one)
        if i > 0 && t[i - 1].is_alphanumeric() {
            while i < t.len() && t[i].is_alphanumeric() {
                i += 1;
            }
            continue;
        }
        let a = i;
        let mut digits = String::new();
        let mut end = i;
        let mut j = i;
        while j < t.len() {
            let c = t[j];
            if c.is_ascii_digit() {
                digits.push(c);
                end = j + 1;
            } else if (c == '+' && j == a) || sep(c) {
                // (two separators in a row end it, but for a bracket after a space)
            } else {
                break;
            }
            if j > a && sep(c) && sep(t[j - 1]) && !(c == '(' || t[j - 1] == ')') {
                break;
            }
            j += 1;
        }
        // (a number glued to letters after it is part of a word)
        if end < t.len() && t[end].is_alphabetic() {
            i = end + 1;
            continue;
        }
        if !digits.is_empty() {
            out.push((a, end, digits));
        }
        i = end.max(a + 1);
    }
    out
}

/// Whether the digits pass the Luhn check, as every payment card number does.
fn luhn(digits: &str) -> bool {
    let mut sum = 0;
    for (i, c) in digits.chars().rev().enumerate() {
        let mut d = c.to_digit(10).unwrap_or(0);
        if i % 2 == 1 {
            d *= 2;
            if d > 9 {
                d -= 9;
            }
        }
        sum += d;
    }
    !digits.is_empty() && sum % 10 == 0
}

/// Whether a run of digits reads as a phone number: 8 to 15 digits, written the way phone
/// numbers are (beginning with +, 00, a 0 or a bracket), and not a date or a time.
fn phone(run: &[char], digits: &str) -> bool {
    if !(8..=15).contains(&digits.len()) {
        return false;
    }
    let first = run.first().copied().unwrap_or(' ');
    let starts = first == '+' || first == '(' || digits.starts_with('0');
    // (a date as 12.03.2026 or 2026-03-12: dots or dashes between groups of 2 and 4)
    let dots = run.iter().filter(|c| **c == '.').count();
    starts && dots < 2
}

/// Where bank account numbers in the IBAN form are: two letters, two check digits, then 11 to
/// 30 letters and digits, written whole or in groups of four; only those whose check digits
/// are right (ISO 13616: the number turned round, read as digits, leaves 1 divided by 97).
fn ibans(t: &[char]) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let mut i = 0;
    while i + 4 <= t.len() {
        let starts = t[i].is_ascii_uppercase() && t[i + 1].is_ascii_uppercase() && t[i + 2].is_ascii_digit() && t[i + 3].is_ascii_digit() && (i == 0 || !t[i - 1].is_alphanumeric());
        if !starts {
            i += 1;
            continue;
        }
        // (read on group by group; wherever a group ends, what was read so far may be the
        // whole number: the longest one with the right check digits counts, so that a word
        // after it, as "here", is not taken into it)
        let mut code: Vec<char> = Vec::new();
        let mut j = i;
        let mut best = None;
        while j < t.len() && code.len() < 34 {
            let c = t[j];
            if c.is_ascii_alphanumeric() {
                code.push(c.to_ascii_uppercase());
                let ends = j + 1 == t.len() || !t[j + 1].is_ascii_alphanumeric();
                if ends && (15..=34).contains(&code.len()) && iban_ok(&code) {
                    best = Some(j + 1);
                }
            } else if !(c == ' ' && j + 1 < t.len() && t[j + 1].is_ascii_alphanumeric() && code.len() % 4 == 0) {
                break;
            }
            j += 1;
        }
        match best {
            Some(end) => {
                out.push((i, end));
                i = end;
            }
            None => i += 1,
        }
    }
    out
}

fn iban_ok(code: &[char]) -> bool {
    let moved: Vec<char> = code[4..].iter().chain(&code[..4]).copied().collect();
    let mut rest: u32 = 0;
    for c in moved {
        let v = match c {
            '0'..='9' => c as u32 - '0' as u32,
            'A'..='Z' => c as u32 - 'A' as u32 + 10,
            _ => return false,
        };
        rest = if v >= 10 { (rest * 100 + v) % 97 } else { (rest * 10 + v) % 97 };
    }
    rest == 1
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A line of words, each 10 pixels a character and a space apart.
    fn line(y: f32, text: &str) -> Vec<Word> {
        let mut x = 10.0;
        text.split(' ')
            .map(|t| {
                let w = Word { x, y, w: t.chars().count() as f32 * 10.0, h: 16.0, text: t.to_string() };
                x += w.w + 10.0;
                w
            })
            .collect()
    }

    fn kinds(text: &str) -> Vec<Kind> {
        find(&line(0.0, text)).into_iter().map(|f| f.kind).collect()
    }

    #[test]
    fn an_email_address_is_found_and_ordinary_at_signs_are_not() {
        assert_eq!(kinds("Write to ana.horvat+news@primjer.ba today."), vec![Kind::Email]);
        assert_eq!(kinds("contact: info@company.co.uk."), vec![Kind::Email]);
        assert!(kinds("meet @ noon").is_empty());
        assert!(kinds("price @2.50 each").is_empty());
        assert!(kinds("user@localhost").is_empty());
    }

    #[test]
    fn phone_numbers_are_found_in_the_ways_they_are_written() {
        for t in ["Call +387 61 123 456 now", "tel 061/123-456", "(061) 123 4567", "+1-202-555-0143", "00387 33 123 456"] {
            assert_eq!(kinds(t), vec![Kind::Phone], "{t}");
        }
        // (dates, times, years, short numbers and plain amounts are not phone numbers)
        for t in ["on 12.03.2026", "at 14:30", "in 2026", "room 4012", "total 1250000", "id A12345678"] {
            assert!(kinds(t).is_empty(), "{t}");
        }
    }

    #[test]
    fn a_card_number_must_pass_the_luhn_check() {
        assert_eq!(kinds("card 4111 1111 1111 1111 exp"), vec![Kind::Card]);
        assert_eq!(kinds("5555-5555-5555-4444"), vec![Kind::Card]);
        // (one digit off: not a card, and too long for a phone)
        assert!(kinds("4111 1111 1111 1112 x").is_empty());
    }

    #[test]
    fn an_iban_must_have_the_right_check_digits() {
        assert_eq!(kinds("IBAN BA39 1290 0794 0102 8494 here"), vec![Kind::Iban]);
        assert_eq!(kinds("DE89370400440532013000"), vec![Kind::Iban]);
        assert_eq!(kinds("GB82 WEST 1234 5698 7654 32"), vec![Kind::Iban]);
        // (a wrong check digit)
        assert!(kinds("DE88370400440532013000").is_empty());
    }

    #[test]
    fn the_box_covers_exactly_the_words_of_the_detail() {
        let words = line(40.0, "Call +387 61 123 456 now");
        let found = find(&words);
        assert_eq!(found.len(), 1);
        let (l, t, r, b) = found[0].rect;
        // (from "+387" to "456", not "Call" or "now")
        assert_eq!(l, words[1].x);
        assert_eq!(r, words[4].x + words[4].w);
        assert_eq!((t, b), (40.0, 56.0));
    }

    #[test]
    fn several_lines_and_several_details_are_all_found() {
        let mut words = line(0.0, "Ana Horvat ana@primjer.ba");
        words.extend(line(30.0, "Mobile: +387 62 555 010"));
        words.extend(line(60.0, "Nothing here, 3 apples."));
        let found = find(&words);
        assert_eq!(found.iter().map(|f| f.kind).collect::<Vec<_>>(), vec![Kind::Email, Kind::Phone]);
        assert!(found[0].rect.1 < 20.0 && found[1].rect.1 >= 30.0);
        assert!(find(&[]).is_empty());
    }
}
