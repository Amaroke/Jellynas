use crate::nas::{self, list};
use crate::{menu, report, table};
use serde_json::Value;
use std::collections::BTreeMap;

const LIMIT: usize = 10;

#[derive(Debug, PartialEq)]
enum Offer {
    Books(Vec<(String, String)>),
    Force,
}

impl Offer {
    fn label(&self) -> String {
        match self {
            Offer::Books(books) => format!("Search {} wanted books", books.len()),
            Offer::Force => "Search every wanted book (bulk)".into(),
        }
    }
}

pub fn run() -> Result<(), String> {
    println!("Reading LazyLibrarian on the NAS…");
    let sections = nas::sections(&nas::run(&nas::check("lazylibrarian"))?);
    let report = nas::json(&sections, "report")?;
    show(&report);
    let mut offers = offers(&report);
    while let Some(index) = menu::pick(&offers.iter().map(Offer::label).collect::<Vec<_>>())? {
        let offer = offers.remove(index);
        if let Err(error) = act(&offer) {
            println!("{error}");
        }
        if offer == Offer::Force {
            offers.clear();
        }
    }
    Ok(())
}

fn authors(report: &Value) -> BTreeMap<String, String> {
    list(&report["facts"]["authors"]["items"])
        .iter()
        .map(|author| {
            (
                table::text(&author["AuthorID"]),
                table::text(&author["AuthorName"]),
            )
        })
        .collect()
}

fn targets(report: &Value) -> Vec<(String, String)> {
    let mut found: Vec<(String, String)> = list(&report["facts"]["wanted"]["items"])
        .iter()
        .map(|book| (table::text(&book["BookID"]), table::text(&book["BookName"])))
        .filter(|(id, _)| !id.is_empty())
        .collect();
    found.truncate(LIMIT);
    found
}

fn offers(report: &Value) -> Vec<Offer> {
    let books = targets(report);
    if books.is_empty() {
        return vec![];
    }
    vec![Offer::Books(books), Offer::Force]
}

fn show(report: &Value) {
    report::header("LazyLibrarian", report);
    let facts = &report["facts"];
    let rows: Vec<Vec<String>> = list(&facts["authors"]["items"])
        .iter()
        .map(|author| {
            vec![
                table::text(&author["AuthorName"]),
                format!(
                    "{}/{}",
                    table::text(&author["HaveBooks"]),
                    table::text(&author["UnignoredBooks"])
                ),
                table::text(&author["TotalBooks"]),
                table::text(&author["Status"]),
            ]
        })
        .collect();
    table::print("Authors", &["Author", "Have", "Known", "Status"], &rows);
    let names = authors(report);
    let rows: Vec<Vec<String>> = list(&facts["wanted"]["items"])
        .iter()
        .map(|book| {
            vec![
                table::text(&book["BookID"]),
                table::text(&book["BookName"]),
                names
                    .get(&table::text(&book["AuthorID"]))
                    .cloned()
                    .unwrap_or_default(),
            ]
        })
        .collect();
    table::print("Wanted books", &["Id", "Book", "Author"], &rows);
    let rows: Vec<Vec<String>> = list(&facts["snatched"]["items"])
        .iter()
        .map(|book| vec![table::text(&book["NZBtitle"]), table::text(&book["Status"])])
        .collect();
    table::print("Snatched", &["Release", "Status"], &rows);
    report::show_problems(report);
}

fn act(offer: &Offer) -> Result<(), String> {
    let calls: Vec<(String, String)> = match offer {
        Offer::Books(books) => books
            .iter()
            .map(|(id, name)| (name.clone(), format!("cmd=searchBook&id={id}")))
            .collect(),
        Offer::Force => vec![("every wanted book".into(), "cmd=forceBookSearch".into())],
    };
    let mut script = String::new();
    for (index, (_, path)) in calls.iter().enumerate() {
        script += &nas::mark(&index.to_string());
        script += &nas::api_call("lazylibrarian", "GET", path, None);
    }
    let sections = nas::sections(&nas::run(&script)?);
    for (index, (name, _)) in calls.iter().enumerate() {
        println!("{name}: {}", nas::text(&sections, &index.to_string()));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn report(count: usize) -> Value {
        let wanted: Vec<Value> = (1..=count)
            .map(|index| json!({"BookID": format!("B{index}"), "BookName": format!("Vol. {index}"), "AuthorID": "7"}))
            .collect();
        json!({"facts": {
            "authors": {"items": [{"AuthorID": "7", "AuthorName": "Eiichiro Oda"}]},
            "wanted": {"items": wanted}
        }})
    }

    #[test]
    fn the_first_ten_wanted_books_are_searched() {
        let found = targets(&report(12));
        assert_eq!(10, found.len());
        assert_eq!(("B1".to_string(), "Vol. 1".to_string()), found[0]);
    }

    #[test]
    fn nothing_is_offered_without_wanted_books() {
        assert!(offers(&report(0)).is_empty());
        assert_eq!(2, offers(&report(1)).len());
    }

    #[test]
    fn a_book_names_its_author() {
        assert_eq!(
            Some(&"Eiichiro Oda".to_string()),
            authors(&report(1)).get("7")
        );
    }
}
