//! Received HTML made safe to show: scripts and forms removed, remote images replaced (they
//! tell the sender that the message was read), tracking pixels never loaded.
//! The interface then shows it in a sandboxed frame without scripts.

use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;

use regex::{Regex, RegexBuilder};

const EMPTY: &str = "data:image/gif;base64,R0lGODlhAQABAAAAACH5BAEKAAEALAAAAAABAAEAAAICTAEAOw==";

fn re(p: &str) -> Regex {
    RegexBuilder::new(p).case_insensitive(true).dot_matches_new_line(true).build().expect("constant pattern")
}
static IMG: LazyLock<Regex> = LazyLock::new(|| re(r"<img\b[^>]*>"));
static SRC: LazyLock<Regex> = LazyLock::new(|| re(r#"\bsrc\s*=\s*(?:"([^"]*)"|'([^']*)'|([^\s>]+))"#));
static DIM: LazyLock<Regex> = LazyLock::new(|| re(r#"(?:\s|["';])(?:width|height)\s*[=:]\s*["']?\s*([0-9.]+)\s*(%?)"#));
static HIDDEN: LazyLock<Regex> = LazyLock::new(|| re(r"display\s*:\s*none|visibility\s*:\s*hidden|opacity\s*:\s*0\s*[;\x22']"));
static CSS_URL: LazyLock<Regex> = LazyLock::new(|| re(r#"url\(\s*(?:&quot;|["'])?\s*((?:https?:)?//[^)"'&]+(?:&amp;[^)"'&]+)*)\s*(?:&quot;|["'])?\s*\)"#));
static CSS_IMPORT: LazyLock<Regex> = LazyLock::new(|| re(r"@import[^;]*;?"));

/// Known open-tracking addresses (host, or host + path start).
const TRACKERS: &[&str] = &[
    "mailtrack.io", "mltrk.io", "list-manage.com/track", "sendgrid.net/wf/open", "/wf/open?", "hubspotemail.net", "hs-analytics", "t.hubspot",
    "mailchimp.com/track", "mandrillapp.com/track", "mailgun.org/o/", "/o/ey", "pixel.", "open.convertkit", "getnotify.com", "yesware.com",
    "bananatag", "streak.com", "superhuman.com", "doubleclick.net", "google-analytics.com", "facebook.com/tr", "/track/open", "/open.aspx",
    "/trk?", "sendinblue.com/tr/op", "brevo.com/tr/op", "/tr/op/", "cmail19.com/t/", "cmail20.com/t/", "createsend", "klaviyomail.com/o/", "emltrk.com",
];

fn decode(u: &str) -> String {
    u.trim().replace("&amp;", "&")
}

fn absolute(u: &str) -> Option<String> {
    let u = decode(u);
    let l = u.to_lowercase();
    if l.starts_with("http://") || l.starts_with("https://") {
        Some(u)
    } else if l.starts_with("//") {
        Some(format!("https:{u}"))
    } else {
        None
    }
}

/// Remote addresses of the images of a message: (to show on demand, tracking pixels).
pub fn remote_images(html: &str) -> (Vec<String>, Vec<String>) {
    let mut show: Vec<String> = vec![];
    let mut track: Vec<String> = vec![];
    for tag in IMG.find_iter(html) {
        let t = tag.as_str();
        let Some(c) = SRC.captures(t) else { continue };
        let Some(url) = c.get(1).or(c.get(2)).or(c.get(3)).and_then(|m| absolute(m.as_str())) else { continue };
        let tiny = DIM.captures_iter(t).any(|d| d[2].is_empty() && d[1].parse::<f32>().is_ok_and(|v| v <= 2.0));
        let low = url.to_lowercase();
        if tiny || HIDDEN.is_match(t) || TRACKERS.iter().any(|p| low.contains(p)) {
            track.push(url);
        } else {
            show.push(url);
        }
    }
    for c in CSS_URL.captures_iter(&CSS_IMPORT.replace_all(html, "")) {
        if let Some(u) = absolute(&c[1]) {
            show.push(u);
        }
    }
    let uniq = |v: Vec<String>| {
        let mut s = HashSet::new();
        v.into_iter().filter(|u| s.insert(u.clone())).collect::<Vec<_>>()
    };
    let track = uniq(track);
    let show = uniq(show).into_iter().filter(|u| !track.contains(u)).collect();
    (show, track)
}

/// `images`: address or "cid:…" → data: address. Anything else remote becomes an empty image.
pub fn clean(html: &str, images: &HashMap<String, String>) -> String {
    let css = |s: &str| -> String {
        CSS_URL
            .replace_all(s, |c: &regex::Captures| {
                let d = absolute(&c[1]).and_then(|u| images.get(&u).cloned()).unwrap_or_else(|| EMPTY.into());
                format!("url({d})")
            })
            .to_string()
    };
    let pre = CSS_IMPORT.replace_all(html, "");
    let pre = css(&pre);
    let map = images.clone();
    let mut b = ammonia::Builder::default();
    b.add_tags(["style", "font", "center", "u", "big", "tt", "section", "article", "main", "header", "footer", "label"])
        .rm_clean_content_tags(["style"])
        .add_generic_attributes([
            "style", "align", "valign", "bgcolor", "color", "width", "height", "class", "dir", "border", "cellpadding", "cellspacing", "background", "face",
            "size", "role", "id",
        ])
        .add_url_schemes(["data", "cid", "mailto", "tel"])
        .link_rel(Some("noopener noreferrer"))
        .attribute_filter(move |el, attr, v| match (el, attr) {
            ("img", "src") | (_, "background") => {
                let d = decode(v);
                if d.to_lowercase().starts_with("data:image/") {
                    return Some(v.into());
                }
                let key = absolute(&d).unwrap_or(d);
                Some(Cow::Owned(map.get(&key).cloned().unwrap_or_else(|| EMPTY.into())))
            }
            ("img", "srcset") => None,
            ("a", "href") => {
                let l = v.trim().to_lowercase();
                (["http://", "https://", "mailto:", "tel:", "#"].iter().any(|p| l.starts_with(p))).then(|| v.into())
            }
            (_, "src" | "href" | "cite") => None,
            _ => Some(v.into()),
        });
    b.clean(&pre).to_string()
}

/// Plain text shown as HTML: links made clickable, quoted lines marked.
pub fn text_to_html(text: &str) -> String {
    static URL: LazyLock<Regex> = LazyLock::new(|| re(r#"\b(https?://[^\s<>"]+[^\s<>".,;:!?)\]'])"#));
    let mut out = String::from("<div style=\"white-space:pre-wrap;font-family:inherit\">");
    for line in text.lines() {
        let e = ammonia_escape(line);
        let l = URL.replace_all(&e, "<a href=\"$1\">$1</a>");
        if line.starts_with('>') {
            out.push_str(&format!("<span style=\"color:#7a7364\">{l}</span>\n"));
        } else {
            out.push_str(&l);
            out.push('\n');
        }
    }
    out.push_str("</div>");
    out
}

pub fn ammonia_escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

/// Address allowed for a remote image: public hosts only, so that a message cannot make the
/// computer call machines of the local network.
fn public(ip: std::net::IpAddr) -> bool {
    match ip {
        std::net::IpAddr::V4(v) => {
            let o = v.octets();
            !(v.is_private() || v.is_loopback() || v.is_link_local() || v.is_unspecified() || v.is_broadcast() || v.is_multicast() || o[0] == 100 && (64..128).contains(&o[1]) || o[0] == 0)
        }
        std::net::IpAddr::V6(v) => match v.to_ipv4_mapped() {
            Some(v4) => public(v4.into()),
            None => !(v.is_loopback() || v.is_unspecified() || v.is_multicast() || (v.segments()[0] & 0xfe00) == 0xfc00 || (v.segments()[0] & 0xffc0) == 0xfe80),
        },
    }
}

/// Resolver that only gives public addresses: checked at connection time, for redirections too.
struct PublicDns;
impl reqwest::dns::Resolve for PublicDns {
    fn resolve(&self, name: reqwest::dns::Name) -> reqwest::dns::Resolving {
        Box::pin(async move {
            let found: Vec<std::net::SocketAddr> = tokio::net::lookup_host((name.as_str(), 0)).await?.filter(|a| public(a.ip())).collect();
            if found.is_empty() {
                return Err("private address".into());
            }
            Ok(Box::new(found.into_iter()) as reqwest::dns::Addrs)
        })
    }
}

fn literal_private(u: &url::Url) -> bool {
    match u.host() {
        Some(url::Host::Ipv4(i)) => !public(i.into()),
        Some(url::Host::Ipv6(i)) => !public(i.into()),
        Some(url::Host::Domain(_)) => false,
        None => true,
    }
}

/// Downloads the images of a message, without cookies nor referrer.
pub async fn fetch_images(urls: &[String]) -> HashMap<String, String> {
    use base64::Engine as _;
    use futures_util::StreamExt;
    let Ok(client) = reqwest::Client::builder()
        .user_agent("Mozilla/5.0")
        .timeout(std::time::Duration::from_secs(15))
        .dns_resolver(std::sync::Arc::new(PublicDns))
        .redirect(reqwest::redirect::Policy::custom(|a| if a.previous().len() > 5 || literal_private(a.url()) { a.stop() } else { a.follow() }))
        .build()
    else {
        return HashMap::new();
    };
    let one = |u: String| {
        let client = client.clone();
        async move {
            if literal_private(&url::Url::parse(&u).ok()?) {
                return None;
            }
            let mut r = client.get(&u).send().await.ok()?;
            let mime = r.headers().get("content-type")?.to_str().ok()?.split(';').next()?.trim().to_lowercase();
            if !r.status().is_success() || !mime.starts_with("image/") {
                return None;
            }
            let mut data = vec![];
            while let Some(c) = r.chunk().await.ok()? {
                data.extend_from_slice(&c);
                if data.len() > 8 << 20 {
                    return None;
                }
            }
            Some((u, format!("data:{mime};base64,{}", base64::engine::general_purpose::STANDARD.encode(data))))
        }
    };
    futures_util::stream::iter(urls.iter().take(150).cloned().map(one)).buffer_unordered(8).filter_map(|x| async { x }).collect().await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn active_content_is_removed() {
        let h = clean(
            r#"<script>alert(1)</script><p onclick="x()" style="color:red">ok</p><a href="javascript:x()">l</a><iframe src="https://a"></iframe><form action="https://a"><input></form><svg onload=x()></svg><object data="x"></object><meta http-equiv=refresh content="0;url=//a">"#,
            &HashMap::new(),
        );
        for bad in ["script", "onclick", "javascript", "iframe", "<form", "<input", "onload", "<object", "<meta"] {
            assert!(!h.contains(bad), "{bad} in {h}");
        }
        assert!(h.contains("color:red"));
    }

    #[test]
    fn remote_content_is_blocked_then_shown_on_demand() {
        let src = r#"<style>@import url(https://a.fr/x.css); td{background:url('https://a.fr/bg.png')}</style>
            <img src="https://a.fr/logo.png?a=1&amp;b=2" width="200"><img src='//b.fr/i.png'><img src="cid:photo">
            <table background="https://a.fr/t.png"><tr><td style="background-image:url(https://a.fr/cell.png)">x</td></tr></table>"#;
        let (show, track) = remote_images(src);
        assert_eq!(show, ["https://a.fr/logo.png?a=1&b=2", "https://b.fr/i.png", "https://a.fr/bg.png", "https://a.fr/cell.png"]);
        assert!(track.is_empty());
        let h = clean(src, &HashMap::new());
        assert!(!h.contains("a.fr") && !h.contains("b.fr"), "{h}");
        let mut m = HashMap::new();
        m.insert("https://a.fr/logo.png?a=1&b=2".to_string(), "data:image/png;base64,AAA".to_string());
        m.insert("cid:photo".to_string(), "data:image/png;base64,BBB".to_string());
        let h = clean(src, &m);
        assert!(h.contains("AAA") && h.contains("BBB"));
    }

    #[test]
    fn tracking_pixels_are_recognised() {
        let (show, track) = remote_images(
            r#"<img src="https://x.fr/p.gif" width="1" height="1"><img src="https://x.fr/q.gif" style="display:none"><img src="https://u1.ct.sendgrid.net/wf/open?upn=1"><img src="https://x.fr/ok.jpg" width="100%">"#,
        );
        assert_eq!((show.len(), track.len()), (1, 3));
    }

    #[test]
    fn local_network_is_never_called() {
        for ip in ["127.0.0.1", "192.168.0.1", "10.0.0.1", "169.254.169.254", "100.64.0.1", "::1", "fe80::1", "fd00::1", "::ffff:192.168.0.1"] {
            assert!(!public(ip.parse().unwrap()), "{ip}");
        }
        assert!(public("1.1.1.1".parse().unwrap()));
        assert!(literal_private(&url::Url::parse("http://2130706433/").unwrap()));
    }
}
