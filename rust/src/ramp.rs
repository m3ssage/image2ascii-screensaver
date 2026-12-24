//! Measured luminance ramp using JetBrainsMono Nerd Font ink coverage.

pub const DEFAULT_RAMP: &str =
    " .'`^\",:;Il!i><~+_-?][}{1)(|\\/tfjrxnuvczXYUJCLQ0OZmwqpdbkhao*#MW&8%B@$";

fn measured_coverage(ch: char) -> Option<f64> {
    Some(match ch {
        ' ' => 0.0,
        '.' => 0.0242,
        '\'' => 0.0355,
        '`' => 0.016,
        '^' => 0.0739,
        '"' => 0.0711,
        ',' => 0.0378,
        ':' => 0.0499,
        ';' => 0.0634,
        'I' => 0.1463,
        'l' => 0.123,
        '!' => 0.079,
        'i' => 0.135,
        '>' => 0.0913,
        '<' => 0.0912,
        '~' => 0.0644,
        '+' => 0.0921,
        '_' => 0.0482,
        '-' => 0.0322,
        '?' => 0.1096,
        ']' => 0.1379,
        '[' => 0.1379,
        '}' => 0.1437,
        '{' => 0.1408,
        '1' => 0.148,
        ')' => 0.1246,
        '(' => 0.1247,
        '|' => 0.1053,
        '\\' => 0.1115,
        '/' => 0.1115,
        't' => 0.1386,
        'f' => 0.1413,
        'j' => 0.1452,
        'r' => 0.1087,
        'x' => 0.1352,
        'n' => 0.1448,
        'u' => 0.1373,
        'v' => 0.1255,
        'c' => 0.1306,
        'z' => 0.1353,
        'X' => 0.1728,
        'Y' => 0.1345,
        'U' => 0.18,
        'J' => 0.1222,
        'C' => 0.1551,
        'L' => 0.1185,
        'Q' => 0.2196,
        '0' => 0.2035,
        'O' => 0.1908,
        'Z' => 0.1563,
        'm' => 0.1856,
        'w' => 0.1809,
        'q' => 0.183,
        'p' => 0.1826,
        'd' => 0.1833,
        'b' => 0.1826,
        'k' => 0.1672,
        'h' => 0.1659,
        'a' => 0.1709,
        'o' => 0.1493,
        '*' => 0.1224,
        '#' => 0.2029,
        'M' => 0.2254,
        'W' => 0.2552,
        '&' => 0.2146,
        '8' => 0.2091,
        '%' => 0.2178,
        'B' => 0.2235,
        '@' => 0.2677,
        '$' => 0.2314,
        '\u{2588}' => 1.0,
        '\u{2591}' => 0.25,
        '\u{2592}' => 0.5,
        '\u{2593}' => 0.75,
        _ => return None,
    })
}

pub struct Ramp {
    pub glyphs: Vec<char>,
    pub targets: Vec<f64>,
}

pub fn build_ramp(chars: Option<&str>, measured: bool) -> Ramp {
    let source = chars.filter(|s| s.chars().count() >= 2).unwrap_or(DEFAULT_RAMP);
    let mut unique: Vec<char> = Vec::new();
    for ch in source.chars() {
        if !unique.contains(&ch) {
            unique.push(ch);
        }
    }
    if unique.len() < 2 {
        unique = vec![' ', '@'];
    }

    let n = unique.len();
    let mut pairs: Vec<(char, f64)> = unique
        .into_iter()
        .enumerate()
        .map(|(i, ch)| {
            let cov = measured_coverage(ch).unwrap_or_else(|| i as f64 / (n - 1) as f64);
            (ch, cov)
        })
        .collect();

    if measured {
        pairs.sort_by(|a, b| a.1.total_cmp(&b.1));
    }

    let top = pairs
        .iter()
        .map(|(_, c)| *c)
        .fold(0.0_f64, f64::max)
        .max(1e-6);

    let mut targets = Vec::with_capacity(pairs.len());
    targets.push(0.0);
    for (_, cov) in pairs.iter().skip(1) {
        let norm = (cov / top).max(0.0);
        let floor = targets[targets.len() - 1] + 1e-4;
        targets.push(norm.max(floor));
    }
    let scale = *targets.last().unwrap_or(&1.0);
    if scale > 0.0 {
        for t in &mut targets {
            *t /= scale;
        }
    }

    Ramp {
        glyphs: pairs.into_iter().map(|(c, _)| c).collect(),
        targets,
    }
}
