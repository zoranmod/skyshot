//! Finding private details in the words read from a selection, to hide them ("Hide private
//! details" on the toolbar): e-mail addresses, phone numbers, payment card numbers (only those
//! that pass the Luhn check, so that not every long number is taken for one) and bank
//! account numbers in the IBAN form (only those whose check digits are right). It works on
//! the words each system's text recognition found, line by line, and gives back the boxes of
//! the words that hold such a detail; the overlay lays a blur over each.

use crate::ui::words::Word;

/// Whether this system has the button yet (its text reading is wired to it).
pub const FINDS: bool = true;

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
    let mut out: Vec<Found> = Vec::new();
    for line in lines(words) {
        // The line as text, with where each word's characters lie in it.
        let mut text: Vec<char> = Vec::new();
        let mut spans: Vec<(usize, usize)> = Vec::new();
        // (the spaces that stand for a wide gap, as between the columns of a table)
        let mut wide: Vec<usize> = Vec::new();
        for (k, w) in line.iter().enumerate() {
            if k > 0 {
                let before = line[k - 1];
                if w.x - (before.x + before.w) > w.h.min(before.h) * WIDE_GAP {
                    wide.push(text.len());
                }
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
            // (two numbers in one word, as "061123456/062987653", are under one box)
            if out.iter().all(|f| f.rect != (l, t, r, bo)) {
                out.push(Found { kind, rect: (l, t, r, bo) });
            }
        };
        for (a, b) in emails(&text) {
            hit(a, b, Kind::Email, &mut taken);
        }
        for (a, b) in ibans(&text) {
            hit(a, b, Kind::Iban, &mut taken);
        }
        // (what is hidden already ends a number beside it)
        let left: Vec<char> = text.iter().zip(&taken).map(|(c, t)| if *t { '\0' } else { *c }).collect();
        for run in number_runs(&left) {
            for (a, b, kind) in numbers(&left, &run, &wide) {
                hit(a, b, kind, &mut taken);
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

/// A group of digits of a run ("061" in "061 123 456"): where it is, a + or ( before it with
/// it, and its digits. `glued`: letters follow it ("2nd"), so it is no number of its own.
struct Group {
    a: usize,
    b: usize,
    digits: String,
    glued: bool,
}

/// Runs of digits joined by the separators numbers are written with (a space, a dash, a dot,
/// a slash, brackets), with a leading + or ( kept, as the groups they are written in. A run
/// may be several numbers side by side: `numbers` looks for them in it.
fn number_runs(t: &[char]) -> Vec<Vec<Group>> {
    let sep = |c: char| " -./()".contains(c);
    let mut out = Vec::new();
    let mut i = 0;
    while i < t.len() {
        if !(t[i].is_ascii_digit() || ((t[i] == '+' || t[i] == '(') && i + 1 < t.len() && t[i + 1].is_ascii_digit())) {
            i += 1;
            continue;
        }
        // (a number that is the end of a word, as "A1234", is not one; a bracket or a + after
        // a letter begins one, as in "tel(061)")
        if i > 0 && t[i].is_ascii_digit() && t[i - 1].is_alphanumeric() {
            while i < t.len() && t[i].is_alphanumeric() {
                i += 1;
            }
            continue;
        }
        let a = i;
        let mut run: Vec<Group> = Vec::new();
        let mut j = i;
        while j < t.len() {
            let c = t[j];
            if c.is_ascii_digit() {
                match run.last_mut().filter(|g| g.b == j) {
                    Some(g) => {
                        g.digits.push(c);
                        g.b = j + 1;
                    }
                    None => run.push(Group { a: if j > a && "+(".contains(t[j - 1]) { j - 1 } else { j }, b: j + 1, digits: c.to_string(), glued: false }),
                }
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
        let end = run.last().map(|g| g.b).unwrap_or(a);
        i = end.max(a + 1);
        // (a number glued to letters after it is part of a word)
        if let Some(g) = run.last_mut().filter(|_| end < t.len() && t[end].is_alphabetic()) {
            g.glued = true;
            i = end + 1;
        }
        out.push(run);
    }
    out
}

/// A gap this many times as wide as the words are high is between two columns, not between
/// the groups of one number (a space is about a third of that height).
const WIDE_GAP: f32 = 1.5;
/// How many digits a payment card's number has, and a phone number.
const CARD_DIGITS: std::ops::RangeInclusive<usize> = 13..=19;
const PHONE_DIGITS: std::ops::RangeInclusive<usize> = 8..=15;

/// The card and phone numbers in a run, as (start, end, kind) in characters. The run is judged
/// as a whole and at the borders of its groups, since a date, an amount or another number may
/// stand beside one. Whatever may be one counts, and those that share digits are one: hiding a
/// little too much is the safer mistake.
fn numbers(t: &[char], run: &[Group], wide: &[usize]) -> Vec<(usize, usize, Kind)> {
    let n = run.len();
    let dated = dates(t, run);
    // (whether a column ends before group k)
    let apart = |k: usize| wide.iter().any(|w| (run[k - 1].b..run[k].a).contains(w));
    // (the numbers found, by their first and last group)
    let mut found: Vec<(usize, usize, Kind)> = Vec::new();
    for i in 0..n {
        let mut digits = String::new();
        for j in i..n {
            digits.push_str(&run[j].digits);
            if digits.len() > *CARD_DIGITS.end() {
                break;
            }
            let whole = i == 0 && j + 1 == n;
            let one = whole || (!begins_phone(t, run, i) && (i..=j).all(|k| dated[k].is_none()) && ((i + 1..=j).all(|k| !apart(k)) || card_groups(&run[i..=j])));
            if CARD_DIGITS.contains(&digits.len()) && one && !(i == j && run[j].glued) && luhn(&digits) {
                found.push((i, j, Kind::Card));
            }
        }
    }
    // Where a phone number that begins at each group ends; from the last group on, since one
    // ends before the next.
    let mut ends: Vec<Option<usize>> = vec![None; n];
    for i in (0..n).rev() {
        if dated[i].is_some() || run[i].glued || !begins_phone(t, run, i) {
            continue;
        }
        let (mut len, mut sure) = (0, 0);
        for j in i..n {
            let enough = PHONE_DIGITS.contains(&sure);
            if dated[j].is_some() || (enough && (apart(j) || ends[j].is_some())) {
                break;
            }
            len += run[j].digits.len();
            if len > *PHONE_DIGITS.end() {
                break;
            }
            if !run[j].glued {
                sure = len;
            }
            if PHONE_DIGITS.contains(&sure) {
                ends[i] = Some(j);
            }
        }
    }
    found.extend(ends.iter().enumerate().filter_map(|(i, e)| e.map(|j| (i, j, Kind::Phone))));
    // (the whole run, gaps and dashed dates in it or not)
    let len: usize = run.iter().map(|g| g.digits.len()).sum();
    let sure: usize = run.iter().filter(|g| !g.glued).map(|g| g.digits.len()).sum();
    if n > 0 && begins_phone(t, run, 0) && len <= *PHONE_DIGITS.end() && PHONE_DIGITS.contains(&sure) && !dated.contains(&Some('.')) {
        found.push((0, n - 1, Kind::Phone));
    }
    // (those that share a group are one; a card, when one of them is)
    found.sort_by_key(|(i, _, _)| *i);
    let mut out: Vec<(usize, usize, Kind)> = Vec::new();
    for (i, j, kind) in found {
        match out.last_mut() {
            Some((_, last, k)) if i <= *last => {
                *last = j.max(*last);
                if kind == Kind::Card {
                    *k = kind;
                }
            }
            _ => out.push((i, j, kind)),
        }
    }
    out.into_iter().map(|(i, j, kind)| (run[i].a, run[j].b, kind)).collect()
}

/// Which groups of a run are a date (12.03.2026, 2026-03-12, 12.03.26), and what joins it.
fn dates(t: &[char], run: &[Group]) -> Vec<Option<char>> {
    let mut out = vec![None; run.len()];
    // (the one separator between group k and the next)
    let join = |k: usize| match &t[run[k].b..run.get(k + 1)?.a] {
        [c @ ('.' | '-' | '/')] => Some(*c),
        _ => None,
    };
    let num = |k: usize| run[k].digits.parse::<u32>().unwrap_or(0);
    let day = |a: u32, b: u32| (1..=31).contains(&a) && (1..=31).contains(&b) && a.min(b) <= 12;
    for k in 0..run.len().saturating_sub(2) {
        let Some(c) = join(k).filter(|c| join(k + 1) == Some(*c) && t[run[k].a].is_ascii_digit()) else { continue };
        // (a part of a longer row of groups is none, but a time may follow the day)
        let before = k > 0 && join(k - 1) == Some(c);
        let after = join(k + 2) == Some(c);
        let year = |i: usize| (1900..=2099).contains(&num(i));
        let is = match [run[k].digits.len(), run[k + 1].digits.len(), run[k + 2].digits.len()] {
            [4, 1..=2, 1..=2] => year(k) && day(num(k + 1), num(k + 2)),
            [1..=2, 1..=2, 4] => !after && year(k + 2) && day(num(k), num(k + 1)),
            [1..=2, 1..=2, 2] => !after && c == '.' && day(num(k), num(k + 1)),
            _ => false,
        };
        if is && !before {
            out[k..k + 3].fill(Some(c));
        }
    }
    out
}

/// Whether groups are written as a card's are: in fours (the last one may be shorter), or as
/// 4-6-5 and 4-6-4.
fn card_groups(run: &[Group]) -> bool {
    let sizes: Vec<usize> = run.iter().map(|g| g.digits.len()).collect();
    match sizes[..] {
        [4, 6, 4..=5] => true,
        [ref fours @ .., last] => fours.iter().all(|n| *n == 4) && last <= 4,
        [] => false,
    }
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

/// Whether group `i` of a run begins as phone numbers do: with +, a bracket, 00 or a 0. Within a
/// run a 0 alone does not begin one, nor what a dot joins to the group before it.
fn begins_phone(t: &[char], run: &[Group], i: usize) -> bool {
    let g = &run[i];
    let zero = g.digits.starts_with('0') && (i == 0 || (g.digits.len() > 1 && t[g.a - 1] != '.'));
    zero || !t[g.a].is_ascii_digit()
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

    /// What each detail of a line covers, as text.
    fn covered(text: &str) -> Vec<(Kind, String)> {
        let words = line(0.0, text);
        let inside = |f: &Found| words.iter().filter(|w| w.x + w.w > f.rect.0 && w.x < f.rect.2).map(|w| w.text.clone()).collect::<Vec<_>>().join(" ");
        find(&words).iter().map(|f| (f.kind, inside(f))).collect()
    }

    #[test]
    fn a_number_is_found_with_other_numbers_beside_it() {
        use Kind::*;
        let all: [(&str, &[(Kind, &str)]); 16] = [
            ("4111 1111 1111 1111 12/28", &[(Card, "4111 1111 1111 1111")]),
            ("4111 1111 1111 1111 123", &[(Card, "4111 1111 1111 1111")]),
            ("4111111111111111 12/28 123", &[(Card, "4111111111111111")]),
            ("378282246310005 05/2028", &[(Card, "378282246310005")]),
            ("061 123 456 12.03.2026", &[(Phone, "061 123 456")]),
            ("12.03.2026 061 123 456", &[(Phone, "061 123 456")]),
            ("2026-03-12 061 123 456", &[(Phone, "061 123 456")]),
            ("061 123 456 062 987 653", &[(Phone, "061 123 456"), (Phone, "062 987 653")]),
            ("061123456/062987653", &[(Phone, "061123456/062987653")]),
            ("1042 061 123 456", &[(Phone, "061 123 456")]),
            ("+1.415.555.0123", &[(Phone, "+1.415.555.0123")]),
            ("+387 61 123 456 05.11.26 1.250,00", &[(Phone, "+387 61 123 456")]),
            ("061 123 456 2nd floor", &[(Phone, "061 123 456 2nd")]),
            ("4111 1111 1111 1111 061 123 456", &[(Card, "4111 1111 1111 1111"), (Phone, "061 123 456")]),
            ("BA39 1290 0794 0102 8494 061 123 456", &[(Iban, "BA39 1290 0794 0102 8494"), (Phone, "061 123 456")]),
            // (a 0 in the middle of a number does not cut it in two)
            ("+49 30 1234 0567", &[(Phone, "+49 30 1234 0567")]),
        ];
        for (text, want) in all {
            // (where digits could be of two numbers they are one, but nothing of either stays)
            let got = covered(text);
            for (kind, words) in want {
                assert!(got.iter().any(|(k, w)| k == kind && w.contains(words)), "{text}: {got:?}");
            }
            assert!(got.len() <= want.len(), "{text}: {got:?}");
        }
        // (all the digits together pass the Luhn check by chance: one detail, nothing left of it)
        assert_eq!(covered("061 123 456 062 987 654"), vec![(Card, "061 123 456 062 987 654".to_string())]);
        // (only the number's own words)
        assert_eq!(covered("1042 061 123 456 12.03.2026"), vec![(Phone, "061 123 456".to_string())]);
        assert_eq!(covered("4111 1111 1111 1111 12/28"), vec![(Card, "4111 1111 1111 1111".to_string())]);
        // (none of these is one, nor are they together)
        for t in ["12.03.2026", "1 250,00", "03.12.2026 1.250,00", "05.11.26 1.250,00", "05.11.2026 14.30", "2026-03-05-123456", "192.168.001.001", "1200 0 1250 300", "0123456789abcdef"] {
            assert!(kinds(t).is_empty(), "{t}: {:?}", covered(t));
        }
    }

    #[test]
    fn a_bracket_after_a_letter_is_read_past() {
        // (this went round for ever at the bracket, and Skyshot with it)
        assert!(kinds("let x = f(2) + g+3;").is_empty());
        assert_eq!(kinds("tel(061) 123 456"), vec![Kind::Phone]);
    }

    #[test]
    fn a_number_ends_where_its_column_does() {
        // (a table row: an order, a phone number, an amount, each in a column of its own)
        let mut words = line(0.0, "1042 061 123 456 1250 300");
        for (k, w) in words.iter_mut().enumerate() {
            w.x += [0.0, 60.0, 60.0, 60.0, 120.0, 180.0][k];
        }
        let found = find(&words);
        assert_eq!(found.len(), 1);
        assert_eq!((found[0].kind, found[0].rect.0, found[0].rect.2), (Kind::Phone, words[1].x, words[3].x + words[3].w));
        // (a card whose groups stand far apart is still a card)
        let mut words = line(0.0, "4111 1111 1111 1111 12/28");
        for (k, w) in words.iter_mut().enumerate() {
            w.x += k as f32 * 60.0;
        }
        let found = find(&words);
        assert_eq!((found.len(), found[0].kind, found[0].rect.0, found[0].rect.2), (1, Kind::Card, words[0].x, words[3].x + words[3].w));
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
