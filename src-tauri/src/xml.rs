//! Small XML tree (names without their namespace prefix), enough for WebDAV and autoconfig.

use quick_xml::Reader;
use quick_xml::events::Event;

use crate::error::{AppError, AppResult};

#[derive(Debug, Default, Clone)]
pub struct Node {
    pub name: String,
    pub attrs: Vec<(String, String)>,
    pub text: String,
    pub children: Vec<Node>,
}

impl Node {
    pub fn attr(&self, n: &str) -> &str {
        self.attrs.iter().find(|(k, _)| k == n).map(|(_, v)| v.as_str()).unwrap_or_default()
    }
    pub fn child(&self, n: &str) -> Option<&Node> {
        self.children.iter().find(|c| c.name == n)
    }
    pub fn child_text(&self, n: &str) -> String {
        self.child(n).map(|c| c.text.trim().to_string()).unwrap_or_default()
    }
    /// Every descendant with this name.
    pub fn all(&self, n: &str) -> Vec<&Node> {
        let mut v = vec![];
        for c in &self.children {
            if c.name == n {
                v.push(c);
            }
            v.extend(c.all(n));
        }
        v
    }
    pub fn first(&self, n: &str) -> Option<&Node> {
        self.all(n).into_iter().next()
    }
}

fn err(e: impl std::fmt::Display) -> AppError {
    AppError::Net(format!("XML: {e}"))
}

pub fn parse(s: &str) -> AppResult<Node> {
    let mut r = Reader::from_str(s);
    let mut stack = vec![Node::default()];
    let open = |e: &quick_xml::events::BytesStart| -> Node {
        Node {
            name: String::from_utf8_lossy(e.local_name().as_ref()).into_owned(),
            attrs: e
                .attributes()
                .flatten()
                .map(|a| (String::from_utf8_lossy(a.key.local_name().as_ref()).into_owned(), a.unescape_value().map(|v| v.into_owned()).unwrap_or_default()))
                .collect(),
            ..Default::default()
        }
    };
    loop {
        match r.read_event().map_err(err)? {
            Event::Start(e) => {
                if stack.len() > 100 {
                    return Err(err("depth"));
                }
                stack.push(open(&e));
            }
            Event::Empty(e) => {
                let n = open(&e);
                stack.last_mut().ok_or_else(|| err("end"))?.children.push(n);
            }
            Event::End(_) => {
                let n = stack.pop().ok_or_else(|| err("end"))?;
                stack.last_mut().ok_or_else(|| err("end"))?.children.push(n);
            }
            Event::Text(t) => stack.last_mut().ok_or_else(|| err("end"))?.text.push_str(&t.decode().map_err(err)?),
            Event::CData(t) => stack.last_mut().ok_or_else(|| err("end"))?.text.push_str(&String::from_utf8_lossy(&t)),
            // entities come as separate events: &amp; &#13; …
            Event::GeneralRef(g) => {
                let name = g.decode().map_err(err)?.into_owned();
                let c = match name.as_str() {
                    "amp" => Some('&'),
                    "lt" => Some('<'),
                    "gt" => Some('>'),
                    "quot" => Some('"'),
                    "apos" => Some('\''),
                    _ => g.resolve_char_ref().ok().flatten(),
                };
                if let (Some(c), Some(n)) = (c, stack.last_mut()) {
                    n.text.push(c);
                }
            }
            Event::Eof => break,
            _ => {}
        }
    }
    if stack.len() != 1 {
        return Err(err("unclosed"));
    }
    Ok(stack.remove(0))
}

pub fn esc(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

#[test]
fn tree() {
    let n = parse("<D:a xmlns:D='DAV:' b='1 &amp; 2'><D:c>x &lt;y&gt;&#10;z</D:c><e/><![CDATA[<k>]]></D:a>").unwrap();
    let a = n.child("a").unwrap();
    assert_eq!((a.attr("b"), a.child_text("c").as_str(), a.text.as_str()), ("1 & 2", "x <y>\nz", "<k>"));
    assert!(a.child("e").is_some());
    assert!(parse("<a><b></a>").is_err());
}
