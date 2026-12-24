//! Keeping access tokens out of what people read and send to each other.

/// Stream addresses carry the access token; keep it out of logs and error messages.
pub fn redact(message: &str) -> String {
    let mut out = String::with_capacity(message.len());
    let mut rest = message;
    loop {
        let lower = rest.to_ascii_lowercase();
        let Some((at, len)) = ["apikey=", "api_key=", "token="]
            .iter()
            .filter_map(|k| lower.find(k).map(|i| (i, k.len())))
            .min()
        else {
            out.push_str(rest);
            return out;
        };
        out.push_str(&rest[..at + len]);
        out.push_str("***");
        rest = &rest[at + len..];
        // Token="abc", as in our sign-in header.
        rest = rest.strip_prefix('"').unwrap_or(rest);
        let end = rest
            .find(|c: char| c == '&' || c == '"' || c == '\'' || c == ')' || c == '`' || c.is_whitespace())
            .unwrap_or(rest.len());
        rest = &rest[end..];
    }
}

#[cfg(test)]
mod tests {
    use super::redact;

    #[test]
    fn redacts_every_token() {
        assert_eq!(
            redact("open 'https://a/b?ApiKey=abc&x=1' and api_key=zzz end"),
            "open 'https://a/b?ApiKey=***&x=1' and api_key=*** end"
        );
        assert_eq!(redact("nothing here"), "nothing here");
        assert_eq!(redact("Token=\"abc\""), "Token=***\"");
    }
}
