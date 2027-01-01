//! Finds every text that goes through `words` and holds the translations against them. After a text was added or changed, the
//! tests here say which language misses it: put it in every `lang/*.json`, and its two English forms in `en.json` if it is counted.
use crate::words::Lang;
use serde_json::{Map, Value};
use std::{collections::BTreeMap, path::Path};

/// A quoted text at the start of `s`.
fn quoted(s: &str) -> Option<String> {
    let mut signs = s.strip_prefix('"')?.chars().peekable();
    let mut out = String::new();
    while let Some(c) = signs.next() {
        match c {
            '"' => return Some(out),
            '\\' => match signs.next()? {
                'n' => out.push('\n'), 't' => out.push('\t'),
                'u' => { let code: String = std::iter::from_fn(|| signs.next_if(|c| c.is_ascii_hexdigit() || "{}".contains(*c))).filter(|c| !"{}".contains(*c)).collect(); out.push(char::from_u32(u32::from_str_radix(&code, 16).ok()?)?); }
                other => out.push(other),
            },
            _ => out.push(c),
        }
    }
    None
}
/// The texts in `tr("…")` and the like, and whether they are counted.
fn calls(code: &str, mut found: impl FnMut(String, bool)) {
    for (name, counted) in [("tr(", false), ("key(", false), ("fill!(", false), ("count!(", true)] {
        for (at, _) in code.match_indices(name) {
            let line = &code[code[..at].rfind('\n').map_or(0, |n| n + 1)..at];
            // Another function that only ends like it, or one that is explained.
            if code[..at].ends_with(|c: char| c.is_alphanumeric() || "_.".contains(c)) || line.trim_start().starts_with("//") || line.trim_end().ends_with("fn") { continue; }
            if let Some(t) = quoted(&code[at + name.len()..]) { found(t, counted); }
        }
    }
}
/// The source files without their tests, and the pages.
fn sources() -> Vec<(String, String)> {
    let mut v = vec![];
    let mut dirs = vec![Path::new(env!("CARGO_MANIFEST_DIR")).join("src")];
    while let Some(d) = dirs.pop() {
        for f in std::fs::read_dir(d).unwrap().flatten() {
            let (p, name) = (f.path(), f.file_name().into_string().unwrap());
            if p.is_dir() {
                dirs.push(p);
            } else if (name.ends_with(".rs") || name.ends_with(".slint")) && !name.ends_with("_test.rs") && !name.ends_with("_tests.rs") && !["words.rs", "words_list.rs"].contains(&&*name) {
                let at = p.strip_prefix(env!("CARGO_MANIFEST_DIR")).unwrap().to_string_lossy().replace('\\', "/");
                v.push((at, std::fs::read_to_string(&p).unwrap().replace("\r\n", "\n")));
            }
        }
    }
    for f in &mut v { if let Some(n) = f.1.find("#[cfg(test)]\nmod tests") { f.1.truncate(n); } }
    v.sort();
    v
}
/// Why a device doesn't start, as the drivers say it: the window shows it, so it is translated there. `{n:04X}` is `{n}` as a key.
fn reasons(code: &str, mut found: impl FnMut(String)) {
    for call in ["Err(\"", "Err(format!(\"", "ok_or(\"", "bail!(\""] {
        for (at, _) in code.match_indices(call) {
            let Some(t) = quoted(&code[at + call.len() - 1..]) else { continue };
            found(t.split('{').enumerate().map(|(i, p)| match p.split_once('}') { Some((name, rest)) if i > 0 => format!("{{{}}}{rest}", name.split(':').next().unwrap()), _ => p.to_string() }).collect());
        }
    }
}
fn used() -> BTreeMap<String, bool> {
    let mut all = BTreeMap::new();
    for (name, code) in sources() {
        if name.ends_with(".slint") {
            for (call, skip) in [("T.s(\"", 4), ("T.f(\"", 4), ("about: \"", 7)] { for (at, _) in code.match_indices(call) { all.insert(quoted(&code[at + skip..]).unwrap(), false); } }
            continue;
        }
        calls(&code, |t, counted| *all.entry(t).or_insert(false) |= counted);
        if name.starts_with("src/lights/") || name == "src/engine.rs" || name == "src/config.rs" { reasons(&code, |t| { all.insert(t, false); }); }
    }
    // These are lists of their own, translated where they are shown. The eight themes keep their Japanese names.
    for p in crate::problem_list::Problem::ALL { let (a, b, c) = p.words(); for t in [a, b, c] { all.insert(t.into(), false); } }
    for k in crate::effects::Kind::ALL { all.insert(k.about().into(), false); if !k.is_theme() { all.insert(k.label().into(), false); } }
    all
}
fn table(l: Lang) -> Map<String, Value> { serde_json::from_str(&std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("lang/{}.json", l.tag()))).unwrap()).unwrap() }
/// `{n}` and the like, in order.
fn places(t: &str) -> Vec<&str> { let mut v: Vec<_> = t.split('{').skip(1).filter_map(|p| p.split_once('}')).map(|p| p.0).collect(); v.sort_unstable(); v.dedup(); v }
/// What is wrong in one language's texts.
fn faults(l: Lang, table: &Map<String, Value>, used: &BTreeMap<String, bool>) -> Vec<String> {
    let mut wrong = vec![];
    for (key, value) in table {
        let mut say = |what: &str| wrong.push(format!("{}: {key:?} {what}", l.tag()));
        let Some(counted) = used.get(key) else { say("isn't used anywhere"); continue };
        let forms: Vec<&str> = match value {
            Value::String(s) if !counted => vec![s],
            Value::Array(a) if *counted && a.len() == l.forms() => a.iter().filter_map(Value::as_str).collect(),
            _ => { say(&if *counted { format!("needs {} forms", l.forms()) } else { "needs one text".into() }); continue; }
        };
        if forms.is_empty() || forms.iter().any(|f| f.trim().is_empty()) { say("is empty"); }
        for f in forms {
            let (want, mut has) = (places(key), places(f));
            // "One word" may leave out the number.
            if *counted && !has.contains(&"n") { has.push("n"); has.sort_unstable(); }
            if want != has { say(&format!("has other places in {f:?}")); }
            if f.contains("||") { say("still has the hint"); }
        }
    }
    wrong
}

#[test]
fn translations_fit_what_is_used() {
    let used = used();
    assert!(used.len() > 200, "only {} texts found", used.len());
    let mut wrong: Vec<String> = Lang::ALL.iter().flat_map(|l| faults(*l, &table(*l), &used)).collect();
    let english = table(Lang::En);
    wrong.extend(used.iter().filter(|(k, c)| **c && !english.contains_key(*k)).map(|k| format!("en: {:?} has no forms", k.0)));
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}
#[test]
fn nothing_is_left_in_english() {
    let used = used();
    let left: Vec<_> = Lang::ALL.iter().filter(|l| **l != Lang::En).flat_map(|l| { let t = table(*l); used.keys().filter(|k| !t.contains_key(*k)).map(|k| format!("{}: {k:?}", l.tag())).collect::<Vec<_>>() }).collect();
    assert!(left.is_empty(), "{} left\n{}", left.len(), left.join("\n"));
}
/// What stands on the pages goes through `T.s` or `T.f`.
#[test]
fn nothing_is_said_past_it() {
    let mut wrong = vec![];
    for (name, code) in sources().into_iter().filter(|f| f.0.ends_with(".slint")) {
        for (i, line) in code.lines().enumerate().filter(|l| !l.1.trim_start().starts_with("//")) {
            for (at, _) in line.match_indices('"') {
                let text = line[at + 1..].split('"').next().unwrap();
                if line[..at].matches('"').count() % 2 == 1 || ["T.s(", "T.f(", "about: ", "name: ", "title: ", "font: ", "mono: ", "commands: ", "import ", "from "].iter().any(|b| line[..at].ends_with(b)) { continue; }
                if text.split(|c: char| !c.is_ascii_alphabetic()).any(|w| w.len() > 3) && !text.starts_with("Akari") && !text.starts_with('%') { wrong.push(format!("{name} {}: {text}", i + 1)); }
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}
#[test]
fn faults_are_seen() {
    let used: BTreeMap<String, bool> = [("Save {file}", false), ("{n} pages", true), ("Open", false)].map(|(k, c)| (k.to_string(), c)).into();
    let count = |l, s: &str| faults(l, &serde_json::from_str(s).unwrap(), &used).len();
    assert_eq!(count(Lang::De, r#"{ "Open": "Öffnen", "Save {file}": "{file} speichern", "{n} pages": ["Eine Seite", "{n} Seiten"] }"#), 0);
    assert_eq!(count(Lang::De, r#"{ "Open": "", "Save {file}": "{name} speichern", "{n} pages": ["{n} Seiten"], "Gone": "Weg" }"#), 4);
    assert_eq!(count(Lang::Ru, r#"{ "{n} pages": ["{n} a", "{n} b", "{n} c"] }"#) + count(Lang::Ja, r#"{ "{n} pages": ["{n} a"] }"#), 0);
}
/// Not a test: writes every text to a file, for whoever translates.
#[test]
#[ignore = "writes the list of texts"]
fn write_the_list() { std::fs::write(std::env::var_os("AKARI_TEXTS").unwrap(), serde_json::to_string_pretty(&used()).unwrap()).unwrap(); }
