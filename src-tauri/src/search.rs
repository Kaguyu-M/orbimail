//! Search language: free words (full text) and operators, French or English:
//! de:/from: à:/to: sujet:/subject: corps:/body: compte:/account: dossier:/in: tag: pj: avec:pj
//! est:nonlu|lu|suivi|épinglé avant:/before:2026-01-31 après:/after: plus:5M (size) /regex/
//! `-` in front of a term excludes it. Quotes keep words together.

use rusqlite::types::Value;

#[derive(Debug, Default)]
pub struct Filter {
    /// SQL conditions on `m` (messages), `f` (folders), joined with AND
    pub sql: Vec<String>,
    pub args: Vec<Value>,
    /// applied on subject, sender and body after the query
    pub regex: Vec<(regex::Regex, bool)>,
}

/// Splits on blanks, keeping "quoted parts" and /regular expressions/ together.
fn tokens(s: &str) -> Vec<String> {
    let mut out = vec![];
    let mut cur = String::new();
    let mut quote = false;
    let mut re = false;
    let chars: Vec<char> = s.chars().collect();
    for (i, &c) in chars.iter().enumerate() {
        match c {
            '"' if !re => {
                quote = !quote;
                cur.push(c);
            }
            '/' if !quote && !re && (cur.is_empty() || cur == "-") && chars[i + 1..].contains(&'/') => {
                re = true;
                cur.push(c);
            }
            '/' if re && chars.get(i.wrapping_sub(1)) != Some(&'\\') => {
                re = false;
                cur.push(c);
            }
            c if c.is_whitespace() && !quote && !re => {
                if !cur.is_empty() {
                    out.push(std::mem::take(&mut cur));
                }
            }
            c => cur.push(c),
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

/// "2026-01-31", "31/01/2026", "7j" / "7d" (days ago) → unix time of that day.
fn date(s: &str) -> Option<i64> {
    use chrono::{Local, NaiveDate, TimeZone};
    if let Some(n) = s.strip_suffix(['j', 'd']).and_then(|n| n.parse::<i64>().ok()) {
        return Some(chrono::Utc::now().timestamp() - n * 86400);
    }
    let d = NaiveDate::parse_from_str(s, "%Y-%m-%d").or_else(|_| NaiveDate::parse_from_str(s, "%d/%m/%Y")).ok()?;
    Some(Local.from_local_datetime(&d.and_hms_opt(0, 0, 0)?).earliest()?.timestamp())
}

fn size(s: &str) -> Option<i64> {
    let l = s.to_lowercase();
    let l = l.trim_end_matches(['o', 'b']);
    let (n, k) = match l.chars().last()? {
        'k' => (&l[..l.len() - 1], 1024),
        'm' => (&l[..l.len() - 1], 1024 * 1024),
        'g' => (&l[..l.len() - 1], 1024 * 1024 * 1024),
        _ => (l, 1),
    };
    n.parse::<f64>().ok().map(|v| (v * k as f64) as i64)
}

pub fn like(s: &str) -> Value {
    Value::Text(format!("%{}%", s.replace('\\', "\\\\").replace('%', "\\%").replace('_', "\\_")))
}

pub fn parse(query: &str) -> Filter {
    let mut f = Filter::default();
    let mut words: Vec<String> = vec![];
    for tok in tokens(query) {
        let (neg, t) = match tok.strip_prefix('-') {
            Some(r) if !r.is_empty() => (true, r.to_string()),
            _ => (false, tok),
        };
        let not = if neg { "NOT " } else { "" };
        if t.len() > 2 && t.starts_with('/') && t.ends_with('/') {
            if let Ok(re) = regex::RegexBuilder::new(&t[1..t.len() - 1]).case_insensitive(true).size_limit(1 << 20).build() {
                f.regex.push((re, neg));
            }
            continue;
        }
        let (op, val) = match t.split_once(':') {
            Some((o, v)) if !v.is_empty() => (o.to_lowercase(), v.trim_matches('"').to_string()),
            _ => (String::new(), t.trim_matches('"').to_string()),
        };
        let mut text = |cols: &[&str], v: &str| {
            let c: Vec<String> = cols.iter().map(|c| format!("{c} LIKE ? ESCAPE '\\'")).collect();
            f.sql.push(format!("{not}({})", c.join(" OR ")));
            for _ in cols {
                f.args.push(like(v));
            }
        };
        match op.as_str() {
            "de" | "from" => text(&["m.from_name", "m.from_addr"], &val),
            "à" | "a" | "to" => text(&["m.to_json", "m.cc_json"], &val),
            "sujet" | "objet" | "subject" => text(&["m.subject"], &val),
            "corps" | "body" => text(&["m.text_body"], &val),
            "dossier" | "in" => text(&["f.name", "f.path"], &val),
            "note" => {
                f.sql.push(format!("{not}(IFNULL(x.note,'') LIKE ? ESCAPE '\\')"));
                f.args.push(like(&val));
            }
            "compte" | "account" => {
                f.sql.push(format!("{not}(m.account_id IN (SELECT id FROM accounts WHERE json LIKE ? ESCAPE '\\'))"));
                f.args.push(like(&val));
            }
            "tag" | "étiquette" | "label" => {
                f.sql.push(format!(
                    "{not}EXISTS(SELECT 1 FROM msg_tags mt JOIN tags t ON t.id=mt.tag_id WHERE mt.account_id=m.account_id AND mt.mid=m.mid AND t.name LIKE ? ESCAPE '\\')"
                ));
                f.args.push(like(&val));
            }
            "pj" | "fichier" | "filename" => {
                f.sql.push(format!("{not}EXISTS(SELECT 1 FROM attachments a WHERE a.msg_id=m.id AND a.name LIKE ? ESCAPE '\\')"));
                f.args.push(like(&val));
            }
            "avec" | "has" => match val.to_lowercase().as_str() {
                "pj" | "attachment" | "fichier" => f.sql.push(format!("{not}(m.has_attach=1)")),
                "note" => f.sql.push(format!("{not}(IFNULL(x.note,'')<>'')")),
                "tag" => f.sql.push(format!("{not}EXISTS(SELECT 1 FROM msg_tags mt WHERE mt.account_id=m.account_id AND mt.mid=m.mid)")),
                _ => {}
            },
            "est" | "is" => {
                let c = match val.to_lowercase().as_str() {
                    "nonlu" | "unread" => "m.seen=0",
                    "lu" | "read" => "m.seen=1",
                    "suivi" | "étoile" | "starred" | "flagged" => "m.flagged=1",
                    "répondu" | "repondu" | "answered" => "m.answered=1",
                    "épinglé" | "epingle" | "pinned" => "IFNULL(x.pinned,0)=1",
                    "newsletter" => "m.newsletter=1",
                    _ => continue,
                };
                f.sql.push(format!("{not}({c})"));
            }
            "avant" | "before" | "après" | "apres" | "after" => {
                if let Some(d) = date(&val) {
                    let cmp = if op.starts_with("av") || op == "before" { "<" } else { ">=" };
                    f.sql.push(format!("{not}(m.date {cmp} ?)"));
                    f.args.push(Value::Integer(d));
                }
            }
            "plus" | "larger" | "moins" | "smaller" => {
                if let Some(n) = size(&val) {
                    let cmp = if op == "plus" || op == "larger" { ">" } else { "<" };
                    f.sql.push(format!("{not}(m.size {cmp} ?)"));
                    f.args.push(Value::Integer(n));
                }
            }
            _ => {
                // free text, also "word:word" with an unknown operator
                let w = t.trim_matches('"').replace('"', " ");
                if w.chars().any(char::is_alphanumeric) {
                    if neg {
                        f.sql.push("m.id NOT IN (SELECT rowid FROM fts WHERE fts MATCH ?)".into());
                        f.args.push(Value::Text(format!("\"{w}\"")));
                    } else {
                        words.push(format!("\"{w}\"*"));
                    }
                }
            }
        }
    }
    if !words.is_empty() {
        f.sql.push("m.id IN (SELECT rowid FROM fts WHERE fts MATCH ?)".into());
        f.args.push(Value::Text(words.join(" ")));
    }
    f
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_quotes_and_regex() {
        assert_eq!(tokens(r#"de:"Jean Paul" -spam /a b\/c/ x"#), vec![r#"de:"Jean Paul""#, "-spam", r"/a b\/c/", "x"]);
        // a lone slash is an ordinary word
        assert_eq!(tokens("a/b c"), vec!["a/b", "c"]);
    }

    #[test]
    fn operators() {
        let f = parse("de:marie est:nonlu avec:pj facture");
        assert_eq!(f.sql.len(), 4);
        assert_eq!(f.args.len(), 3);
        assert!(f.sql[1].contains("m.seen=0"));
        let f = parse("-sujet:test plus:2M /fact(ure)?/");
        assert!(f.sql[0].starts_with("NOT "));
        assert_eq!(f.args[1], Value::Integer(2 * 1024 * 1024));
        assert_eq!(f.regex.len(), 1);
    }

    #[test]
    fn hostile_text_stays_a_parameter() {
        let f = parse(r#"x" OR" 1=1 -- sujet:%_"#);
        assert!(f.sql.iter().all(|s| !s.contains("1=1")));
        assert!(f.args.contains(&Value::Text("%\\%\\_%".into())));
    }
}
