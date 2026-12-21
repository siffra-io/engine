//! R204: the texts a series fill continues: a text with a whole
//! number at its end or its start, and month and day names. The lists are
//! Excel's built-in ones, in English, as a format code's names are.

/// The built-in lists: long and short months, long and short days.
const LISTS: [&[&str]; 4] = [
    &[
        "January",
        "February",
        "March",
        "April",
        "May",
        "June",
        "July",
        "August",
        "September",
        "October",
        "November",
        "December",
    ],
    &[
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ],
    &[
        "Sunday",
        "Monday",
        "Tuesday",
        "Wednesday",
        "Thursday",
        "Friday",
        "Saturday",
    ],
    &["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"],
];

/// How a text is cased, kept in what a series writes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Case {
    Upper,
    Lower,
    /// As the list spells it: `January`.
    Title,
}

fn case_of(text: &str) -> Case {
    let letters = || text.chars().filter(|c| c.is_alphabetic());
    if letters().count() > 1 && letters().all(char::is_uppercase) {
        Case::Upper
    } else if letters().all(char::is_lowercase) {
        Case::Lower
    } else {
        Case::Title
    }
}

fn cased(text: &str, case: Case) -> String {
    match case {
        Case::Upper => text.to_uppercase(),
        Case::Lower => text.to_lowercase(),
        Case::Title => text.to_string(),
    }
}

/// A month or day name: its list, its place in it and its case.
#[derive(Clone, Debug)]
pub(crate) struct ListName {
    pub(crate) list: usize,
    pub(crate) index: usize,
    case: Case,
}

impl ListName {
    pub(crate) fn size(&self) -> usize {
        LISTS[self.list].len()
    }

    /// The name `index` places from the list's start, going round.
    pub(crate) fn with(&self, index: i64) -> String {
        let list = LISTS[self.list];
        cased(list[index.rem_euclid(list.len() as i64) as usize], self.case)
    }
}

/// Whether a line's `May` is the long month: only when another long month
/// name stands in the line.
pub(crate) fn prefers_long_months<'a>(mut texts: impl Iterator<Item = &'a str>) -> bool {
    texts.any(|text| {
        LISTS[0]
            .iter()
            .any(|name| *name != "May" && name.eq_ignore_ascii_case(text))
    })
}

/// The text as a month or day name, in any case, with nothing around it.
pub(crate) fn named(text: &str, long_months: bool) -> Option<ListName> {
    let order: [usize; 4] = if long_months { [0, 1, 2, 3] } else { [1, 0, 2, 3] };
    for list in order {
        if let Some(index) = LISTS[list].iter().position(|name| name.eq_ignore_ascii_case(text)) {
            return Some(ListName {
                list,
                index,
                case: case_of(text),
            });
        }
    }
    None
}

/// A text with a whole number at its end (`Item 1`) or, failing that, at
/// its start (`1 Item`, `1st`).
#[derive(Clone, Debug)]
pub(crate) struct Counted {
    /// The text before the number, as typed.
    pub(crate) before: String,
    /// The text after the number, as typed.
    pub(crate) after: String,
    pub(crate) number: u64,
    /// Whether the number stands at the start.
    pub(crate) leading: bool,
    /// The digits typed, so `Item 01` goes on as `Item 02`.
    width: usize,
    /// `1st`, `2nd`: the ending follows the number, in this case.
    ordinal: Option<Case>,
    /// `Q1`, `Qtr 1`, `Quarter 1`: goes round 1 to 4.
    quarter: bool,
}

/// The longest number a text counts on with: more digits is a code, not a
/// count, and repeats.
const MOST_DIGITS: usize = 15;

pub(crate) fn counted(text: &str) -> Option<Counted> {
    let digits_at_end = text.chars().rev().take_while(char::is_ascii_digit).count();
    let digits_at_start = text.chars().take_while(char::is_ascii_digit).count();
    let (before, digits, after, leading) = if digits_at_end > 0 {
        let cut = text.len() - digits_at_end;
        (&text[..cut], &text[cut..], "", false)
    } else if digits_at_start > 0 {
        ("", &text[..digits_at_start], &text[digits_at_start..], true)
    } else {
        return None;
    };
    if digits.len() > MOST_DIGITS {
        return None;
    }
    let ordinal = leading.then(|| ordinal_case(after)).flatten();
    let word = before.trim().to_lowercase();
    Some(Counted {
        before: before.to_string(),
        after: after.to_string(),
        number: digits.parse().ok()?,
        leading,
        width: digits.len(),
        ordinal,
        quarter: !leading && ["q", "qtr", "quarter"].contains(&word.as_str()),
    })
}

/// Whether the text after a leading number starts with `st`, `nd`, `rd` or
/// `th` as a whole word, and in which case.
fn ordinal_case(after: &str) -> Option<Case> {
    let ending: String = after.chars().take(2).collect();
    let whole = after.chars().nth(2).is_none_or(|next| !next.is_alphanumeric());
    let known = ["st", "nd", "rd", "th"].contains(&ending.to_lowercase().as_str());
    (known && whole).then(|| {
        if ending.chars().all(char::is_uppercase) {
            Case::Upper
        } else {
            Case::Lower
        }
    })
}

fn ordinal_ending(number: u64) -> &'static str {
    match (number % 100, number % 10) {
        (11..=13, _) => "th",
        (_, 1) => "st",
        (_, 2) => "nd",
        (_, 3) => "rd",
        _ => "th",
    }
}

impl Counted {
    /// The text with `number` in place of its own. Excel writes no minus
    /// sign: a count below zero shows its size.
    pub(crate) fn with(&self, number: i64) -> String {
        let number = if self.quarter {
            (number - 1).rem_euclid(4) as u64 + 1
        } else {
            number.unsigned_abs()
        };
        let digits = format!("{number:0width$}", width = self.width);
        match self.ordinal {
            Some(case) => {
                let rest: String = self.after.chars().skip(2).collect();
                format!("{digits}{}{rest}", cased(ordinal_ending(number), case))
            }
            None => format!("{}{digits}{}", self.before, self.after),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn r204_a_text_counts_on_from_its_number() {
        let on = |text: &str, number: i64| counted(text).unwrap().with(number);
        assert_eq!(on("Item 1", 2), "Item 2");
        assert_eq!(on("Item 01", 12), "Item 12");
        assert_eq!(on("Item 007", 8), "Item 008");
        assert_eq!(on("1 Item", 2), "2 Item");
        assert_eq!(on("1st", 2), "2nd");
        assert_eq!(on("1st place", 3), "3rd place");
        assert_eq!(on("9TH", 11), "11TH");
        assert_eq!(on("21st", 22), "22nd");
        assert_eq!(on("Q4", 5), "Q1");
        assert_eq!(on("Qtr 1", 0), "Qtr 4");
        assert_eq!(on("Quarter 2", 3), "Quarter 3");
        assert_eq!(on("Week 1", -1), "Week 1");
        assert_eq!(on("Week 1", 0), "Week 0");
        assert!(counted("Item").is_none());
        assert!(counted("Code 1234567890123456").is_none());
        // A number in the middle is not a count.
        assert!(counted("a1b").is_none());
    }

    #[test]
    fn r204_names_keep_their_list_and_case() {
        let on = |text: &str, index: i64| named(text, false).unwrap().with(index);
        assert_eq!(on("Jan", 12), "Jan");
        assert_eq!(on("JAN", 1), "FEB");
        assert_eq!(on("january", 1), "february");
        assert_eq!(on("Mon", 7), "Sun");
        assert_eq!(on("Saturday", 0), "Sunday");
        assert_eq!(named("May", false).unwrap().list, 1);
        assert_eq!(named("May", true).unwrap().list, 0);
        assert!(prefers_long_months(["May", "June"].into_iter()));
        assert!(!prefers_long_months(["May", "Jun"].into_iter()));
        assert!(named("Sept", false).is_none());
        assert!(named("Jan.", false).is_none());
    }
}
