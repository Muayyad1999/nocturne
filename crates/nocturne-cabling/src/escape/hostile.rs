//! Texts that try to be something else than text.

/// Run through every format there is. A name a person typed, one that came
/// with a list and one that a neighbour announced may be any of them.
pub const HOSTILE: &[&str] = &[
    // A page.
    "<script>alert(1)</script>",
    "</script><script>alert(1)</script>",
    "\"><img src=x onerror=alert(1)>",
    "' onmouseover='alert(1)",
    "--><!--",
    "]]>",
    "&lt;b&gt; &amp;",
    "javascript:alert(1)",
    // A spreadsheet.
    "=HYPERLINK(\"http://example.invalid\",\"open\")",
    "+1+1",
    "-2+3",
    "@SUM(1)",
    "\t=1+1",
    "＝1+1",
    "a\",\"b",
    "a;b,c\td|e",
    // A label printer.
    "^XA^FO50,50^FDx^FS^XZ",
    "~JR",
    "_5E_7E",
    // A calendar.
    "one\r\nEND:VEVENT\r\ntwo",
    "one\nBEGIN:VALARM",
    // A configuration.
    "$[/system reset-configuration]",
    "\"; /system reboot; \"",
    "x\\",
    "a ? b",
    "; } $x ( `id` )",
    "one\r\nno switchport",
    // A Wi-Fi to be scanned.
    "guest;P:open;;WIFI:S:other",
    // Whoever reads it.
    "invoice\u{202E}gpj.exe",
    "\u{2066}left\u{2069} and \u{202D}right",
    "\u{0}\u{7}\u{1B}[31mred\u{9B}0m",
    "\u{FFFE}\u{FFFF}\u{85}\u{2028}\u{2029}",
    "${7*7} {{7*7}} %n%s",
    "",
    " ",
];
