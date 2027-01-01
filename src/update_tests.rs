// SPDX-License-Identifier: GPL-3.0-only

//! Made-up releases only. Nothing here goes online.
use super::*;
const WHO: Who = Who { app: "Akari", setup: "Akari-Setup-", version: "2.3.4" };

fn answer(tag: &str, assets: &[(&str, &str)]) -> String {
    let a: Vec<String> = assets.iter().map(|(n, u)| format!(r#"{{"name":"{n}","browser_download_url":"{u}","size":4000000,"uploader":{{"login":"x"}}}}"#)).collect();
    format!(r###"{{"tag_name":"{tag}","name":"Akari {tag}","draft":false,"prerelease":false,"id":12,"html_url":"https://github.com/invictus-1/Akari/releases/tag/{tag}","body":"## What's new\r\n- The list is there at once — \"quick\"\r\n- 始末 😀","assets":[{}]}}"###, a.join(","))
}
const DL: &str = "https://github.com/invictus-1/Akari/releases/download";

#[test]
fn a_made_up_release_is_read() {
    let t = answer("v9.0.0", &[("Akari-Setup-9.0.0.exe", &format!("{DL}/v9.0.0/Akari-Setup-9.0.0.exe")), ("Akari-Setup-9.0.0.exe.sig", &format!("{DL}/v9.0.0/Akari-Setup-9.0.0.exe.sig")), ("Akari-Portable-9.0.0.exe", &format!("{DL}/v9.0.0/Akari-Portable-9.0.0.exe"))]);
    let r = release_of(&WHO, t.as_bytes()).unwrap();
    assert_eq!(r.version, "9.0.0");
    assert!(r.newer(&WHO));
    assert_eq!(r.notes, "## What's new\n- The list is there at once — \"quick\"\n- 始末 😀");
    assert_eq!(r.setup.as_ref().unwrap().0, "Akari-Setup-9.0.0.exe");
    assert!(r.sig.as_ref().unwrap().ends_with(".exe.sig"));
    assert_eq!(r.page, "https://github.com/invictus-1/Akari/releases/tag/v9.0.0");
    // This version itself, and an older one, are nothing new.
    assert!(!release_of(&WHO, answer(&format!("v{}", WHO.version), &[]).as_bytes()).unwrap().newer(&WHO));
    assert!(!release_of(&WHO, answer("v1.0.0", &[]).as_bytes()).unwrap().newer(&WHO));
}
/// A setup from anywhere but Akari's own releases is left out, and a page elsewhere isn't opened.
#[test]
fn downloads_only_from_our_own_releases() {
    for bad in ["https://evil.example/invictus-1/Akari/releases/download/v9/Akari-Setup-9.0.0.exe", "http://github.com/invictus-1/Akari/releases/download/v9/Akari-Setup-9.0.0.exe",
        "https://github.com/someone/Akari/releases/download/v9/Akari-Setup-9.0.0.exe", "https://github.com/invictus-1/Akari/releases/download/v9/../../x/Akari-Setup-9.0.0.exe",
        "https://github.com:8443/invictus-1/Akari/releases/download/v9/Akari-Setup-9.0.0.exe", "https://user@github.com/invictus-1/Akari/releases/download/v9/Akari-Setup-9.0.0.exe",
        "https://github.com/invictus-1/Akari/releases/download/v9/%2e%2e/Akari-Setup-9.0.0.exe", "https://github.com.evil.example/invictus-1/Akari/releases/download/v9/Akari-Setup-9.0.0.exe"] {
        assert!(!download_ok(bad), "{bad}");
        let r = release_of(&WHO, answer("v9.0.0", &[("Akari-Setup-9.0.0.exe", bad)]).as_bytes()).unwrap();
        assert!(r.setup.is_none(), "{bad}");
    }
    assert!(download_ok(&format!("{DL}/v9.0.0/Akari-Setup-9.0.0.exe")));
    let t = answer("v9.0.0", &[]).replace("https://github.com/invictus-1/Akari/releases/tag/v9.0.0", "https://evil.example/");
    assert_eq!(release_of(&WHO, t.as_bytes()).unwrap().page, "https://github.com/invictus-1/Akari/releases/latest");
    for hop in ["https://objects.githubusercontent.com/x", "https://release-assets.githubusercontent.com/x?y=1", "https://api.github.com/repos"] { assert!(hop_ok(hop), "{hop}"); }
    for hop in ["http://objects.githubusercontent.com/x", "https://githubusercontent.com.evil.example/x", "https://evil.example/github.com", "https://xgithub.com/"] { assert!(!hop_ok(hop), "{hop}"); }
}
#[test]
fn odd_answers_are_no_release() {
    for t in ["", "{", "[]", r#"{"tag_name":5}"#, r#"{"tag_name":"v1","body":"\x"}"#, "{\"tag_name\":\"v1\",\"body\":\"a\nb\"}", r#"{"tag_name":"v1"} x"#] { assert!(release_of(&WHO, t.as_bytes()).is_none(), "{t}"); }
    let deep = "[".repeat(10_000);
    assert!(json(deep.as_bytes()).is_none());
    assert_eq!(release_of(&WHO, br#"{"tag_name":"v2.0.0","assets":null,"body":null}"#).unwrap().version, "2.0.0");
}
#[test]
fn versions_compare_as_numbers() {
    assert!(parse("v1.10.0") > parse("1.9.9"));
    assert_eq!(parse("1.2.0-beta"), (1, 2, 0));
    assert_eq!(parse("nonsense"), (0, 0, 0));
    assert!(newer_setup(&WHO, "Akari-Setup-99.0.0.exe"));
    for n in ["99.extra", "99.0.0.1", r"99.0.0-\part", "99.0.0:other", "99.0.0/other"] {
        assert!(!newer_setup(&WHO, &format!("Akari-Setup-{n}.exe")));
    }
    for n in ["Akari-Setup-1.0.0.exe", &format!("Akari-Setup-{}.exe", WHO.version), "Akari-Portable-99.0.0.exe", "Gazou-Setup-99.0.0.exe", "Akari-Setup-99.0.0.exe.sig"] { assert!(!newer_setup(&WHO, n), "{n}"); }
}
/// The real key's other half isn't here, and a real setup would make this file large. So: what isn't signed is refused, whatever it says.
#[test]
fn unsigned_is_refused() {
    assert_eq!(base64("aGVsbG8=").unwrap(), b"hello"); assert_eq!(base64("aGVsbG8hIQ==").unwrap(), b"hello!!"); assert!(base64("a$==").is_none());
    assert!(minisign_verify::PublicKey::decode(KEY).is_ok());
    for sig in [&b"bm9uc2Vuc2U="[..], b"", b"\xff\xff"] { assert_eq!(keep(&WHO, b"setup", sig.to_vec(), "Akari-Setup-99.0.0.exe", &std::env::temp_dir()).unwrap_err(), Fail::Unsigned); }
    let none = Release { version: "99.0.0".into(), ..Release::default() }; assert_eq!(fetch(&WHO, &none, &std::env::temp_dir()).unwrap_err(), Fail::NoSetup);
    let away = Release { setup: Some(("Akari-Setup-99.0.0.exe".into(), "https://evil.example/x".into())), sig: Some("https://evil.example/y".into()), ..none }; assert_eq!(fetch(&WHO, &away, &std::env::temp_dir()).unwrap_err(), Fail::Sent);
}
#[test]
fn once_a_day_at_most() {
    let day = 24 * 3600;
    assert!(due(true, 0, 1_800_000_000));
    assert!(!due(true, 1_800_000_000, 1_800_000_000 + day - 1));
    assert!(due(true, 1_800_000_000, 1_800_000_000 + day));
    assert!(!due(false, 0, 1_800_000_000));
    // The clock went back: asked again rather than never.
    assert!(due(true, 1_900_000_000, 1_800_000_000));
}
#[test]
fn only_old_setups_of_updates_are_swept() {
    use std::{fs, time::Duration};
    let tmp = std::env::temp_dir().join(format!("akari sweep {}", std::process::id()));
    let put = |d: &str, files: &[&str]| { let d = tmp.join(d); fs::create_dir_all(&d).unwrap(); for f in files { fs::write(d.join(f), "x").unwrap(); } };
    put("akari-update-12-0", &["Akari-Setup-1.4.0.exe"]);
    put("akari-update-12-1", &[]);
    let stay = ["akari-update-12-2", "akari-update-12-3", "akari-update-x-0", "akari-update-12", "other"];
    put(stay[0], &["Akari-Setup-1.4.0.exe", "notes.txt"]);
    put(stay[1], &["notes.txt"]);
    for s in &stay[2..] { put(s, &["Akari-Setup-1.4.0.exe"]); }
    sweep(&WHO, &tmp, Duration::from_secs(3600));
    assert_eq!(fs::read_dir(&tmp).unwrap().count(), 7, "all of them are fresh");
    std::thread::sleep(Duration::from_millis(30));
    sweep(&WHO, &tmp, Duration::from_millis(1));
    let mut left: Vec<String> = fs::read_dir(&tmp).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
    left.sort();
    let mut want = stay.map(String::from);
    want.sort();
    assert_eq!(left, want);
    assert!(tmp.join(stay[0]).join("Akari-Setup-1.4.0.exe").exists());
    fs::remove_dir_all(tmp).unwrap();
}

#[test]
fn a_substituted_file_is_never_ready() {
    let fake = Receipt { who: WHO, path: std::env::current_exe().unwrap(), signature: vec![3, 4] };
    assert!(fake.checked().is_none());
    assert!(hold_dirs(std::path::Path::new("relative")).is_err());
}


/// With a real setup of another suite app and its signature beside it: `AKARI_SIGNED=<file>`, by hand. Nothing goes online.
#[test]
#[ignore]
fn the_real_key_is_known_and_another_app_is_refused() {
    let f = std::env::var("AKARI_SIGNED").unwrap();
    let (data, sig) = (std::fs::read(&f).unwrap(), std::fs::read(format!("{f}.sig")).unwrap());
    let name = signed(&data, &sig).unwrap();
    assert!(!newer_setup(&WHO, &name));
    assert_eq!(keep(&WHO, &data, sig.clone(), &name, &std::env::temp_dir()).unwrap_err(), Fail::NotNewer);
    let (app, version) = name.rsplit_once('-').unwrap();
    let theirs = Who { app: "Test", setup: Box::leak(format!("{app}-").into_boxed_str()), version: "0.0.1" };
    assert!(newer_setup(&theirs, &name), "{version}");
    let mut bad = data;
    *bad.last_mut().unwrap() ^= 1;
    assert!(signed(&bad, &sig).is_none());
}
