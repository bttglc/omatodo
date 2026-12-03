//! Fuzzy matching for every picker, fzf-style: the letters typed must appear in order, apart or
//! together; case and accents don't matter (a capital you type only breaks ties); matches
//! at word starts and letters that run together score higher.

struct Folded {
    original: Vec<char>,
    folded: Vec<char>,
}

impl Folded {
    fn of(text: &str) -> Self {
        let original: Vec<char> = text.chars().collect();
        let folded: Vec<char> = original.iter().map(|&c| fold_char(c)).collect();
        Self { original, folded }
    }
}

/// How an item matches the query: each word through its label (full weight; its positions are
/// lit), else its hint (half), else its hidden text such as notes (a quarter).
pub fn rank(query: &str, label: &str, hint: &str, hidden: &str) -> Option<(i32, Vec<usize>)> {
    let words: Vec<&str> = query.split_whitespace().collect();
    if words.is_empty() {
        return Some((0, Vec::new()));
    }
    let label_f = Folded::of(label);
    let mut hint_f: Option<Folded> = None;
    let mut hidden_f: Option<Folded> = None;
    let mut total: i32 = 0;
    let mut lit = Vec::new();
    for word in words {
        let typed: Vec<char> = word.chars().collect();
        if let Some((score, positions)) = find_word(&typed, &label_f.original, &label_f.folded) {
            total = total.saturating_add(score);
            lit.extend(positions);
        } else {
            let hf = hint_f.get_or_insert_with(|| Folded::of(hint));
            if let Some((score, _)) = find_word(&typed, &hf.original, &hf.folded) {
                total = total.saturating_add(score / 2);
            } else {
                let df = hidden_f.get_or_insert_with(|| Folded::of(hidden));
                let score = find_word(&typed, &df.original, &df.folded)?.0;
                total = total.saturating_add(score / 4);
            }
        }
    }
    lit.sort_unstable();
    lit.dedup();
    Some((total, lit))
}

/// How `query` matches `text`: a score (higher is better) and the character positions matched, for
/// highlighting. Each word of the query must match on its own; nothing typed matches everything.
pub fn find(query: &str, text: &str) -> Option<(i32, Vec<usize>)> {
    let words: Vec<&str> = query.split_whitespace().collect();
    if words.is_empty() {
        return Some((0, Vec::new()));
    }
    let text_f = Folded::of(text);
    let mut total: i32 = 0;
    let mut highlights = Vec::new();
    for word in words {
        let typed: Vec<char> = word.chars().collect();
        let (score, positions) = find_word(&typed, &text_f.original, &text_f.folded)?;
        total = total.saturating_add(score);
        highlights.extend(positions);
    }
    highlights.sort_unstable();
    highlights.dedup();
    Some((total, highlights))
}

/// A character as matching sees it: lowercase, without accents (one for one, so positions hold).
fn fold_char(c: char) -> char {
    match c.to_lowercase().next().unwrap_or(c) {
        'à' | 'á' | 'â' | 'ã' | 'ä' | 'å' | 'ā' | 'ą' => 'a',
        'ç' | 'ć' | 'č' => 'c',
        'ď' => 'd',
        'è' | 'é' | 'ê' | 'ë' | 'ē' | 'ę' | 'ě' => 'e',
        'ğ' => 'g',
        'ì' | 'í' | 'î' | 'ï' | 'ī' | 'ı' => 'i',
        'ł' => 'l',
        'ñ' | 'ń' | 'ň' => 'n',
        'ò' | 'ó' | 'ô' | 'õ' | 'ö' | 'ø' | 'ō' | 'ő' => 'o',
        'ř' => 'r',
        'ś' | 'š' | 'ş' => 's',
        'ť' => 't',
        'ù' | 'ú' | 'û' | 'ü' | 'ū' | 'ů' | 'ű' => 'u',
        'ý' | 'ÿ' => 'y',
        'ź' | 'ż' | 'ž' => 'z',
        other => other,
    }
}

/// One word: the earliest place it fits, tightened backwards to the shortest window, then scored.
fn find_word(typed: &[char], original: &[char], folded: &[char]) -> Option<(i32, Vec<usize>)> {
    let word: Vec<char> = typed.iter().map(|&c| fold_char(c)).collect();
    if word.is_empty() {
        return Some((0, Vec::new()));
    }
    let mut k = 0;
    let mut end = None;
    for (i, &c) in folded.iter().enumerate() {
        if c == word[k] {
            k += 1;
            if k == word.len() {
                end = Some(i);
                break;
            }
        }
    }
    let end = end?;
    let (mut k, mut start) = (word.len(), end);
    for i in (0..=end).rev() {
        if folded[i] == word[k - 1] {
            k -= 1;
            if k == 0 {
                start = i;
                break;
            }
        }
    }
    let mut positions = Vec::with_capacity(word.len());
    for (i, &c) in folded.iter().enumerate().take(end + 1).skip(start) {
        if positions.len() < word.len() && c == word[positions.len()] {
            positions.push(i);
        }
    }
    Some((score(&positions, original, typed), positions))
}

/// Each letter counts; a letter at a word start (the first one most) or right after the previous one
/// counts more; gaps cost a little; the very start of the text counts most; a capital typed and
/// found as a capital counts one more, so `X` finds "X" before "x" (lowercase means any case).
fn score(positions: &[usize], text: &[char], typed: &[char]) -> i32 {
    let mut total: i32 = 0;
    for (j, &p) in positions.iter().enumerate() {
        total = total.saturating_add(16 + i32::from(typed[j].is_uppercase() && typed[j] == text[p]));
        let word_start = p == 0 || !text[p - 1].is_alphanumeric() || (text[p - 1].is_lowercase() && text[p].is_uppercase());
        if word_start {
            // The first letter at a word start counts double: "Kids…" for "kit" over "Pick it".
            total = total.saturating_add(if j == 0 { 16 } else { 8 });
        }
        if j > 0 {
            let gap = (p - positions[j - 1] - 1).min(11) as i32;
            total = total.saturating_add(if gap == 0 { 6 } else { -(3 + (gap - 1).min(10)) });
        }
    }
    if positions.first() == Some(&0) {
        total = total.saturating_add(4);
    }
    total
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn subsequence_case_and_accents() {
        assert!(find("bnkfee", "Call the bank about fees").is_some());
        assert!(find("BNK", "call the bank").is_some());
        assert!(find("jose", "Coffee with José").is_some());
        assert!(find("café", "Cafe run").is_some(), "accents fold both ways");
        assert!(find("zz", "Call the bank").is_none());
        assert_eq!(find("", "anything"), Some((0, Vec::new())), "nothing typed matches everything");
    }

    #[test]
    fn several_words_each_match() {
        let (_, highlights) = find("bank fee", "Call the bank about fees").expect("both words");
        assert_eq!(highlights, [9, 10, 11, 12, 20, 21, 22]);
        assert!(find("bank zz", "Call the bank about fees").is_none(), "every word must match");
    }

    #[test]
    fn ranking_prefers_word_starts_and_runs() {
        let score = |text: &str| find("kit", text).unwrap_or_else(|| panic!("{text}")).0;
        assert!(score("Kitchen") > score("Kids party tickets"), "a run beats letters apart");
        assert!(score("Buy kitchen tiles") > score("Pick it up"), "a word start beats the middle of a word");
        assert!(score("Kitchen") > score("Buy kitchen tiles"), "the very start is best");
    }

    #[test]
    fn exact_case_breaks_ties() {
        let score = |query: &str, text: &str| find(query, text).unwrap().0;
        assert!(score("X", "X  Cancel") > score("X", "x  Complete"));
        assert_eq!(score("x", "x  Complete"), score("x", "X  Cancel"), "lowercase means any case");
        assert!(score("kit", "Kids party tickets") > score("kit", "Pick it up"), "case never outweighs a word start");
    }

    #[test]
    fn highlights_are_character_positions() {
        assert_eq!(find("cafe", "🎂 Café").map(|(_, h)| h), Some(vec![2, 3, 4, 5]));
    }

    #[test]
    fn matches_unicode_safely() {
        for text in ["日本語のタスク", "Ğüçlü gün", "e\u{301}clair", "🎂🎂🎂", "", " "] {
            for query in ["本", "gun", "eclair", "🎂", "x", "é"] {
                let _ = find(query, text);
            }
        }
        assert_eq!(find("本", "日本語").map(|(_, h)| h), Some(vec![1]));
    }

    #[test]
    fn scores_ten_thousand_items_quickly() {
        let items: Vec<String> = (0..10_000).map(|n| format!("Task number {n} about the quarterly report and fees")).collect();
        let start = std::time::Instant::now();
        let found = items.iter().filter(|t| find("qrtfee", t).is_some()).count();
        assert_eq!(found, 10_000);
        assert!(start.elapsed() < std::time::Duration::from_secs(2), "{:?}", start.elapsed());
    }
}
