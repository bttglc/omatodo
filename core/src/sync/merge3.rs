//! Merging two edits of the same notes, line by line, against the text both started from. Lines
//! changed on one side take that side; lines changed on both sides keep both versions, the older
//! edit's first — nothing typed is lost.

/// Merges `older` and `newer`, two edits of `base`.
pub fn merge(base: &str, older: &str, newer: &str) -> String {
    let o: Vec<&str> = base.split('\n').collect();
    let a: Vec<&str> = older.split('\n').collect();
    let b: Vec<&str> = newer.split('\n').collect();
    let (mut ha, mut hb) = (hunks(&o, &a).into_iter().peekable(), hunks(&o, &b).into_iter().peekable());
    let mut out: Vec<&str> = Vec::new();
    let mut pos = 0;
    loop {
        // The next hunk on either side (the older side first on a tie), then everything overlapping it.
        let first = match (ha.peek(), hb.peek()) {
            (None, None) => break,
            (Some(x), Some(y)) if y.start < x.start => (hb.next().unwrap(), false),
            (Some(_), _) => (ha.next().unwrap(), true),
            (None, Some(_)) => (hb.next().unwrap(), false),
        };
        let (start, mut end) = (first.0.start, first.0.end);
        let (mut from_a, mut from_b) = (Vec::new(), Vec::new());
        if first.1 { from_a.push(first.0) } else { from_b.push(first.0) }
        loop {
            let overlaps = |h: &Hunk| h.start < end || h.start == start;
            if ha.peek().is_some_and(overlaps) {
                let h = ha.next().unwrap();
                end = end.max(h.end);
                from_a.push(h);
            } else if hb.peek().is_some_and(overlaps) {
                let h = hb.next().unwrap();
                end = end.max(h.end);
                from_b.push(h);
            } else {
                break;
            }
        }
        out.extend_from_slice(&o[pos..start]);
        match (from_a.is_empty(), from_b.is_empty()) {
            (false, true) => out.extend(side(&o, &from_a, start, end)),
            (true, false) => out.extend(side(&o, &from_b, start, end)),
            _ => {
                let (older, newer) = (side(&o, &from_a, start, end), side(&o, &from_b, start, end));
                // A side that already holds the other's lines first is that merge done before
                // (the same edit applied again): it is kept as it is.
                if !newer.starts_with(&older) {
                    out.extend(older);
                }
                out.extend(newer);
            }
        }
        pos = end;
    }
    out.extend_from_slice(&o[pos..]);
    out.join("\n")
}

/// Base lines `start..end` with one side's hunks in them applied.
fn side<'a>(o: &[&'a str], hunks: &[Hunk<'a>], start: usize, end: usize) -> Vec<&'a str> {
    let mut text = Vec::new();
    let mut at = start;
    for h in hunks {
        text.extend_from_slice(&o[at..h.start]);
        text.extend_from_slice(&h.lines);
        at = h.end;
    }
    text.extend_from_slice(&o[at..end]);
    text
}

/// A change one side made to the base: lines `start..end` of the base replaced by `lines`.
struct Hunk<'a> {
    start: usize,
    end: usize,
    lines: Vec<&'a str>,
}

/// Upper bound on the LCS DP table cells (`n * m`) so huge notes cannot exhaust memory or CPU.
const MAX_DP_CELLS: usize = 4_000_000;

/// The changes from `o` to `x`, from the longest common subsequence of their lines.
fn hunks<'a>(o: &[&'a str], x: &[&'a str]) -> Vec<Hunk<'a>> {
    // Trim matching prefix and suffix lines before allocating any DP table.
    let prefix = o.iter().zip(x.iter()).take_while(|(a, b)| a == b).count();
    let o_rem = &o[prefix..];
    let x_rem = &x[prefix..];
    let suffix = o_rem.iter().rev().zip(x_rem.iter().rev()).take_while(|(a, b)| a == b).count();
    let o_mid = &o_rem[..o_rem.len() - suffix];
    let x_mid = &x_rem[..x_rem.len() - suffix];
    let (n, m) = (o_mid.len(), x_mid.len());
    if n == 0 && m == 0 {
        return Vec::new();
    }
    if n == 0 || m == 0 || n.saturating_mul(m) > MAX_DP_CELLS {
        return vec![Hunk { start: prefix, end: prefix + n, lines: x_mid.to_vec() }];
    }
    let cols = m + 1;
    let mut lcs = vec![0u32; (n + 1) * cols];
    for i in (0..n).rev() {
        let row = i * cols;
        let next = (i + 1) * cols;
        for j in (0..m).rev() {
            lcs[row + j] = if o_mid[i] == x_mid[j] {
                lcs[next + j + 1] + 1
            } else {
                lcs[next + j].max(lcs[row + j + 1])
            };
        }
    }
    let mut out = Vec::new();
    let (mut i, mut j, mut from_i, mut from_j) = (0, 0, 0, 0);
    while i < n && j < m {
        if o_mid[i] == x_mid[j] {
            if from_i < i || from_j < j {
                out.push(Hunk { start: prefix + from_i, end: prefix + i, lines: x_mid[from_j..j].to_vec() });
            }
            i += 1;
            j += 1;
            (from_i, from_j) = (i, j);
        } else if lcs[(i + 1) * cols + j] >= lcs[i * cols + j + 1] {
            i += 1;
        } else {
            j += 1;
        }
    }
    if from_i < n || from_j < m {
        out.push(Hunk { start: prefix + from_i, end: prefix + n, lines: x_mid[from_j..m].to_vec() });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn separate_edits_combine() {
        assert_eq!(merge("buy milk", "call mom\nbuy milk", "buy milk\nwater plants"), "call mom\nbuy milk\nwater plants");
        assert_eq!(merge("a\nb\nc", "a\nB\nc", "a\nb\nC"), "a\nB\nC");
        assert_eq!(merge("a\nb", "a\nb", "a\nb\nc"), "a\nb\nc", "one side unchanged takes the other");
        assert_eq!(merge("a\nb", "a", "a\nb"), "a", "a deletion stays deleted");
    }

    #[test]
    fn merge3_keeps_both_sides_of_a_conflict() {
        assert_eq!(merge("meet at 9", "meet at 10", "meet at 11"), "meet at 10\nmeet at 11");
        assert_eq!(merge("", "from the phone", "from the laptop"), "from the phone\nfrom the laptop");
        assert_eq!(merge("x", "same", "same"), "same", "the same edit on both sides is not doubled");
    }

    #[test]
    fn merging_again_changes_nothing() {
        let once = merge("base", "theirs", "mine");
        assert_eq!(once, "theirs\nmine");
        assert_eq!(merge("base", "theirs", &once), once);
    }

    #[test]
    fn trailing_newline_and_emoji_survive() {
        assert_eq!(merge("🙂\n", "🙂\nA\n", "B\n🙂\n"), "B\n🙂\nA\n");
    }

    #[test]
    fn large_divergent_notes_stay_bounded() {
        let base: String = (0..5_000).map(|i| format!("base-{i}\n")).collect();
        let a: String = (0..5_000).map(|i| format!("left-{i}\n")).collect();
        let b: String = (0..5_000).map(|i| format!("right-{i}\n")).collect();
        let merged = merge(&base, &a, &b);
        assert!(merged.contains("left-0"));
        assert!(merged.contains("right-4999"));
    }
}
