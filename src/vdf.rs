//! Минимальный парсер Valve Data Format (KeyValues).
//!
//! Достаточен для `steamapps/libraryfolders.vdf` и `steamapps/appmanifest_*.acf`.

use std::iter::Peekable;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VdfValue {
    Str(String),
    Map(Vec<(String, VdfValue)>),
}

impl VdfValue {
    pub fn get(&self, key: &str) -> Option<&VdfValue> {
        match self {
            VdfValue::Map(pairs) => pairs.iter().find(|(k, _)| k == key).map(|(_, v)| v),
            _ => None,
        }
    }

    pub fn as_str(&self) -> Option<&str> {
        match self {
            VdfValue::Str(s) => Some(s),
            _ => None,
        }
    }

    pub fn pairs(&self) -> Option<&[(String, VdfValue)]> {
        match self {
            VdfValue::Map(pairs) => Some(pairs),
            _ => None,
        }
    }

    pub fn str_field(&self, key: &str) -> Option<&str> {
        self.get(key).and_then(VdfValue::as_str)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Token {
    Str(String),
    LBrace,
    RBrace,
}

/// Разобрать VDF-текст и вернуть корневую секцию.
pub fn parse(input: &str) -> Result<VdfValue, String> {
    let tokens = lex(input)?;
    let mut pos = 0;
    // Файлы Steam иногда начинаются сразу с «{» — пропускаем.
    if matches!(tokens.first(), Some(Token::LBrace)) {
        pos = 1;
    }
    let pairs = parse_pairs(&tokens, &mut pos)?;
    if pos != tokens.len() {
        return Err("VDF: лишние закрывающие скобки".into());
    }
    Ok(VdfValue::Map(pairs))
}

fn parse_pairs(tokens: &[Token], pos: &mut usize) -> Result<Vec<(String, VdfValue)>, String> {
    let mut out = Vec::new();
    loop {
        let key = match tokens.get(*pos) {
            None => break,
            Some(Token::RBrace) => {
                *pos += 1;
                break;
            }
            Some(Token::LBrace) => return Err("VDF: не ожидалась «{» на месте ключа".into()),
            Some(Token::Str(s)) => {
                *pos += 1;
                s.clone()
            }
        };
        let value = match tokens.get(*pos) {
            Some(Token::Str(v)) => {
                *pos += 1;
                VdfValue::Str(v.clone())
            }
            Some(Token::LBrace) => {
                *pos += 1;
                VdfValue::Map(parse_pairs(tokens, pos)?)
            }
            _ => return Err(format!("VDF: у ключа «{key}» нет значения")),
        };
        out.push((key, value));
    }
    Ok(out)
}

fn lex(input: &str) -> Result<Vec<Token>, String> {
    let mut tokens = Vec::new();
    let mut chars = input.chars().peekable();
    while let Some(&c) = chars.peek() {
        match c {
            ' ' | '\t' | '\r' | '\n' => {
                chars.next();
            }
            '{' => {
                chars.next();
                tokens.push(Token::LBrace);
            }
            '}' => {
                chars.next();
                tokens.push(Token::RBrace);
            }
            '"' => {
                chars.next();
                tokens.push(Token::Str(read_quoted(&mut chars)?));
            }
            '/' => {
                // комментарий до конца строки
                chars.next();
                if chars.peek() == Some(&'/') {
                    for c in chars.by_ref() {
                        if c == '\n' {
                            break;
                        }
                    }
                } else {
                    return Err("VDF: одиночный «/» вне комментария".into());
                }
            }
            _ => tokens.push(Token::Str(read_bare(&mut chars))),
        }
    }
    Ok(tokens)
}

fn read_quoted(chars: &mut Peekable<std::str::Chars<'_>>) -> Result<String, String> {
    let mut s = String::new();
    loop {
        match chars.next() {
            None => return Err("VDF: незакрытая кавычка".into()),
            Some('"') => return Ok(s),
            Some('\\') => match chars.next() {
                None => return Err("VDF: незакрытая кавычка".into()),
                Some('n') => s.push('\n'),
                Some('t') => s.push('\t'),
                // \" \\ \/ и прочие последовательности — берём символ как есть.
                Some(other) => s.push(other),
            },
            Some(c) => s.push(c),
        }
    }
}

fn read_bare(chars: &mut Peekable<std::str::Chars<'_>>) -> String {
    let mut s = String::new();
    while let Some(&c) = chars.peek() {
        if c.is_whitespace() || c == '{' || c == '}' || c == '"' {
            break;
        }
        s.push(c);
        chars.next();
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    const LIBRARYFOLDERS: &str = r#"
"libraryfolders"
{
    // основная библиотека
    "0"
    {
        "path"      "C:\\Program Files (x86)\\Steam"
        "label"     ""
        "apps"
        {
            "433340"  "104857600"
            "367520"  "62914560"
        }
    }
    "1"
    {
        "path"      "D:\\SteamLibrary"
        "apps"
        {
            "433340"  "104857600"
        }
    }
}
"#;

    #[test]
    fn parse_libraryfolders() {
        let v = parse(LIBRARYFOLDERS).expect("разбор");
        let folders = v.get("libraryfolders").expect("корень");
        assert_eq!(folders.pairs().expect("карта").len(), 2);

        let first = v.get("libraryfolders").unwrap().get("0").unwrap();
        assert_eq!(
            first.str_field("path"),
            Some(r"C:\Program Files (x86)\Steam")
        );
        let apps = first.get("apps").unwrap();
        assert_eq!(
            apps.get("433340").and_then(VdfValue::as_str),
            Some("104857600")
        );

        let second = v.get("libraryfolders").unwrap().get("1").unwrap();
        assert_eq!(second.str_field("path"), Some(r"D:\SteamLibrary"));
    }

    #[test]
    fn parse_appmanifest() {
        let text = r#"
"AppState"
{
    "appid"      "433340"
    "name"       "Slime Rancher"
    "installdir" "Slime Rancher"
}
"#;
        let v = parse(text).expect("разбор");
        let state = v.get("AppState").unwrap();
        assert_eq!(state.str_field("appid"), Some("433340"));
        assert_eq!(state.str_field("name"), Some("Slime Rancher"));
        assert_eq!(state.str_field("installdir"), Some("Slime Rancher"));
    }

    #[test]
    fn bare_words_comments_and_leading_brace() {
        let v = parse("{ appid 433340 // коммент\n name \"Test Game\" }").expect("разбор");
        assert_eq!(v.str_field("appid"), Some("433340"));
        assert_eq!(v.str_field("name"), Some("Test Game"));
    }

    #[test]
    fn unclosed_quote_is_error() {
        assert!(parse("\"abc").is_err());
    }
}
