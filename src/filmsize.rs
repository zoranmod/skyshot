//! MP4 recording quality on both systems. A GIF uses its own palette.

pub const QUALITIES: [(&str, f64); 3] = [("High", 1.0), ("Medium", 0.6), ("Small", 0.45)];
/// The one Skyshot starts with, and takes for a number it does not know: all of the bits.
pub const HIGH: u8 = 0;

/// The least a film is given for a second, whatever its size and its quality.
pub const LEAST: f64 = 1_500_000.0;

/// What the sound of a film is given for a second (AAC), on both systems.
pub const SOUND_BITS: u32 = 192_000;

/// A choice that is one of `QUALITIES`, whatever a settings file says.
pub fn settled(quality: u8) -> u8 {
    if (quality as usize) < QUALITIES.len() { quality } else { HIGH }
}

/// Keep the old target at High. Apply the share after the upper limit so a large
/// screen benefits too. Small areas already at the minimum keep their legibility.
pub fn bits(w: i32, h: i32, quality: u8) -> u32 {
    const MOST: f64 = 40_000_000.0;
    const BITS_PER_PIXEL: f64 = 0.18;
    let high = (w as f64 * h as f64 * FPS as f64 * BITS_PER_PIXEL).min(MOST);
    (high * QUALITIES[settled(quality) as usize].1).max(LEAST) as u32
}

pub const FPS: u32 = 30;

/// How many bytes make a kilobyte in the system's own windows: a file has the size here that
/// Explorer or Finder gives it.
const KILO: f64 = if cfg!(target_os = "macos") { 1000.0 } else { 1024.0 };

/// An estimate at the target rate. The encoder can use fewer or more bits.
pub fn a_minute(bits: u32) -> String {
    let mb = bits as f64 * 60.0 / 8.0 / (KILO * KILO);
    let rounded = if mb >= 100.0 { (mb / 5.0).round() * 5.0 } else { mb };
    format!("{rounded:.0} MB")
}

#[test]
fn seeded_minute_targets_use_one_sound_track_and_the_local_file_units() {
    for v in crate::samples(0x1327_8941).take(6000) {
        let (w, h) = (1 + (v & 8191) as i32, 1 + ((v >> 14) & 4095) as i32);
        let q = (v % 3) as u8;
        let high = (w as i64 * h as i64 * 54).min(400_000_000);
        let expected = (high * [100, 60, 45][q as usize] / 1000).max(1_500_000);
        assert!(bits(w, h, q).abs_diff(expected as u32) <= 1);
        let rate = bits(w, h, q) + if v & 32 == 0 { 0 } else { SOUND_BITS };
        let mb = a_minute(rate).strip_suffix(" MB").unwrap().parse::<f64>().unwrap();
        let exact = rate as f64 * 7.5 / if cfg!(windows) { 1_048_576. } else { 1_000_000. };
        assert!((mb - exact).abs() <= if exact < 100. { 0.5 } else { 2.5 });
    }
}

#[test]
fn high_keeps_the_old_target_and_small_areas_keep_the_floor() {
    for (w, h) in [(32, 32), (320, 240), (1280, 720), (1920, 1080), (2560, 1440), (2160, 3840), (5120, 2880)] {
        let high = ((w as f64 * h as f64 * 30.0 * 0.18) as u32).clamp(1_500_000, 40_000_000);
        assert_eq!(bits(w, h, HIGH), high);
        assert_eq!(bits(w, h, 255), high);
        for i in 1..=2 {
            let less = bits(w, h, i);
            assert!(less >= 1_500_000 && (less == 1_500_000 || less < bits(w, h, i - 1)));
        }
    }
    assert_eq!([0, 1, 2].map(|q| bits(1920, 1080, q)), [11_197_440, 6_718_464, 5_038_848]);
    assert_eq!([0, 1, 2].map(|q| bits(3840, 2160, q)), [40_000_000, 24_000_000, 18_000_000]);
}
