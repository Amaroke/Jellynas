use std::env;

pub fn required(name: &str) -> Result<String, String> {
    let value = env::var(name).unwrap_or_default().trim().to_string();
    if value.is_empty() {
        Err(format!("{name} is empty in .env"))
    } else {
        Ok(value)
    }
}

pub fn id(name: &str) -> Result<u64, String> {
    required(name)?
        .parse()
        .ok()
        .filter(|id| *id != 0)
        .ok_or(format!("{name} must be an id of Discord"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_missing_variable_is_named() {
        assert_eq!(Ok("common".into()), required("CARGO_PKG_NAME"));
        assert_eq!(
            Err("NO_SUCH_VARIABLE is empty in .env".into()),
            required("NO_SUCH_VARIABLE")
        );
    }

    #[test]
    fn an_id_is_a_number_above_zero() {
        assert_eq!(Ok(1), id("CARGO_PKG_VERSION_MINOR"));
        for refused in ["CARGO_PKG_VERSION_MAJOR", "CARGO_PKG_NAME"] {
            assert_eq!(
                Err(format!("{refused} must be an id of Discord")),
                id(refused)
            );
        }
        assert!(id("NO_SUCH_VARIABLE").is_err());
    }
}
