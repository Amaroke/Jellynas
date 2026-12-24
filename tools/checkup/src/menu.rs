use std::io::{self, BufRead, Write};

type Act = Box<dyn Fn() -> Result<(), String>>;

pub struct Action {
    pub id: String,
    pub label: String,
    pub confirm: Option<String>,
    pub follow: Option<&'static str>,
    act: Act,
}

impl Action {
    pub fn new(
        id: impl Into<String>,
        label: impl Into<String>,
        act: impl Fn() -> Result<(), String> + 'static,
    ) -> Action {
        Action {
            id: id.into(),
            label: label.into(),
            confirm: None,
            follow: None,
            act: Box::new(act),
        }
    }

    pub fn confirm(mut self, question: impl Into<String>) -> Action {
        self.confirm = Some(question.into());
        self
    }

    pub fn follow(mut self, app: &'static str) -> Action {
        self.follow = Some(app);
        self
    }

    pub fn run(&self) -> Result<(), String> {
        println!("\n{}: {}", self.id, self.label);
        (self.act)()
    }
}

pub fn serve(mut actions: Vec<Action>, follow: impl Fn(&str)) -> Result<(), String> {
    while let Some(index) = pick(&actions)? {
        let action = &actions[index];
        if let Some(question) = &action.confirm
            && !confirm(question)?
        {
            println!("Cancelled, nothing changed.");
            continue;
        }
        match action.run() {
            Ok(()) => {
                if let Some(app) = action.follow {
                    follow(app);
                }
                actions.remove(index);
            }
            Err(error) => println!("Failed: {error}"),
        }
    }
    Ok(())
}

fn pick(actions: &[Action]) -> Result<Option<usize>, String> {
    if actions.is_empty() {
        println!("\nNothing to do.");
        return Ok(None);
    }
    println!("\nActions");
    for (index, action) in actions.iter().enumerate() {
        println!("  {}. {} [{}]", index + 1, action.label, action.id);
    }
    loop {
        let answer = ask("Pick an action, or press Enter to quit: ")?;
        if answer.is_empty() || answer.eq_ignore_ascii_case("q") {
            return Ok(None);
        }
        match answer.parse::<usize>() {
            Ok(number) if (1..=actions.len()).contains(&number) => return Ok(Some(number - 1)),
            _ => println!("Type a number from 1 to {}.", actions.len()),
        }
    }
}

fn ask(question: &str) -> Result<String, String> {
    print!("{question}");
    io::stdout().flush().map_err(|error| error.to_string())?;
    let mut line = String::new();
    io::stdin()
        .lock()
        .read_line(&mut line)
        .map_err(|error| error.to_string())?;
    Ok(line.trim().to_string())
}

fn confirm(question: &str) -> Result<bool, String> {
    let answer = ask(&format!("{question} [y/N] "))?;
    Ok(matches!(
        answer.to_lowercase().as_str(),
        "y" | "yes" | "o" | "oui"
    ))
}
