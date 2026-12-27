//! Every log entry is one line of valid JSON (F-18).

use bellrope_cloudflare::log::{entry, quoted};

#[test]
fn an_error_with_any_characters_stays_one_line_of_json() {
    let error = "say \"no\" to C:\\ \0\n\t\u{1b}\u{1f} \u{7f}\u{e9}\u{200b}'";
    assert_eq!(
        entry("a-1", "pager", "alarm failed", error),
        concat!(
            r#"{"alert_id":"a-1","event":"pager","step":"alarm failed","error":"say \"no\" to C:\\ "#,
            r"\u0000\u000a\u0009\u001b\u001f ",
            "\u{7f}\u{e9}\u{200b}'",
            r#"","version":"0.0.0"}"#
        )
    );
    assert_eq!(quoted(""), r#""""#);
}
