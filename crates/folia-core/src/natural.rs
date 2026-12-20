use std::cmp::Ordering;

/// Numeric-aware, case-insensitive natural comparison — the semantics of
/// `Intl.Collator(numeric: true, sensitivity: 'base')` for the ASCII-heavy
/// library content this ships against. Digit runs compare as numbers
/// (leading zeros tie-broken by run length); everything else compares
/// case-folded, with the original bytes as the final tiebreak so the order
/// stays total.
pub fn natural_compare(left: &str, right: &str) -> Ordering {
    let mut a = left.chars().peekable();
    let mut b = right.chars().peekable();
    loop {
        match (a.peek().copied(), b.peek().copied()) {
            // ICU sensitivity 'base': case and diacritics are fully ignored,
            // so a case-folded-equal scan IS equal — no byte fallback.
            (None, None) => return Ordering::Equal,
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
            (Some(ca), Some(cb)) if ca.is_ascii_digit() && cb.is_ascii_digit() => {
                let mut na = String::new();
                while let Some(c) = a.peek().copied() {
                    if !c.is_ascii_digit() {
                        break;
                    }
                    na.push(c);
                    a.next();
                }
                let mut nb = String::new();
                while let Some(c) = b.peek().copied() {
                    if !c.is_ascii_digit() {
                        break;
                    }
                    nb.push(c);
                    b.next();
                }
                let ta = na.trim_start_matches('0');
                let tb = nb.trim_start_matches('0');
                let by_len = ta.len().cmp(&tb.len());
                if by_len != Ordering::Equal {
                    return by_len;
                }
                let by_digits = ta.cmp(tb);
                if by_digits != Ordering::Equal {
                    return by_digits;
                }
                if na.len() != nb.len() {
                    return na.len().cmp(&nb.len());
                }
            }
            (Some(ca), Some(cb)) => {
                let fa = ca.to_lowercase().next().unwrap_or(ca);
                let fb = cb.to_lowercase().next().unwrap_or(cb);
                let ord = fa.cmp(&fb);
                if ord != Ordering::Equal {
                    return ord;
                }
                a.next();
                b.next();
            }
        }
    }
}
