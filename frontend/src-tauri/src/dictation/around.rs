//! What stands around the cursor in its window, for a language model that has to spell names. The elements come from
//! recording-window/Surroundings.swift, the nearest first.

use serde::Deserialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Field,
    Text,
    Button,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Piece {
    kind: Kind,
    /// What a field is for
    name: Option<String>,
    text: String,
}

/// Letters of all of them together
const MOST_LETTERS: usize = 1500;

/// Other fields, such as "To: Anna Example". Without a name nobody knows what is in one, so it stays on the screen.
pub fn fields(around: &[Piece]) -> Option<String> {
    let fields = around.iter().filter(|piece| piece.kind == Kind::Field);
    list(fields.filter_map(|field| {
        let text = clean(&field.text).filter(|text| !is_secret(text) && !text.split(' ').any(is_like_a_code))?;
        let name = one_line(field.name.as_deref()?).trim_end_matches(':').to_string();
        (!name.is_empty() && !is_secret(&name)).then(|| format!("{name}: {text}"))
    }))
}

/// Headings, names and other short texts. Those with a digit are left out: a code or a password can stand in a message.
pub fn names(around: &[Piece]) -> Option<String> {
    /// A sentence is no name
    const LONGEST: usize = 60;
    list(around.iter().filter_map(|piece| {
        let text = clean(&piece.text).filter(|text| text.chars().count() <= LONGEST && !text.contains(char::is_numeric) && !is_secret(text))?;
        let is_wanted = match piece.kind {
            Kind::Field => false,
            // Languages without capital letters have names too
            Kind::Text => text.chars().any(|c| c.is_alphabetic() && !c.is_lowercase()),
            Kind::Button => is_like_a_person(&text),
        };
        is_wanted.then_some(text)
    }))
}

/// Each of them once, on lines of their own
fn list(texts: impl Iterator<Item = String>) -> Option<String> {
    let mut lines: Vec<String> = Vec::new();
    let mut left = MOST_LETTERS;
    for text in texts {
        let length = text.chars().count() + 1;
        if length <= left && !lines.contains(&text) {
            left -= length;
            lines.push(text);
        }
    }
    (!lines.is_empty()).then(|| lines.join("\n"))
}

fn one_line(text: &str) -> String {
    // The sign in the place of a picture
    let text: String = text.chars().map(|c| if c.is_control() || c == '\u{fffc}' { ' ' } else { c }).collect();
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// `None` for numbers and times, and for what can open something: addresses with their parameters, keys and codes
fn clean(text: &str) -> Option<String> {
    let text = one_line(text);
    // An account or a card can have some letters too
    let letters = text.chars().filter(|c| c.is_alphabetic()).count();
    let has_letters = letters > 1 && letters > text.chars().filter(|c| c.is_numeric()).count();
    let is_key = |word: &str| {
        let has_both = word.chars().any(|c| c.is_ascii_digit()) && word.chars().any(char::is_alphabetic);
        let count = word.chars().count();
        word.contains("://") || word.contains(['?', '=', '&']) && count > 3 && word.contains(['/', '.', '=']) || count > 40 || has_both && count > 15 && !word.contains('@')
    };
    (has_letters && !text.split(' ').any(is_key)).then_some(text)
}

/// "482913" or "Hunter2", but not a house number, a year or an address
fn is_like_a_code(word: &str) -> bool {
    let word = word.trim_matches(|c: char| !c.is_alphanumeric());
    let digits = word.chars().filter(|c| c.is_numeric()).count();
    let is_year = digits == 4 && word.len() == 4 && (word.starts_with("19") || word.starts_with("20"));
    !word.contains('@') && !is_year && (digits > 3 || digits > 0 && word.chars().filter(|c| c.is_alphabetic()).count() > 3)
}

/// What the name of a field or a text says. Programs do not mark every password as one.
fn is_secret(name: &str) -> bool {
    const SECRETS: [&str; 32] = [
        "passw", "passphrase", "kennwort", "mot de passe", "contraseñ", "senha", "парол", "secret", "token", "one-time", "cvv", "cvc", "schlüssel",
        "código", "tarjeta", "palavra-passe", "hasło", "şifre", "parola", "heslo", "wachtwoord", "lösenord", "salasana", "adgangskode", "jelszó",
        "密码", "密碼", "パスワード", "暗証", "비밀번호", "كلمة المرور", "סיסמ",
    ];
    // Not inside of other words, such as "Monkey" or the name of a person who gets a message
    const WORDS: [&str; 14] = ["pin", "otp", "2fa", "iban", "codes", "key", "keys", "card", "cards", "код", "ключ", "карта", "карты", "clave"];
    let name = name.to_lowercase();
    let is_word = |word: &str| WORDS.contains(&word) || word.ends_with("code");
    SECRETS.iter().any(|secret| name.contains(secret)) || name.split(|c: char| !c.is_alphanumeric()).any(is_word)
}

/// Messengers have the names of people on buttons, among many others such as "Reply" or "Send now"
fn is_like_a_person(text: &str) -> bool {
    let words: Vec<&str> = text.split(' ').collect();
    let is_name = |word: &&str| word.starts_with(char::is_uppercase) && word.chars().all(|c| c.is_alphabetic() || matches!(c, '-' | '\'' | '’' | '.'));
    (2..=4).contains(&words.len()) && words.iter().all(is_name)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn piece(kind: Kind, text: &str) -> Piece {
        Piece { kind, name: None, text: text.into() }
    }

    fn field(name: &str, text: &str) -> Piece {
        Piece { name: Some(name.into()), ..piece(Kind::Field, text) }
    }

    #[test]
    fn a_mail_tells_who_gets_it() {
        let around = [field("To:", "Zoë Müller <zoe@example.com>"), field("Subject", "Offer for\nNordwind"), field("Cc", " ")];
        assert_eq!(fields(&around).as_deref(), Some("To: Zoë Müller <zoe@example.com>\nSubject: Offer for Nordwind"));
        // Nobody knows what this is
        assert_eq!(fields(&[piece(Kind::Field, "Anna"), field(":", "Anna")]), None);
        assert_eq!((names(&around), fields(&[])), (None, None));
    }

    #[test]
    fn secrets_stay_on_the_screen() {
        let names = [
            "Password", "Neues Passwort", "Пароль", "API key", "Card number", "PIN", "Your OTP", "Passcode", "Verification code", "Recovery key:",
            "Sicherheitscode", "Код из письма", "Credit card",
        ];
        for name in names {
            assert_eq!(fields(&[field(name, "Hunter two")]), None, "{name}");
        }
        let long = "a".repeat(41);
        for text in ["https://example.com/reset", "example.com/inbox?token=abc", "sk1234567890abcdefgh", "4000 1234 5678 9010", "DE00 1234 5678 9012 3456 00", "10:45", &long] {
            assert_eq!((fields(&[field("Note", text)]), super::names(&[piece(Kind::Text, text)])), (None, None), "{text}");
        }
        // Not only by the name of a field: messages have codes too
        for text in ["Your login code is 482913", "Password: Hunter2", "Hunter2", "Пароль: весна", "Room 4", "482913 is your code", "密码 春天"] {
            assert_eq!(super::names(&[piece(Kind::Text, text)]), None, "{text}");
        }
        for text in ["My password is spring", "Use 482913 to log in", "it is Hunter2"] {
            assert_eq!(fields(&[field("Message", text)]), None, "{text}");
        }
        assert!(["Main Street 12", "Plan for 2027", "Offer v2"].iter().all(|text| fields(&[field("Subject", text)]).is_some()));
        // A pin is also a needle, but "Shipping" is no secret, and neither is somebody with a "card" in the name
        assert!(["Shipping", "Keywords", "Message to Ricardo"].iter().all(|name| fields(&[field(name, "Main Street 12")]).is_some()));
        assert_eq!(fields(&[field("To", "anna.example2024@example.com")]).as_deref(), Some("To: anna.example2024@example.com"));
    }

    #[test]
    fn names_are_short_and_stand_there_once() {
        let around = [
            piece(Kind::Text, "Siobhán Ní Bhriain"),
            piece(Kind::Text, "typing"),
            piece(Kind::Text, "Siobhán  Ní Bhriain"),
            piece(Kind::Text, "This is a whole sentence of a message, which is longer than any name."),
            piece(Kind::Text, "山田太郎"),
            piece(Kind::Button, "Jean-Luc O'Neill"),
            piece(Kind::Button, "Reply"),
            piece(Kind::Button, "Send now"),
        ];
        assert_eq!(names(&around).as_deref(), Some("Siobhán Ní Bhriain\n山田太郎\nJean-Luc O'Neill"));
        let many: Vec<Piece> = (1..500).map(|number| piece(Kind::Text, &format!("Name {}", "x".repeat(number % 50)))).collect();
        let many = names(&many).unwrap();
        assert!(many.starts_with("Name x\nName xx\n") && many.chars().count() <= MOST_LETTERS);
    }
}
