// SPDX-License-Identifier: GPL-3.0-or-later
//! M7.4 storage/network tests: SharedPreferences XML persistence, sandboxed
//! files, JSON parsing/serialization, and the loopback HTTP client.

use minidex_runtime::storage::{
    http_get, AppDirs, HttpClient, HttpRequest, JsonNumber, JsonValue, PrefValue, Sandbox,
    SharedPreferences, StorageError,
};
use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

static TEMP_COUNTER: AtomicUsize = AtomicUsize::new(0);

fn temp_dir(tag: &str) -> PathBuf {
    let n = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!(
        "minidex-m7-storage-{}-{tag}-{n}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

#[derive(Debug)]
struct CapturedRequest {
    method: String,
    target: String,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
}

impl CapturedRequest {
    fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }
}

fn read_request(stream: &TcpStream) -> CapturedRequest {
    let mut reader = BufReader::new(stream.try_clone().unwrap());
    let mut lines = Vec::new();
    loop {
        let mut line = String::new();
        let n = reader.read_line(&mut line).unwrap();
        if n == 0 {
            panic!("client closed connection before finishing request headers");
        }
        let trimmed = line.trim_end_matches(['\r', '\n']).to_string();
        if trimmed.is_empty() {
            break;
        }
        lines.push(trimmed);
    }
    let mut first = lines[0].split_whitespace();
    let method = first.next().expect("method").to_string();
    let target = first.next().expect("target").to_string();
    let mut headers = Vec::new();
    for line in &lines[1..] {
        let (k, v) = line.split_once(':').expect("header colon");
        headers.push((k.trim().to_ascii_lowercase(), v.trim().to_string()));
    }
    let content_length = headers
        .iter()
        .find(|(k, _)| k == "content-length")
        .and_then(|(_, v)| v.parse::<usize>().ok())
        .unwrap_or(0);
    let mut body = vec![0u8; content_length];
    if content_length > 0 {
        reader.read_exact(&mut body).unwrap();
    }
    CapturedRequest {
        method,
        target,
        headers,
        body,
    }
}

fn spawn_server(response: Vec<u8>) -> (String, mpsc::Receiver<CapturedRequest>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        let (stream, _) = listener.accept().unwrap();
        let req = read_request(&stream);
        let _ = tx.send(req);
        let mut stream = stream;
        let _ = stream.write_all(&response);
        let _ = stream.flush();
    });
    (format!("http://{addr}"), rx)
}

fn spawn_piece_server(
    pieces: Vec<Vec<u8>>,
    gap: Duration,
) -> (String, mpsc::Receiver<CapturedRequest>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        let (stream, _) = listener.accept().unwrap();
        let req = read_request(&stream);
        let _ = tx.send(req);
        let mut stream = stream;
        for piece in pieces {
            if stream.write_all(&piece).is_err() {
                return;
            }
            let _ = stream.flush();
            thread::sleep(gap);
        }
    });
    (format!("http://{addr}"), rx)
}

// ---------------------------------------------------------------------------
// SharedPreferences
// ---------------------------------------------------------------------------

#[test]
fn prefs_xml_roundtrip_in_memory_and_file() {
    let dir = temp_dir("prefs");
    let file = dir.join("nested").join("demo_prefs.xml");

    let mut prefs = SharedPreferences::open(&file).unwrap();
    assert!(prefs.is_empty());
    assert!(
        !file.exists(),
        "open must not create the file before commit"
    );

    prefs.put_string("name", "héllo <world> & \"friends\"");
    prefs.put_int("count", -42);
    prefs.put_long("big", 9_000_000_000i64);
    prefs.put_float("ratio", 2.5);
    prefs.put_bool("enabled", true);
    prefs.put_bool("disabled", false);
    assert_eq!(
        prefs.get_string("name"),
        Some("héllo <world> & \"friends\"")
    );
    assert_eq!(prefs.get_int("count"), Some(-42));
    assert_eq!(prefs.get_long("big"), Some(9_000_000_000));
    assert_eq!(prefs.get_float("ratio"), Some(2.5));
    assert_eq!(prefs.get_bool("enabled"), Some(true));
    assert_eq!(prefs.get_bool("disabled"), Some(false));
    assert!(prefs.contains("name"));
    assert!(!prefs.contains("missing"));
    assert_eq!(prefs.get_int("name"), None, "types must not coerce");
    assert_eq!(prefs.get_long("count"), None, "int and long stay distinct");
    assert_eq!(prefs.get_all().len(), 6);
    assert_eq!(prefs.get_string_or("missing", "fallback"), "fallback");
    assert_eq!(prefs.get_int_or("missing", 7), 7);
    assert_eq!(prefs.get_long_or("missing", 8), 8);
    assert_eq!(prefs.get_float_or("missing", 1.5), 1.5);
    assert_eq!(prefs.get_bool_or("missing", true), true);

    // XML shape: declaration, map root, typed elements, escaping.
    let xml = prefs.to_xml();
    assert!(xml.starts_with("<?xml version='1.0' encoding='utf-8' standalone='yes' ?>"));
    assert!(xml.contains("<map>"));
    assert!(xml.contains("<int name=\"count\" value=\"-42\" />"));
    assert!(xml.contains("<long name=\"big\" value=\"9000000000\" />"));
    assert!(xml.contains("<float name=\"ratio\" value=\"2.5\" />"));
    assert!(xml.contains("<boolean name=\"enabled\" value=\"true\" />"));
    assert!(xml.contains("<boolean name=\"disabled\" value=\"false\" />"));
    assert!(xml.contains("&lt;world&gt; &amp; \"friends\""));

    // In-memory XML roundtrip.
    let parsed = SharedPreferences::from_xml(&xml).unwrap();
    assert_eq!(parsed.get_all(), prefs.get_all());

    // commit writes atomically and leaves no temp files behind.
    prefs.commit().unwrap();
    assert!(file.exists());
    let left: Vec<String> = fs::read_dir(file.parent().unwrap())
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(
        left,
        vec![file.file_name().unwrap().to_string_lossy().into_owned()],
        "atomic write must not leave temp files"
    );
    assert_eq!(fs::read_to_string(&file).unwrap(), xml);

    let reopened = SharedPreferences::open(&file).unwrap();
    assert_eq!(reopened.get_all(), prefs.get_all());
    assert_eq!(reopened.path(), Some(file.as_path()));

    // remove + apply persists.
    let mut prefs = reopened;
    assert_eq!(prefs.remove("count"), Some(PrefValue::Int(-42)));
    assert_eq!(prefs.remove("count"), None);
    prefs.apply().unwrap();
    let reloaded = SharedPreferences::open(&file).unwrap();
    assert!(!reloaded.contains("count"));
    assert_eq!(
        reloaded.get_string("name"),
        Some("héllo <world> & \"friends\"")
    );

    // clear + commit persists an empty map.
    let mut prefs = reloaded;
    prefs.clear();
    assert!(prefs.is_empty());
    prefs.commit().unwrap();
    let empty = SharedPreferences::open(&file).unwrap();
    assert!(empty.is_empty());
    assert!(empty.get_all().is_empty());

    // In-memory stores commit as a no-op.
    let mem = SharedPreferences::in_memory();
    assert!(mem.commit().is_ok());
    assert!(mem.path().is_none());

    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn prefs_parses_android_xml_entities_and_types() {
    let xml = r#"<?xml version='1.0' encoding='utf-8' standalone='yes' ?>
<map>
    <string name="greeting">a &lt; b &amp; c &quot;d&quot; &#x2713; &#65;</string>
    <string name="empty"></string>
    <string name="selfclose" />
    <int name="i" value="7" />
    <long name="l" value="-9000000000" />
    <float name="f" value="1.25" />
    <boolean name="b" value="false" />
</map>
"#;
    let prefs = SharedPreferences::from_xml(xml).unwrap();
    assert_eq!(
        prefs.get_string("greeting"),
        Some("a < b & c \"d\" \u{2713} A")
    );
    assert_eq!(prefs.get_string("empty"), Some(""));
    assert_eq!(prefs.get_string("selfclose"), Some(""));
    assert_eq!(prefs.get_int("i"), Some(7));
    assert_eq!(prefs.get_long("l"), Some(-9_000_000_000));
    assert_eq!(prefs.get_float("f"), Some(1.25));
    assert_eq!(prefs.get_bool("b"), Some(false));

    // Unknown elements such as <set> are skipped without failing the load.
    let with_set =
        "<map><set name=\"tags\"><string>a</string></set><int name=\"n\" value=\"1\" /></map>";
    let prefs = SharedPreferences::from_xml(with_set).unwrap();
    assert_eq!(prefs.get_int("n"), Some(1));
    assert!(!prefs.contains("tags"));

    // Values written with escaped entity text survive a roundtrip.
    let mut prefs = SharedPreferences::in_memory();
    prefs.put_string("k&<>\"'", "x < y & z");
    let back = SharedPreferences::from_xml(&prefs.to_xml()).unwrap();
    assert_eq!(back.get_string("k&<>\"'"), Some("x < y & z"));

    for bad in [
        "<map><int name=\"x\" value=\"abc\" /></map>",
        "<map><boolean name=\"x\" value=\"yes\" /></map>",
        "<map><string name=\"x\">unterminated",
        "<notmap></notmap>",
        "<map><int value=\"1\" /></map>",
        "<map><int name=\"x\" value=\"1\" />",
        "garbage",
    ] {
        assert!(
            matches!(
                SharedPreferences::from_xml(bad),
                Err(StorageError::InvalidData(_))
            ),
            "expected InvalidData for {bad:?}"
        );
    }

    // A file with broken XML fails to open with InvalidData.
    let dir = temp_dir("prefs-bad");
    let bad_file = dir.join("broken.xml");
    fs::write(&bad_file, "<map><int name=\"x\" value=\"oops\" /></map>").unwrap();
    assert!(matches!(
        SharedPreferences::open(&bad_file),
        Err(StorageError::InvalidData(_))
    ));
    fs::remove_dir_all(&dir).unwrap();
}

// ---------------------------------------------------------------------------
// Sandboxed files
// ---------------------------------------------------------------------------

#[test]
fn sandbox_files_read_write_append_delete_and_list() {
    let dir = temp_dir("sandbox");
    let root = dir.join("files");
    let sb = Sandbox::new(&root);
    assert!(!sb.exists("a.txt"));

    sb.write_string("notes/a.txt", "hello").unwrap();
    assert!(sb.exists("notes/a.txt"));
    assert!(sb.is_file("notes/a.txt"));
    assert!(sb.is_dir("notes"));
    assert_eq!(sb.read_to_string("notes/a.txt").unwrap(), "hello");
    assert_eq!(sb.read("notes/a.txt").unwrap(), b"hello");
    assert_eq!(sb.size("notes/a.txt").unwrap(), 5);

    sb.append("notes/a.txt", " world").unwrap();
    assert_eq!(sb.read_to_string("notes/a.txt").unwrap(), "hello world");

    sb.write("notes/b.bin", [0u8, 1, 2, 255]).unwrap();
    assert_eq!(sb.read("notes/b.bin").unwrap(), vec![0, 1, 2, 255]);
    assert_eq!(
        sb.list("notes").unwrap(),
        vec!["a.txt".to_string(), "b.bin".to_string()]
    );
    assert_eq!(sb.list("").unwrap(), vec!["notes".to_string()]);

    sb.mkdir("cache/deep/dir").unwrap();
    assert!(sb.is_dir("cache/deep/dir"));
    assert_eq!(sb.list("cache").unwrap(), vec!["deep".to_string()]);

    // `.` segments are normalized; files land under the sandbox root.
    sb.write_string("notes/./c.txt", "c").unwrap();
    assert_eq!(sb.read_to_string("notes/c.txt").unwrap(), "c");
    assert_eq!(
        sb.resolve("notes/a.txt").unwrap(),
        root.join("notes").join("a.txt")
    );

    assert!(sb.delete("notes/b.bin").unwrap());
    assert!(!sb.delete("notes/b.bin").unwrap());
    assert!(sb.delete("cache").unwrap(), "directory delete is recursive");
    assert!(!sb.exists("cache"));
    assert!(matches!(
        sb.delete(""),
        Err(StorageError::InvalidPath(_))
    ));
    assert!(matches!(sb.read("missing.txt"), Err(StorageError::Io(_))));
    assert!(matches!(sb.list("missing"), Err(StorageError::Io(_))));

    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn sandbox_rejects_traversal_and_absolute_paths() {
    let dir = temp_dir("traversal");
    let root = dir.join("sandbox");
    let sb = Sandbox::new(&root);
    let outside = dir.join("outside.txt");

    for bad in [
        "../outside.txt",
        "..\\outside.txt",
        "sub/../../outside.txt",
        "/absolute.txt",
        "\\absolute.txt",
        "C:\\Windows\\evil.txt",
        "sub/..",
        "nested/../../../../etc/passwd",
        "bad\0name",
        "stream:ads",
        "CON",
    ] {
        assert!(
            matches!(sb.write(bad, b"x"), Err(StorageError::InvalidPath(_))),
            "write should reject {bad:?}"
        );
        assert!(
            matches!(sb.read(bad), Err(StorageError::InvalidPath(_))),
            "read should reject {bad:?}"
        );
        assert!(!sb.exists(bad), "exists should be false for {bad:?}");
    }
    assert!(!outside.exists(), "nothing may be created outside the sandbox");
    assert!(!root.join("outside.txt").exists());

    sb.write_string("ok.txt", "safe").unwrap();
    assert!(matches!(
        sb.read("../ok.txt"),
        Err(StorageError::InvalidPath(_))
    ));
    assert!(sb.resolve("../ok.txt").is_err());
    assert_eq!(sb.read_to_string("ok.txt").unwrap(), "safe");

    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn app_dirs_layout_and_shared_prefs() {
    let dir = temp_dir("appdirs");
    let dirs = AppDirs::new(&dir, "com.example.demo").unwrap();
    let data = dir.join("app_data").join("com.example.demo");
    assert_eq!(dirs.files_dir(), data.join("files"));
    assert_eq!(dirs.cache_dir(), data.join("cache"));
    assert_eq!(dirs.code_cache_dir(), data.join("code_cache"));
    assert_eq!(dirs.shared_prefs_dir(), data.join("shared_prefs"));
    assert_eq!(dirs.databases_dir(), data.join("databases"));

    let files = dirs.files();
    files.write_string("user.txt", "data").unwrap();
    let cache = dirs.cache();
    cache.write("tmp.bin", [1u8, 2, 3]).unwrap();
    assert_eq!(dirs.files().read_to_string("user.txt").unwrap(), "data");
    assert_eq!(dirs.cache().read("tmp.bin").unwrap(), vec![1, 2, 3]);
    assert!(data.join("files").join("user.txt").exists());
    // The two sandboxes are isolated from each other.
    assert!(!dirs.files().exists("tmp.bin"));
    assert!(matches!(
        cache.read("../files/user.txt"),
        Err(StorageError::InvalidPath(_))
    ));

    let mut prefs = dirs.shared_prefs("settings").unwrap();
    prefs.put_string("theme", "dark");
    prefs.put_int("launches", 3);
    prefs.commit().unwrap();
    let prefs_path = dirs.shared_prefs_path("settings").unwrap();
    assert_eq!(prefs_path, dirs.shared_prefs_dir().join("settings.xml"));
    assert!(prefs_path.exists());
    let reopened = dirs.shared_prefs("settings").unwrap();
    assert_eq!(reopened.get_string("theme"), Some("dark"));
    assert_eq!(reopened.get_int("launches"), Some(3));
    assert_eq!(
        dirs.shared_prefs_path("other.xml")
            .unwrap()
            .file_name()
            .unwrap(),
        "other.xml"
    );

    for bad_pkg in ["", "..", "a/b", "a\\b", "pkg with space", "pkg..x"] {
        assert!(
            AppDirs::new(&dir, bad_pkg).is_err(),
            "package {bad_pkg:?} should be rejected"
        );
    }
    for bad_name in ["", "..", "../x", "a/b", "a\\b", "x\0y", "a:b"] {
        assert!(
            dirs.shared_prefs_path(bad_name).is_err(),
            "prefs name {bad_name:?} should be rejected"
        );
    }

    fs::remove_dir_all(&dir).unwrap();
}

// ---------------------------------------------------------------------------
// JSON
// ---------------------------------------------------------------------------

#[test]
fn json_parses_and_serializes_nested_documents() {
    let text = r#"{
        "name": "minidex",
        "version": 7,
        "pi": 3.25,
        "neg": -12,
        "exp": 1.5e2,
        "active": true,
        "archived": false,
        "nothing": null,
        "tags": ["a", "b", 3, false, null, {"k": "v"}],
        "nested": {"empty_obj": {}, "empty_arr": [], "unicode": "\u00e9\ud83d\ude00"}
    }"#;
    let v = JsonValue::parse(text).unwrap();
    assert_eq!(v.get_str("name"), Some("minidex"));
    assert_eq!(v.get_i64("version"), Some(7));
    assert_eq!(v.get_f64("pi"), Some(3.25));
    assert_eq!(v.get_i64("neg"), Some(-12));
    assert_eq!(v.get_f64("exp"), Some(150.0));
    assert_eq!(v.get_bool("active"), Some(true));
    assert_eq!(v.get_bool("archived"), Some(false));
    assert!(v.get("nothing").unwrap().is_null());
    let tags = v.get_array("tags").unwrap();
    assert_eq!(tags.len(), 6);
    assert_eq!(tags[0].as_str(), Some("a"));
    assert_eq!(tags[2].as_i64(), Some(3));
    assert_eq!(tags[5].get_str("k"), Some("v"));
    let nested = v.get("nested").unwrap();
    assert_eq!(nested.get("empty_obj").unwrap().len(), 0);
    assert!(nested.get("empty_arr").unwrap().as_array().unwrap().is_empty());
    assert_eq!(nested.get_str("unicode"), Some("é😀"));
    assert_eq!(v.get("missing"), None);

    // Compact serialization roundtrips to an equal tree.
    let json = v.to_json_string();
    assert!(!json.contains('\n'));
    let reparsed = JsonValue::parse(&json).unwrap();
    assert_eq!(reparsed, v);
    assert_eq!(v.to_string(), json);
    let via_from_str: JsonValue = text.parse().unwrap();
    assert_eq!(via_from_str, v);
    assert_eq!(JsonValue::parse_bytes(json.as_bytes()).unwrap(), v);
}

#[test]
fn json_string_escapes_and_unicode() {
    let v = JsonValue::parse(r#""line\nbreak\t\"quote\" \\ \/ \b \f \r \u0041 \u00e9 \uD83D\uDE00""#)
        .unwrap();
    assert_eq!(
        v.as_str(),
        Some("line\nbreak\t\"quote\" \\ / \u{0008} \u{000C} \r A é 😀")
    );
    // Serializer output re-parses identically.
    let s = v.to_json_string();
    assert!(s.contains("\\n"));
    assert!(s.contains("\\t"));
    assert!(s.contains("\\\""));
    assert!(s.contains("\\\\"));
    assert!(s.contains("\\b"));
    assert!(s.contains("\\f"));
    assert!(s.contains("\\r"));
    assert!(s.contains("é 😀"), "non-ASCII stays raw UTF-8");
    assert_eq!(JsonValue::parse(&s).unwrap(), v);

    // Keys are escaped too.
    let mut obj = JsonValue::Object(Vec::new());
    assert!(obj.set("a\"b\\c\nd", JsonValue::string("x")));
    let out = obj.to_json_string();
    assert_eq!(out, r#"{"a\"b\\c\nd":"x"}"#);
    assert_eq!(JsonValue::parse(&out).unwrap(), obj);

    // Control characters must be escaped in input; bad escapes fail.
    assert!(JsonValue::parse("\"a\u{0001}b\"").is_err());
    assert!(JsonValue::parse("\"unterminated").is_err());
    assert!(JsonValue::parse("\"\\q\"").is_err());
    assert!(JsonValue::parse("\"\\u12\"").is_err());
    assert!(JsonValue::parse("\"\\ud800\"").is_err());
    assert!(JsonValue::parse("\"\\udc00x\"").is_err());
    assert!(JsonValue::parse("\"\\ud800\\u0041\"").is_err());
    assert!(JsonValue::parse("\"\\u12G4\"").is_err());
}

#[test]
fn json_numbers_preserve_integers_and_floats() {
    assert_eq!(
        JsonValue::parse("0").unwrap(),
        JsonValue::Number(JsonNumber::Int(0))
    );
    assert_eq!(JsonValue::parse("-0").unwrap().as_i64(), Some(0));
    assert_eq!(JsonValue::parse("-17").unwrap().as_i64(), Some(-17));
    assert_eq!(
        JsonValue::parse("2147483648").unwrap().as_i64(),
        Some(2_147_483_648)
    );
    assert_eq!(
        JsonValue::parse("9223372036854775807").unwrap().as_i64(),
        Some(i64::MAX)
    );
    assert_eq!(
        JsonValue::parse("-9223372036854775808").unwrap().as_i64(),
        Some(i64::MIN)
    );
    assert!(matches!(
        JsonValue::parse("9223372036854775808").unwrap(),
        JsonValue::Number(JsonNumber::Float(_))
    ));

    let f = JsonValue::parse("1.5").unwrap();
    assert_eq!(f, JsonValue::Number(JsonNumber::Float(1.5)));
    assert_eq!(f.as_f64(), Some(1.5));
    assert_eq!(f.as_i64(), None);
    assert_eq!(
        JsonValue::parse("1.0").unwrap().as_i64(),
        Some(1),
        "integral floats convert"
    );
    assert_eq!(JsonValue::parse("1e-2").unwrap().as_f64(), Some(0.01));
    assert_eq!(JsonValue::parse("-2.5E+3").unwrap().as_f64(), Some(-2500.0));
    assert_eq!(JsonValue::int(5).as_f64(), Some(5.0));
    assert_eq!(
        JsonValue::Number(JsonNumber::Float(1.5)).to_json_string(),
        "1.5"
    );
    assert_eq!(
        JsonValue::Number(JsonNumber::Float(2.0)).to_json_string(),
        "2.0"
    );
    assert_eq!(
        JsonValue::Number(JsonNumber::Float(f64::NAN)).to_json_string(),
        "null"
    );
    assert_eq!(
        JsonValue::Number(JsonNumber::Float(f64::INFINITY)).to_json_string(),
        "null"
    );
    assert_eq!(
        JsonValue::int(i64::MAX).to_json_string(),
        "9223372036854775807"
    );

    for bad in [
        "01", "-01", ".5", "1.", "1e", "1e+", "-", "+1", "NaN", "Infinity", "0x10", "1e999",
    ] {
        assert!(
            JsonValue::parse(bad).is_err(),
            "expected {bad:?} to be rejected"
        );
    }
}

#[test]
fn json_reports_errors_with_positions() {
    let cases = [
        ("", "unexpected end of input"),
        ("   ", "unexpected end of input"),
        ("{} x", "trailing"),
        ("[1,2", "unterminated"),
        ("[1,]", "trailing comma"),
        ("{\"a\":1,}", "trailing comma"),
        ("{\"a\" 1}", "':'"),
        ("{a:1}", "string key"),
        ("{\"a\":}", "unexpected character"),
        ("tru", "true"),
        ("nul", "null"),
        ("fals", "false"),
        ("[1 2]", "','"),
        ("true false", "trailing"),
    ];
    for (input, needle) in cases {
        let err = JsonValue::parse(input).expect_err(input);
        assert!(err.pos <= input.len(), "position out of range for {input:?}");
        assert!(
            err.message
                .to_lowercase()
                .contains(&needle.to_lowercase()),
            "expected {needle:?} in error for {input:?}, got: {err}"
        );
        assert!(err.to_string().contains("byte"));
    }
    let err = JsonValue::parse("[1, 2, oops]").unwrap_err();
    assert_eq!(err.pos, 7);
    assert_eq!(err.to_string(), "JSON error at byte 7: unexpected character");

    // Deep nesting is rejected without blowing the stack.
    let deep = "[".repeat(600) + &"]".repeat(600);
    let err = JsonValue::parse(&deep).unwrap_err();
    assert!(err.message.contains("nesting too deep"));

    // Non-UTF-8 bytes.
    let err = JsonValue::parse_bytes(&[b'"', 0xff, b'"']).unwrap_err();
    assert!(err.message.contains("UTF-8"));
}

#[test]
fn json_object_and_array_helpers() {
    let mut v = JsonValue::parse(r#"{"a":1,"b":[true,null],"a":2}"#).unwrap();
    assert_eq!(v.get_i64("a"), Some(2), "duplicate keys keep the last value");
    assert_eq!(v.as_object().unwrap().len(), 2);
    assert!(v.remove("b").is_some());
    assert!(v.remove("b").is_none());
    assert!(v.set("c", JsonValue::string("three")));
    assert!(v.set("c", JsonValue::string("3")));
    assert_eq!(v.get_str("c"), Some("3"));
    assert_eq!(v.to_json_string(), r#"{"a":2,"c":"3"}"#);

    let mut arr = JsonValue::Array(Vec::new());
    assert!(arr.push(JsonValue::int(1)));
    assert!(arr.push(JsonValue::Bool(true)));
    assert_eq!(arr.index(1).and_then(JsonValue::as_bool), Some(true));
    assert_eq!(arr.index(5), None);
    assert_eq!(arr.len(), 2);
    assert!(!JsonValue::int(1).set("x", JsonValue::Null));
    assert!(!JsonValue::Null.push(JsonValue::Null));
    assert_eq!(JsonValue::string("abc").len(), 3);
    assert!(JsonValue::Null.is_empty());
    assert_eq!(JsonValue::parse("null").unwrap(), JsonValue::Null);
    assert_eq!(JsonValue::parse("true").unwrap().as_bool(), Some(true));
    assert_eq!(
        "[1, 2]".parse::<JsonValue>().unwrap(),
        JsonValue::array(vec![JsonValue::int(1), JsonValue::int(2)])
    );
}

// ---------------------------------------------------------------------------
// HTTP
// ---------------------------------------------------------------------------

#[test]
fn http_get_with_headers_and_content_length_body() {
    let body = "hello from loopback";
    let response = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\nContent-Length: {}\r\nX-Multi: one\r\nX-Multi: two\r\n\r\n{}",
        body.len(),
        body
    )
    .into_bytes();
    let (base, rx) = spawn_server(response);
    let resp = HttpClient::new()
        .send(
            &HttpRequest::get(&format!("{base}/hello?x=1")).header("X-Client", "minidex"),
        )
        .unwrap();
    assert_eq!(resp.status, 200);
    assert_eq!(resp.reason, "OK");
    assert_eq!(resp.version, "HTTP/1.1");
    assert!(resp.is_success());
    assert_eq!(resp.header("content-type"), Some("text/plain"));
    assert_eq!(resp.header("X-MULTI"), Some("one"));
    assert_eq!(resp.headers_all("x-multi"), vec!["one", "two"]);
    assert_eq!(resp.header("missing"), None);
    assert_eq!(resp.body, body.as_bytes());
    assert_eq!(resp.text(), body);

    let req = rx.recv_timeout(Duration::from_secs(5)).unwrap();
    assert_eq!(req.method, "GET");
    assert_eq!(req.target, "/hello?x=1");
    assert_eq!(req.header("x-client"), Some("minidex"));
    assert!(req.header("host").unwrap().starts_with("127.0.0.1:"));
    assert_eq!(req.header("connection"), Some("close"));
    assert_eq!(req.header("content-length"), None);
    assert_eq!(req.header("user-agent"), Some("minidex-http/0.1"));
    assert!(req.body.is_empty());
}

#[test]
fn http_binary_body_and_eof_terminated_body() {
    let payload: Vec<u8> = (0..=255u8).collect();
    let mut response = b"HTTP/1.1 200 OK\r\nContent-Length: 256\r\n\r\n".to_vec();
    response.extend_from_slice(&payload);
    let (base, _rx) = spawn_server(response);
    let resp = HttpClient::new().get(&format!("{base}/bin")).unwrap();
    assert_eq!(resp.body, payload);

    let (base, _rx) = spawn_server(
        b"HTTP/1.0 200 OK\r\nContent-Type: text/plain\r\n\r\nno length body".to_vec(),
    );
    let resp = HttpClient::new().get(&format!("{base}/eof")).unwrap();
    assert_eq!(resp.version, "HTTP/1.0");
    assert_eq!(resp.text(), "no length body");
}

#[test]
fn http_post_put_delete_send_headers_and_body() {
    let (base, rx) =
        spawn_server(b"HTTP/1.1 201 Created\r\nContent-Length: 2\r\n\r\nok".to_vec());
    let resp = HttpClient::new()
        .post(
            &format!("{base}/submit"),
            "application/x-www-form-urlencoded",
            b"a=1&b=two",
        )
        .unwrap();
    assert_eq!(resp.status, 201);
    assert_eq!(resp.reason, "Created");
    assert_eq!(resp.text(), "ok");
    let req = rx.recv_timeout(Duration::from_secs(5)).unwrap();
    assert_eq!(req.method, "POST");
    assert_eq!(req.target, "/submit");
    assert_eq!(
        req.header("content-type"),
        Some("application/x-www-form-urlencoded")
    );
    assert_eq!(req.header("content-length"), Some("9"));
    assert_eq!(req.body, b"a=1&b=two".to_vec());

    let (base, rx) = spawn_server(b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\n\r\n".to_vec());
    let resp = HttpRequest::put(&format!("{base}/item/7"), b"{\"x\":1}".to_vec())
        .header("Content-Type", "application/json")
        .header("X-Token", "abc")
        .send()
        .unwrap();
    assert_eq!(resp.status, 200);
    assert!(resp.body.is_empty());
    let req = rx.recv_timeout(Duration::from_secs(5)).unwrap();
    assert_eq!(req.method, "PUT");
    assert_eq!(req.target, "/item/7");
    assert_eq!(req.header("x-token"), Some("abc"));
    assert_eq!(req.body, b"{\"x\":1}".to_vec());

    let (base, rx) =
        spawn_server(b"HTTP/1.1 204 No Content\r\nContent-Length: 999\r\n\r\n".to_vec());
    let resp = HttpClient::new().delete(&format!("{base}/item/7")).unwrap();
    assert_eq!(resp.status, 204);
    assert_eq!(resp.reason, "No Content");
    assert!(resp.body.is_empty(), "204 never carries a body");
    let req = rx.recv_timeout(Duration::from_secs(5)).unwrap();
    assert_eq!(req.method, "DELETE");
    assert_eq!(req.target, "/item/7");
    assert_eq!(
        req.header("content-length"),
        None,
        "DELETE without a body sends no Content-Length"
    );

    // POST with an explicitly empty body still sends Content-Length: 0.
    let (base, rx) = spawn_server(b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\n\r\n".to_vec());
    let resp = HttpRequest::post(&format!("{base}/empty"), Vec::new()).send().unwrap();
    assert_eq!(resp.status, 200);
    let req = rx.recv_timeout(Duration::from_secs(5)).unwrap();
    assert_eq!(req.method, "POST");
    assert_eq!(req.header("content-length"), Some("0"));
}

#[test]
fn http_chunked_response_with_extensions_and_trailers() {
    let response = b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\nContent-Type: text/plain\r\n\r\n5;ext=1\r\nhello\r\n6\r\n world\r\n0\r\nX-Trailer: yes\r\n\r\n".to_vec();
    let (base, _rx) = spawn_server(response);
    let resp = http_get(&format!("{base}/chunked")).unwrap();
    assert_eq!(resp.status, 200);
    assert_eq!(resp.text(), "hello world");
    assert_eq!(resp.header("transfer-encoding"), Some("chunked"));

    // Response split across multiple TCP writes, including a split chunk.
    let pieces: Vec<Vec<u8>> = vec![
        b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n4\r\nWi".to_vec(),
        b"ki\r\n1\r\n!\r\n0\r\n\r\n".to_vec(),
    ];
    let (base, _rx) = spawn_piece_server(pieces, Duration::from_millis(30));
    let resp = http_get(&format!("{base}/split")).unwrap();
    assert_eq!(resp.text(), "Wiki!");

    // Chunked JSON body via HttpResponse::json.
    let json_chunks =
        b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n9\r\n{\"a\":123}\r\n0\r\n\r\n"
            .to_vec();
    let (base, _rx) = spawn_server(json_chunks);
    let resp = http_get(&format!("{base}/json")).unwrap();
    let v = resp.json().unwrap();
    assert_eq!(v.get_i64("a"), Some(123));
}

#[test]
fn http_error_statuses_head_requests_and_empty_reason() {
    let (base, _rx) = spawn_server(
        b"HTTP/1.1 404 Not Found\r\nContent-Length: 9\r\n\r\nnot found".to_vec(),
    );
    let resp = http_get(&format!("{base}/missing")).unwrap();
    assert_eq!(resp.status, 404);
    assert_eq!(resp.reason, "Not Found");
    assert!(!resp.is_success());
    assert_eq!(resp.text(), "not found");

    // HEAD: headers only, body ignored even with a Content-Length.
    let (base, rx) = spawn_server(
        b"HTTP/1.1 200 OK\r\nContent-Length: 12345\r\nContent-Type: text/plain\r\n\r\n".to_vec(),
    );
    let resp = HttpRequest::new("HEAD", &format!("{base}/head"))
        .header("X-Ignored", "1")
        .send()
        .unwrap();
    assert_eq!(resp.status, 200);
    assert_eq!(resp.header("content-length"), Some("12345"));
    assert!(resp.body.is_empty());
    let req = rx.recv_timeout(Duration::from_secs(5)).unwrap();
    assert_eq!(req.method, "HEAD");
    assert_eq!(req.header("x-ignored"), Some("1"));

    // Status line without a reason phrase.
    let (base, _rx) = spawn_server(b"HTTP/1.1 200\r\nContent-Length: 0\r\n\r\n".to_vec());
    let resp = http_get(&format!("{base}/noreason")).unwrap();
    assert_eq!(resp.status, 200);
    assert_eq!(resp.reason, "");

    // 304 Not Modified is bodyless regardless of Content-Length.
    let (base, _rx) =
        spawn_server(b"HTTP/1.1 304 Not Modified\r\nContent-Length: 50\r\n\r\n".to_vec());
    let resp = http_get(&format!("{base}/cached")).unwrap();
    assert_eq!(resp.status, 304);
    assert!(resp.body.is_empty());
    assert!(!resp.is_success());
}

#[test]
fn http_reports_malformed_and_truncated_responses() {
    // Truncated Content-Length body: server closes early.
    let (base, _rx) =
        spawn_server(b"HTTP/1.1 200 OK\r\nContent-Length: 10\r\n\r\nabc".to_vec());
    let err = http_get(&format!("{base}/short")).unwrap_err();
    assert!(matches!(err, StorageError::Http(_)), "got {err:?}");

    // Malformed status line.
    let (base, _rx) = spawn_server(b"NOTHTTP 200 OK\r\n\r\n".to_vec());
    assert!(matches!(
        http_get(&format!("{base}/bad")).unwrap_err(),
        StorageError::Http(_)
    ));

    // Non-numeric status code.
    let (base, _rx) = spawn_server(b"HTTP/1.1 2x0 OK\r\n\r\n".to_vec());
    assert!(matches!(
        http_get(&format!("{base}/bad2")).unwrap_err(),
        StorageError::Http(_)
    ));

    // Header line without a colon.
    let (base, _rx) = spawn_server(b"HTTP/1.1 200 OK\r\nbroken-header\r\n\r\n".to_vec());
    assert!(matches!(
        http_get(&format!("{base}/bad3")).unwrap_err(),
        StorageError::Http(_)
    ));

    // Invalid Content-Length.
    let (base, _rx) = spawn_server(b"HTTP/1.1 200 OK\r\nContent-Length: abc\r\n\r\n".to_vec());
    assert!(matches!(
        http_get(&format!("{base}/bad4")).unwrap_err(),
        StorageError::Http(_)
    ));

    // Malformed chunk size.
    let (base, _rx) = spawn_server(
        b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\nzz\r\nabc\r\n0\r\n\r\n".to_vec(),
    );
    assert!(matches!(
        http_get(&format!("{base}/bad5")).unwrap_err(),
        StorageError::Http(_)
    ));

    // Truncated chunked body.
    let (base, _rx) =
        spawn_server(b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n5\r\nab".to_vec());
    assert!(matches!(
        http_get(&format!("{base}/bad6")).unwrap_err(),
        StorageError::Http(_)
    ));

    // Connection closed before headers.
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    thread::spawn(move || {
        let (stream, _) = listener.accept().unwrap();
        let _ = read_request(&stream);
        drop(stream);
    });
    let err = http_get(&format!("http://{addr}/empty")).unwrap_err();
    assert!(matches!(err, StorageError::Http(_)), "got {err:?}");
}

#[test]
fn http_enforces_max_body_limit() {
    let response =
        b"HTTP/1.1 200 OK\r\nContent-Length: 20\r\n\r\n01234567890123456789".to_vec();
    let (base, _rx) = spawn_server(response.clone());
    let err = HttpClient::with_max_body(10)
        .get(&format!("{base}/big"))
        .unwrap_err();
    assert!(matches!(err, StorageError::Http(_)), "got {err:?}");

    // The per-request limit overrides the client default.
    let (base, _rx) = spawn_server(response);
    let resp = HttpClient::with_max_body(10)
        .send(&HttpRequest::get(&format!("{base}/big")).max_body(64))
        .unwrap();
    assert_eq!(resp.body.len(), 20);

    // Chunked responses are bounded too.
    let chunked =
        b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n4\r\nabcd\r\n4\r\nefgh\r\n0\r\n\r\n"
            .to_vec();
    let (base, _rx) = spawn_server(chunked);
    let err = HttpClient::with_max_body(6)
        .get(&format!("{base}/chunks"))
        .unwrap_err();
    assert!(matches!(err, StorageError::Http(_)), "got {err:?}");
}

#[test]
fn http_rejects_https_invalid_urls_and_bad_requests() {
    match http_get("https://example.com/secure").unwrap_err() {
        StorageError::UnsupportedScheme(msg) => {
            assert!(msg.contains("https"), "message: {msg}");
            assert!(msg.contains("TLS"), "message: {msg}");
        }
        other => panic!("expected UnsupportedScheme, got {other:?}"),
    }
    assert!(matches!(
        http_get("ftp://example.com/file").unwrap_err(),
        StorageError::UnsupportedScheme(_)
    ));
    assert!(matches!(
        http_get("example.com/no-scheme").unwrap_err(),
        StorageError::InvalidUrl(_)
    ));
    assert!(matches!(
        http_get("http://").unwrap_err(),
        StorageError::InvalidUrl(_)
    ));
    assert!(matches!(
        http_get("http://example.com:99999/").unwrap_err(),
        StorageError::InvalidUrl(_)
    ));
    assert!(matches!(
        http_get("http://user:pass@example.com/").unwrap_err(),
        StorageError::InvalidUrl(_)
    ));
    assert!(matches!(
        http_get("http://example.com/a b").unwrap_err(),
        StorageError::InvalidUrl(_)
    ));

    // Header/CRLF injection and bogus methods are rejected before any I/O.
    let bad_method = HttpRequest::new("GE T", "http://127.0.0.1:1/")
        .send()
        .unwrap_err();
    assert!(matches!(bad_method, StorageError::InvalidData(_)));
    let bad_name = HttpRequest::get("http://127.0.0.1:1/")
        .header("Bad Name", "x")
        .send()
        .unwrap_err();
    assert!(matches!(bad_name, StorageError::InvalidData(_)));
    let bad_value = HttpRequest::get("http://127.0.0.1:1/")
        .header("X-Test", "a\r\nInjected: 1")
        .send()
        .unwrap_err();
    assert!(matches!(bad_value, StorageError::InvalidData(_)));

    // Connection refused on a port nobody is listening on.
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    drop(listener);
    let err = http_get(&format!("http://{addr}/")).unwrap_err();
    assert!(
        matches!(err, StorageError::Io(_) | StorageError::Timeout(_)),
        "got {err:?}"
    );
}

#[test]
fn http_times_out_when_server_stalls() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    thread::spawn(move || {
        let (stream, _) = listener.accept().unwrap();
        let _ = read_request(&stream);
        thread::sleep(Duration::from_millis(800));
        drop(stream);
    });
    let started = Instant::now();
    let err = HttpClient::with_timeout(Duration::from_millis(150))
        .get(&format!("http://{addr}/slow"))
        .unwrap_err();
    assert!(err.is_timeout(), "expected timeout, got {err:?}");
    assert!(matches!(err, StorageError::Timeout(_)));
    assert!(started.elapsed() < Duration::from_secs(5));
}
