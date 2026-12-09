use std::io::{self, BufRead, Write};

pub enum Done {
    Yes,
    Cancelled,
}

pub fn serve<T>(
    mut offers: Vec<T>,
    label: impl Fn(&T) -> String,
    mut act: impl FnMut(&T, &mut Vec<T>) -> Result<Done, String>,
) -> Result<(), String> {
    while let Some(index) = pick(&offers.iter().map(&label).collect::<Vec<_>>())? {
        let offer = offers.remove(index);
        let kept = match act(&offer, &mut offers) {
            Ok(Done::Yes) => false,
            Ok(Done::Cancelled) => {
                println!("Cancelled, nothing changed.");
                true
            }
            Err(error) => {
                println!("Failed: {error}");
                true
            }
        };
        if kept {
            offers.insert(index.min(offers.len()), offer);
        }
    }
    Ok(())
}

pub fn pick(labels: &[String]) -> Result<Option<usize>, String> {
    if labels.is_empty() {
        println!("\nNothing to do.");
        return Ok(None);
    }
    println!("\nActions");
    for (index, label) in labels.iter().enumerate() {
        println!("  {}. {label}", index + 1);
    }
    loop {
        let answer = ask("Pick an action, or press Enter to quit: ")?;
        if answer.is_empty() || answer.eq_ignore_ascii_case("q") {
            return Ok(None);
        }
        match answer.parse::<usize>() {
            Ok(number) if (1..=labels.len()).contains(&number) => return Ok(Some(number - 1)),
            _ => println!("Type a number from 1 to {}.", labels.len()),
        }
    }
}

pub fn ask(question: &str) -> Result<String, String> {
    print!("{question}");
    io::stdout().flush().map_err(|error| error.to_string())?;
    let mut line = String::new();
    io::stdin()
        .lock()
        .read_line(&mut line)
        .map_err(|error| error.to_string())?;
    Ok(line.trim().to_string())
}

pub fn confirm(question: &str) -> Result<bool, String> {
    let answer = ask(&format!("{question} [y/N] "))?;
    Ok(matches!(
        answer.to_lowercase().as_str(),
        "y" | "yes" | "o" | "oui"
    ))
}
