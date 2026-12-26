use serde_json::Value;

const WIDEST: usize = 140;
const TALLEST: usize = 40;
pub const UNKNOWN: &str = "unknown";

pub fn print(title: &str, headers: &[&str], rows: &[Vec<String>]) {
    println!("\n{title}");
    if rows.is_empty() {
        println!("  none");
    } else {
        print!("{}", render(headers, rows));
    }
}

pub fn print_known(title: &str, headers: &[&str], rows: Option<Vec<Vec<String>>>) {
    match rows {
        Some(rows) => print(title, headers, &rows),
        None => println!("\n{title}\n  {UNKNOWN}, see the problems"),
    }
}

pub fn known(value: &Value) -> String {
    if value.is_null() {
        UNKNOWN.into()
    } else {
        text(value)
    }
}

pub fn render(headers: &[&str], rows: &[Vec<String>]) -> String {
    let cells: Vec<Vec<String>> = rows
        .iter()
        .take(TALLEST)
        .map(|row| row.iter().map(|cell| cut(cell, WIDEST)).collect())
        .collect();
    let mut widths: Vec<usize> = headers
        .iter()
        .map(|header| header.chars().count())
        .collect();
    for row in &cells {
        for (width, cell) in widths.iter_mut().zip(row) {
            *width = (*width).max(cell.chars().count());
        }
    }
    let line = |row: &[String]| {
        let joined: Vec<String> = row
            .iter()
            .zip(&widths)
            .map(|(cell, width)| format!("{cell:<width$}"))
            .collect();
        format!("  {}\n", joined.join("  ").trim_end())
    };
    let heads: Vec<String> = headers.iter().map(|header| header.to_string()).collect();
    let rules: Vec<String> = widths.iter().map(|width| "-".repeat(*width)).collect();
    let mut out = line(&heads) + &line(&rules);
    for row in &cells {
        out += &line(row);
    }
    if rows.len() > TALLEST {
        out += &format!("  … and {} more\n", rows.len() - TALLEST);
    }
    out
}

pub fn cut(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        return text.to_string();
    }
    let kept: String = text.chars().take(max - 1).collect();
    format!("{kept}…")
}

pub fn names<'a>(names: impl ExactSizeIterator<Item = &'a String>) -> String {
    let more = names.len().saturating_sub(3);
    let shown: Vec<&str> = names.take(3).map(String::as_str).collect();
    if more > 0 {
        format!("{} and {more} more", shown.join(", "))
    } else {
        shown.join(", ")
    }
}

pub fn text(value: &Value) -> String {
    match value {
        Value::Null => String::new(),
        Value::String(text) => text.clone(),
        Value::Bool(true) => "yes".into(),
        Value::Bool(false) => "no".into(),
        other => other.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_table_pads_each_column_to_its_widest_cell() {
        let out = render(
            &["Id", "Title"],
            &[
                vec!["7".into(), "Heat".into()],
                vec!["120".into(), "Dune".into()],
            ],
        );
        assert_eq!(
            "  Id   Title\n  ---  -----\n  7    Heat\n  120  Dune\n",
            out
        );
    }

    #[test]
    fn a_long_table_ends_with_the_count_of_the_rows_left_out() {
        let rows: Vec<Vec<String>> = (1..=45).map(|row| vec![row.to_string()]).collect();
        let out = render(&["Id"], &rows);
        assert_eq!(43, out.lines().count());
        assert!(out.ends_with("  40\n  … and 5 more\n"));
    }

    #[test]
    fn a_long_cell_is_cut() {
        assert_eq!("abc…", cut("abcdef", 4));
        assert_eq!("abc", cut("abc", 4));
    }

    #[test]
    fn a_list_names_three_items_and_counts_the_rest() {
        let list: Vec<String> = (1..=5).map(|index| format!("M{index}")).collect();
        assert_eq!("M1, M2, M3 and 2 more", names(list.iter()));
        assert_eq!("M1, M2", names(list[..2].iter()));
    }

    #[test]
    fn values_read_as_plain_text() {
        assert_eq!("", text(&json!(null)));
        assert_eq!("Heat", text(&json!("Heat")));
        assert_eq!("1995", text(&json!(1995)));
        assert_eq!("yes", text(&json!(true)));
    }

    #[test]
    fn a_missing_value_reads_as_unknown() {
        assert_eq!("unknown", known(&json!(null)));
        assert_eq!("0", known(&json!(0)));
    }
}
