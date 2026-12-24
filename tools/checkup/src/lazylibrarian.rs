use crate::menu::Action;
use crate::nas::{self, list};
use crate::report::{self, Report};
use crate::table;
use serde_json::Value;
use std::collections::BTreeMap;

const LIMIT: usize = 10;
const FACTS: [(&str, &str); 4] = [
    ("containers", "containers"),
    ("authors", "authors"),
    ("wanted", "wanted books"),
    ("snatched", "snatched books"),
];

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

pub fn show(text: &str) {
    print(&parse(text));
}

pub fn actions(text: &str) -> Vec<Action> {
    offers(&parse(text))
        .into_iter()
        .map(|offer| {
            let id = match offer {
                Offer::Books(_) => "books",
                Offer::Force => "all",
            };
            Action::new(format!("lazylibrarian:{id}"), offer.label(), move || {
                act(&offer)
            })
        })
        .collect()
}

fn parse(text: &str) -> Report {
    Report::read(&nas::sections(text), &FACTS)
}

fn authors(report: &Report) -> Option<BTreeMap<String, String>> {
    Some(
        list(&report.fact("authors")?["items"])
            .iter()
            .map(|author| {
                (
                    table::text(&author["AuthorID"]),
                    table::text(&author["AuthorName"]),
                )
            })
            .collect(),
    )
}

fn targets(wanted: &Value) -> Vec<(String, String)> {
    let mut found: Vec<(String, String)> = list(&wanted["items"])
        .iter()
        .map(|book| (table::text(&book["BookID"]), table::text(&book["BookName"])))
        .filter(|(id, _)| {
            !id.is_empty()
                && id
                    .chars()
                    .all(|letter| letter.is_ascii_alphanumeric() || "-_".contains(letter))
        })
        .collect();
    found.truncate(LIMIT);
    found
}

fn offers(report: &Report) -> Vec<Offer> {
    let books = report.fact("wanted").map(targets).unwrap_or_default();
    if books.is_empty() {
        return vec![];
    }
    vec![Offer::Books(books), Offer::Force]
}

fn print(report: &Report) {
    report.header("LazyLibrarian");
    let rows = report.fact("authors").map(|authors| {
        list(&authors["items"])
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
            .collect()
    });
    table::print_known("Authors", &["Author", "Have", "Known", "Status"], rows);
    let names = authors(report);
    let rows = report.fact("wanted").map(|wanted| {
        list(&wanted["items"])
            .iter()
            .map(|book| {
                let id = table::text(&book["AuthorID"]);
                vec![
                    table::text(&book["BookID"]),
                    table::text(&book["BookName"]),
                    names.as_ref().map_or(table::UNKNOWN.into(), |names| {
                        names.get(&id).cloned().unwrap_or_default()
                    }),
                ]
            })
            .collect()
    });
    table::print_known("Wanted books", &["Id", "Book", "Author"], rows);
    let rows = report.fact("snatched").map(|snatched| {
        list(&snatched["items"])
            .iter()
            .map(|book| vec![table::text(&book["NZBtitle"]), table::text(&book["Status"])])
            .collect()
    });
    table::print_known("Snatched", &["Release", "Status"], rows);
    report::show_problems(&report.problems());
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
        script += &nas::going_on(&nas::api_call("lazylibrarian", "GET", path, None));
    }
    let sections = nas::sections(&nas::run(&script)?);
    for (index, (name, _)) in calls.iter().enumerate() {
        let answer = nas::text(&sections, &index.to_string());
        if answer.is_empty() {
            println!("{name}: no answer from LazyLibrarian");
        } else {
            println!("{name}: {answer}");
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn output(count: usize) -> String {
        let wanted: Vec<Value> = (1..=count)
            .map(|index| json!({"BookID": format!("B{index}"), "BookName": format!("Vol. {index}"), "AuthorID": "7"}))
            .collect();
        let report = json!({"facts": {
            "containers": {},
            "authors": {"items": [{"AuthorID": "7", "AuthorName": "Eiichiro Oda"}]},
            "wanted": {"items": wanted},
            "snatched": {"items": []}
        }});
        format!("@@ report\n{report}\n")
    }

    #[test]
    fn the_first_ten_wanted_books_are_searched() {
        let report = parse(&output(12));
        let found = targets(report.fact("wanted").unwrap_or(&Value::Null));
        assert_eq!(10, found.len());
        assert_eq!(("B1".to_string(), "Vol. 1".to_string()), found[0]);
    }

    #[test]
    fn nothing_is_offered_without_wanted_books() {
        assert!(offers(&parse(&output(0))).is_empty());
        assert_eq!(2, offers(&parse(&output(1))).len());
    }

    #[test]
    fn a_book_names_its_author() {
        assert_eq!(
            Some("Eiichiro Oda".to_string()),
            authors(&parse(&output(1))).and_then(|names| names.get("7").cloned())
        );
    }

    #[test]
    fn unknown_wanted_books_offer_no_search() {
        let report = parse(
            "@@ report\n{\"facts\": {\"containers\": {}, \"authors\": {}, \"snatched\": {}}}\n",
        );
        assert_eq!(
            vec!["[unknown] wanted books: not read on the NAS".to_string()],
            report.problems()
        );
        assert!(offers(&report).is_empty());
    }

    #[test]
    fn a_garbled_report_offers_nothing() {
        let report = parse("@@ report\n{\"facts\"\n");
        assert!(report.problems()[0].starts_with("[unknown] report: "));
        assert!(offers(&report).is_empty());
    }
}
