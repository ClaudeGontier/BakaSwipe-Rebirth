//! Migration depuis la v1 (Kotlin) sur Android : lecture de
//! `shared_prefs/bakaswipe.xml` (format XML des SharedPreferences) pour garder la session,
//! le Client ID, les filtres et les « Pas vu » (v1.0.x) sans reconnexion.

use crate::config::Config;
use crate::model::DeckMode;
use std::collections::{BTreeSet, HashMap};

#[derive(Debug, Default, PartialEq)]
pub struct SharedPrefs {
    pub strings: HashMap<String, String>,
    pub bools: HashMap<String, bool>,
    pub ints: HashMap<String, i64>,
    pub sets: HashMap<String, BTreeSet<String>>,
}

fn unescape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        rest = &rest[i..];
        let Some(end) = rest.find(';') else { break };
        let ent = &rest[1..end];
        let ch = match ent {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            _ if ent.starts_with("#x") => u32::from_str_radix(&ent[2..], 16).ok().and_then(char::from_u32),
            _ if ent.starts_with('#') => ent[1..].parse().ok().and_then(char::from_u32),
            _ => None,
        };
        match ch {
            Some(c) => {
                out.push(c);
                rest = &rest[end + 1..];
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

fn attr<'a>(tag: &'a str, name: &str) -> Option<&'a str> {
    let key = format!("{name}=\"");
    let start = tag.find(&key)? + key.len();
    let len = tag[start..].find('"')?;
    Some(&tag[start..start + len])
}

/// Parseur minimal du format SharedPreferences (pas un parseur XML général).
pub fn parse_shared_prefs(xml: &str) -> SharedPrefs {
    let mut p = SharedPrefs::default();
    let mut rest = xml;
    while let Some(open) = rest.find('<') {
        rest = &rest[open..];
        let Some(close) = rest.find('>') else { break };
        let tag = &rest[1..close];
        let after = &rest[close + 1..];
        let kind = tag.split(|c: char| c.is_whitespace() || c == '/').next().unwrap_or_default();
        let name = attr(tag, "name").map(unescape);
        match (kind, name) {
            ("string", Some(name)) if !tag.ends_with('/') => {
                let end = after.find("</string>").unwrap_or(after.len());
                p.strings.insert(name, unescape(&after[..end]));
                rest = &after[end..];
                continue;
            }
            ("string", Some(name)) => {
                p.strings.insert(name, String::new());
            }
            ("boolean", Some(name)) => {
                p.bools.insert(name, attr(tag, "value") == Some("true"));
            }
            ("int" | "long", Some(name)) => {
                if let Some(v) = attr(tag, "value").and_then(|v| v.parse().ok()) {
                    p.ints.insert(name, v);
                }
            }
            ("set", Some(name)) => {
                let end = after.find("</set>").unwrap_or(after.len());
                let body = &after[..end];
                let mut items = BTreeSet::new();
                let mut b = body;
                while let Some(s) = b.find("<string>") {
                    let from = s + "<string>".len();
                    let Some(e) = b[from..].find("</string>") else { break };
                    items.insert(unescape(&b[from..from + e]));
                    b = &b[from + e..];
                }
                p.sets.insert(name, items);
                rest = &after[end..];
                continue;
            }
            _ => {}
        }
        rest = after;
    }
    p
}

impl SharedPrefs {
    fn s(&self, k: &str) -> String {
        self.strings.get(k).cloned().unwrap_or_default()
    }

    /// Config v2 équivalente (tokens, Client ID, filtres).
    pub fn to_config(&self, year_max: i32) -> Config {
        let mut c = Config::new(year_max);
        c.client_id = self.s("client_id");
        c.access_token = self.s("access_token");
        c.refresh_token = self.s("refresh_token");
        let f = &mut c.filters;
        if let Some(m) = self.strings.get("mode").and_then(|m| DeckMode::from_key(m)) {
            f.mode = m;
        }
        if let Some(b) = self.bools.get("year_filter") {
            f.year_filter = *b;
        }
        if let Some(y) = self.ints.get("year_min") {
            f.year_min = *y as i32;
        }
        if let Some(y) = self.ints.get("year_max") {
            f.year_max = *y as i32;
        }
        if let Some(t) = self.sets.get("types").filter(|t| !t.is_empty()) {
            f.media_types = t.clone();
        }
        if let Some(b) = self.bools.get("nsfw") {
            f.nsfw = *b;
        }
        if let Some(b) = self.bools.get("english") {
            f.english_titles = *b;
        }
        c
    }

    /// Ancien stockage des « Pas vu » (≤ v1.0.3), JSON.
    pub fn legacy_skipped(&self) -> Option<&str> {
        self.strings.get("skipped").map(String::as_str)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const XML: &str = r#"<?xml version='1.0' encoding='utf-8' standalone='yes' ?>
<map>
    <string name="access_token">eyJ0eXAi.abc&amp;def</string>
    <string name="refresh_token">def502</string>
    <string name="client_id">0123abc</string>
    <string name="pkce_verifier" />
    <string name="mode">RANDOM</string>
    <boolean name="year_filter" value="true" />
    <int name="year_min" value="1995" />
    <int name="year_max" value="2005" />
    <set name="types">
        <string>movie</string>
        <string>ova</string>
    </set>
    <boolean name="nsfw" value="false" />
    <boolean name="english" value="true" />
    <string name="skipped">[{&quot;id&quot;:1,&quot;title&quot;:&quot;L&apos;Attaque &lt;3&quot;}]</string>
</map>
"#;

    #[test]
    fn lit_les_shared_prefs() {
        let p = parse_shared_prefs(XML);
        assert_eq!(p.strings["access_token"], "eyJ0eXAi.abc&def");
        assert_eq!(p.strings["pkce_verifier"], "");
        assert_eq!(p.bools["year_filter"], true);
        assert_eq!(p.ints["year_min"], 1995);
        assert_eq!(p.sets["types"], ["movie".to_string(), "ova".to_string()].into());
        assert_eq!(p.legacy_skipped(), Some(r#"[{"id":1,"title":"L'Attaque <3"}]"#));
    }

    #[test]
    fn convertit_en_config() {
        let c = parse_shared_prefs(XML).to_config(2026);
        assert_eq!(c.access_token, "eyJ0eXAi.abc&def");
        assert_eq!(c.refresh_token, "def502");
        assert_eq!(c.client_id, "0123abc");
        assert_eq!(c.filters.mode, DeckMode::Random);
        assert!(c.filters.year_filter && c.filters.english_titles && !c.filters.nsfw);
        assert_eq!((c.filters.year_min, c.filters.year_max), (1995, 2005));
        assert_eq!(c.filters.media_types.len(), 2);
    }

    #[test]
    fn entites_numeriques_et_vide() {
        assert_eq!(unescape("&#233;t&#xE9; &bogus; &"), "été &bogus; &");
        assert_eq!(parse_shared_prefs("<map></map>"), SharedPrefs::default());
        assert_eq!(parse_shared_prefs("").to_config(2026), Config::new(2026));
    }
}
