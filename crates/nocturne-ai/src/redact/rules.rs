//! The built-in rules: how a secret stands in a line.
//!
//! Each rule is written for one line and read through a small notation, so
//! that a line of this file can be held against a command reference:
//!
//! | written | means |
//! | --- | --- |
//! | a space | one or more spaces or tabs (` ?`: or none) |
//! | `{V}` | the value to hide: quoted (with `\"` inside), or up to the next space |
//! | `{T}` | the word that may stand before a value and says how it is written: `7`, `ENC`, `encrypted`, `cipher`, … |
//! | `{TT}` | the same word, and it has to be there |
//! | `{Q}` | a name: a word, or words in quotes |
//! | `{N}` | a name whose value is a secret, whatever stands before it in the name |
//! | `{W}`, `{AR}` | what a person calls a password in a sentence, in English and German, and in Arabic |
//! | `{A}` | the name of an algorithm |
//! | `{C}` | where a command may begin: the line's start, after a prompt, after `command:`, in quotes |
//! | `{E}` | where a command ends |
//!
//! Every command these are for stands in `tests/secrets/corpus.txt`, and
//! every line they must leave alone in `tests/secrets/ordinary.txt`. A rule
//! without a line in the first is a guess; add the line.

use std::collections::HashSet;
use std::sync::LazyLock;

use regex::{Regex, RegexBuilder};

/// What is known about the place a rule finds its value in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Sure {
    /// Words of the syntax may stand there too: what is found is checked
    /// against them, and a short number is a type or an id, not a secret.
    Word,
    /// As [`Sure::Word`], but a number of three digits or more in this place
    /// can only be the secret (`username desk password 0 2580`).
    Number,
    /// Whatever stands there is the secret, a word of the syntax included:
    /// a community may well be called `private` or `read`.
    Anything,
    /// Somebody wrote it in a sentence: only what nobody would write there
    /// if it were no secret, letters and digits together or a number.
    Told,
    /// Somebody wrote that it *is* the password, or put a colon or an arrow
    /// before it: whatever follows, unless it is a word such a sentence goes
    /// on with ([`GOES_ON`]).
    Given,
    /// The rest of a line, spaces and all, where nothing but the line's end
    /// closes a password.
    Line,
}
use Sure::{Anything, Given, Line, Number, Told, Word};

pub(super) struct Rule {
    pub regex: Regex,
    pub sure: Sure,
}

const VALUE: &str = concat!(
    r"(?P<secret>",
    // In a script that is itself a quoted value, password=\"…\", and in a
    // script of that script. A quote of the value is escaped once more, and
    // so is a backslash.
    r#"\\"(?:[^"\\\r\n]|\\{4}|\\{3}"|\\{1,3}[^"\\\r\n])*(?:\\")?"#,
    r#"|\\{3}"(?:[^"\\\r\n]|\\{8}|\\{7}"|\\{1,7}[^"\\\r\n])*(?:\\{3}")?"#,
    r#"|"(?:[^"\\\r\n]|\\.)*"?"#,
    r"|'[^'\r\n]*'?",
    r#"|[^\s"'][^\s]*)"#,
);

/// The words that say how the value behind them is written.
const TYPES: &str = concat!(
    r"(?:\d\d?|enc|encrypted|nt-encrypted|clear|clear-?text|plain|plain-?text|cipher-?text|cipher",
    r"|simple|irreversible-cipher|hash|sha-?\d+|md5|pbkdf2|scrypt|hex|hexadecimal|ascii|ascii-text",
    r"|text|password6?)",
);

/// What a password is called where somebody writes about one.
const WRITTEN: &str = concat!(
    r"(?:(?:pass-?(?:word|wd|phrase|code)|passwort|kennwort|pin|pw|pwd|psk|secret)s?",
    r"|(?:wi-?fi|wlan|wireless|wpa\d?|pre-?shared|shared|encryption) key)",
);

/// The same in Arabic, with the article and without. There is no end of a
/// word to ask for: `والباسورد` is `and the password`, in one.
const ARABIC: &str = concat!(
    r"(?:كلم[ةه] ?(?:ال)?(?:مرور|سر|دخول)|با?سو?ورد|باس ?وورد",
    r"|رمز (?:ال)?(?:سري|سر|دخول|مرور|واي|شبك[ةه])|رقم (?:ال)?سري",
    r"|مفتاح (?:ال)?(?:واي|شبك[ةه]))",
);

/// How an algorithm is called where one may stand before a key.
const ALGORITHM: &str = concat!(
    r"(?:md5|sha-?\d*(?:-\d+)?|hmac-\S+|aes-?\S*|cmac-?\S*|ietf-md5|mschap\S*|keyed-\S+",
    r"|meticulous-\S+)"
);

/// `name = value`: the names whose value is a secret, whatever stands before
/// them in the name (`wpa2-pre-shared-key`, `DB_PASSWORD`, `.passphrase`).
const NAMES: &str = concat!(
    r"(?:[\w.-]*(?:password\d?|passwd\d?|passphrase|pass-phrase|secrets?|psk|[_-]pass|shared[_-]?key",
    r"|auth-?key|enc-?key|md5-key|key-val|[_-]key|wep[_-]key\d?|static-key-\d",
    r"|secret[_-]key(?:[_-]base)?|access[_-]key|api[_-]?key|token|community|cak)",
    r"|\bpass)",
);

const RULES: &[(Sure, &str)] = &[
    // --- who may log in ---------------------------------------------------------
    (
        Number,
        r"\benable (?:algorithm-type \S+ )?(?:common-criteria-policy \S+ )?(?:secret|password)(?: level \d+)? {T}{V}",
    ),
    (
        Number,
        r"\b(?:username|user-name|local-user|user) {Q} (?:[^\n]*? )?(?:password|secret|passphrase|phash|plaintext-password) {T}{V}",
    ),
    (Number, r"\baaa root secret {T}{V}"),
    // A password may have spaces in it where nothing but the line's end
    // closes it.
    (
        Line,
        r"(?:\benable (?:secret|password)(?: level \d+)?|\busername \S+ (?:password|secret)|(?:^[ \t]+(?:(?:no|undo) )?|^[+-] ?|[#>$%\]] ?|\bcommand[:=] ?|[ \t]/ )password) {T}(?P<secret>[^\s\x22][^\r\n]*)$",
    ),
    // So may a key, a BGP password and a passphrase on IOS: each is the last
    // thing its command takes, and the command takes the rest of the line.
    (
        Line,
        r"(?:\b(?:radius|tacacs)-server (?:host \S+ )?(?:[^\n]*? )?key|\bneighbor \S+ password|\bkey-string|\bppp (?:chap|pap sent-username \S+) password|\busername \S+ privilege \d+ (?:password|secret)|\bwpa-psk ascii|{C}(?-i:key)|\bserver-private \S+ (?:[^\n]*? )?key) {T}(?P<secret>[^\s\x22][^\r\n]*)$",
    ),
    (
        Line,
        r"(?:^|[#+>$%\]:/-] ?)[ \t]*{N}[ \t]*=[ \t]*(?P<secret>[^\s\x22'][^\r\n]*)$",
    ),
    (Number, r"{C}(?:password|secret|passwd) {T}{V}{E}"),
    (Number, r"{C}passwd {V} (?:encrypted|pbkdf2)\b"),
    // In a syslog message that quotes the command: the quote closes it.
    (
        Number,
        r#"{C}(?:[\w.-]*[-_])?(?:password|secret|passwd|passphrase|key|pw) {T}(?P<secret>[^\s"']+) ?["']"#,
    ),
    (
        Number,
        r"\b(?:encrypted-)?password (?:manager|operator|port-access|all)(?: user-name {Q})? {T}{V}",
    ),
    (Number, r"\bsuper password(?: level \d+| role \S+)* {T}{V}"),
    (Number, r"\bset authentication password {T}{V}"),
    (Number, r"\bmgmt-user \S+(?: \S+)? {V}$"),
    // A value behind the word that says how it is written. The type makes
    // these safe anywhere in a line.
    (
        Number,
        r"(?:^|[^\w])[\w-]*(?:password\d?|passwd\d?|secret|passphrase|pass-phrase|key-string|keystring|key-octet-string|shared-key|server-key|secret-key|pre-share-key|preshared-key|authentication-key|auth-key|hex-key|string-key|psk|pwd|-pass|cak|nthash|user-pin) {TT} {V}",
    ),
    (
        Number,
        r"\bkey (?:0|3|6|7|8|8a|enc|encrypted|cipher|simple|plain|plaintext|ciphertext|clear|hex|hexadecimal|ascii-text) {V}",
    ),
    // A password without its type, where the words before it leave no doubt
    // that one is being set.
    (
        Number,
        r"\b(?:cts|sxp|dot1x|ftp|sftp|scp|tftp|http|https|client|http-proxy|vpdn|l2tp|tunnel|ppp|chap|pap|eap|sent-username|wccp|vtp|root-dn|rootdn|test|admin|pkcs12|aggressive-mode|neighbor|peer|syscon|import-certificate|admin-search|wifi|connect|pppoe|dyndns|dynamic|login|host|auth-profile|archive-sites)\b(?:[^\n]*?[ \t])??password {T}{V}",
    ),
    (
        Number,
        r"\bmpls ldp password (?:fallback|option \d+ for \S+) {T}{V}",
    ),
    (
        Number,
        r"\b(?:digest|supplicant)\b[^\n]*? (?:encrypted-)?secret {T}{V}",
    ),
    (Number, r"\bpassphrase {T}{V}"),
    (Number, r"\bpass-phrase {T}{V}"),
    // --- SNMP ---------------------------------------------------------------------
    (
        Anything,
        r"\bsnmp-server community (?:(?:\d|encrypted|clear) )?{V}",
    ),
    (Anything, r"\bsnmp(?:-server)? (?:mib )?community-map {V}"),
    (
        Number,
        r"\bsnmp-server host \S+(?: vrf \S+| (?:traps?|informs?))*(?: version (?:1|2c|v1|v2c|3 (?:auth|noauth|priv)))? (?:(?:\d|encrypted|clear) )?{V}",
    ),
    (
        Anything,
        r"\bsnmp-server host [^\n]*?\bcommunity (?:(?:\d|encrypted|clear) )?{V}",
    ),
    (
        Word,
        r"\bauth(?:-prot)? (?:md5|sha[\w-]*(?: \d{3})?) (?:auth-pass )?(?:(?:encrypted|clear|ciphertext|plaintext) )?{V}",
    ),
    (
        Word,
        r"\bpriv(?:-prot)? (?:des\d*|3des|aes(?:[ -]?\d+)?)(?: priv-pass)? (?:(?:encrypted|clear|ciphertext|plaintext) )?{V}",
    ),
    (Word, r"\bauth (?:md5|sha\S*) \S+ priv {V}"),
    (Anything, r"\bsnmpv3 community index \S+ name {V}"),
    (
        Anything,
        r"(?:^|[^/\w-])snmp community (?:(?:read-only|read-write|ro|rw|create|delete|accessmode (?:ro|rw)|mode (?:enable|disable)|ipaddr \S+ \S+) )?{V}",
    ),
    // --- ExtremeXOS and FastIron -----------------------------------------------------------------------------
    (
        Number,
        r"\bcreate account (?:admin|user) \S+ (?:encrypted )?{V}",
    ),
    (
        Number,
        r"\benable (?:super-user|port-config|read-only)-password {T}{V}",
    ),
    // --- a wireless controller's own commands (AireOS) -----------------------------------------------------
    (
        Number,
        r"\b(?:radius|tacacs) (?:auth|acct|athr|mgmt) add \d+ \S+ \d+ (?:ascii|hex) {V}",
    ),
    (Number, r"\b(?:mgmtuser|netuser) (?:add|password) \S+ {V}"),
    (Number, r"\bsnmp v3user create \S+ r[ow] \S+ \S+ {V}"),
    (Number, r"\bsnmp v3user create \S+ r[ow] \S+ \S+ \S+ {V}"),
    (Number, r"\benablesecret {V}"),
    (
        Number,
        r"\bstatic-wep-key encryption \d+ \d+ (?:ascii|hex) {V}",
    ),
    (Anything, r"\btrap-group {V}"),
    (
        Number,
        r"(?:^|[^/\w-])(?:snmp\S*|trap\S*) (?:[^\n]*? )?community {V}",
    ),
    (Anything, r"\b(?:community-name|snmp-community-string) {V}"),
    (Anything, r"\bsnmp-community {V}{E}"),
    (Anything, r"^[ \t]*community {V} \{"),
    (
        Anything,
        r"\bsnmp-agent community (?:read|write) (?:(?:cipher|simple) )?{V}",
    ),
    (
        Anything,
        r"\bsecurityname (?:(?:cipher|simple) )?{V} v(?:1|2c)\b",
    ),
    (Anything, r"\busm-user v(?:1|2c) {V}"),
    (Number, r"\b(?:authpwd|privpwd|auth-pwd|priv-pwd) {T}{V}"),
    (Anything, r"/snmp[\x20\t/]+community\b[^\n]*?\bname={V}"),
    (
        Word,
        r"(?:\b|_)community(?: name| string)?[ \t]*[:=][ \t]*{V}",
    ),
    // --- RADIUS, TACACS+, LDAP ----------------------------------------------------
    (
        Number,
        r"\b(?:radius|tacacs|hwtacacs|tacplus)\b[^\n]*?[ \t](?:encrypted-)?key {T}{V}",
    ),
    (
        Number,
        r"\b(?:radius|tacacs|hwtacacs|tacplus)\b[^\n]*?[ \t](?:[\w-]*secret|shared-key) {T}{V}",
    ),
    (
        Number,
        r"\b(?:server-private|client|client ip|nas|nas-ip|supplicant|group) [^\n]*?\b(?:key|server-key) {T}{V}",
    ),
    (
        Number,
        r"(?:^|[^=\w-])(?:server-key|secret-key|shared-key) {T}{V}",
    ),
    // `key 2580` opens a key of that number in a chain.
    (Word, r"{C}key {T}{V}{E}"),
    (
        Number,
        r"{C}(?:pac key|key (?:accounting|authentication|authorization)) {T}{V}{E}",
    ),
    (Number, r"\baaa-server \S+ \(\S+\) host \S+ {V}"),
    // --- IKE, IPsec, VPN ------------------------------------------------------------
    (Number, r"\bisakmp key {T}{V}"),
    (
        Number,
        r"(?:^|[^=\w-])pre-?shared-key (?:(?:address|hostname) (?:ipv6 )?\S+(?: \d+\.\d+\.\d+\.\d+)? )key {T}{V}",
    ),
    (
        Number,
        r"(?:^|[^=\w-])pre-?shared-(?:key|secret) (?:(?:local|remote|key) )?{T}{V}",
    ),
    (Number, r"\bpre-share key {T}{V}"),
    (Word, r"\bsession-key \S+ ah \d+ {V}"),
    (Word, r"\bsession-key [^\n]*?\bcipher {V}"),
    (Word, r"\bsession-key [^\n]*?\bauthenticator {V}"),
    (
        Word,
        r"\bsa (?:string-key|hex-key|authentication-hex|encryption-hex)(?: (?:authentication|encryption))? \S+ (?:ah|esp) (?:\d+ )?(?:(?:cipher|simple) )?{V}",
    ),
    (Number, r"\bnhrp authentication {T}{V}"),
    (
        Number,
        r"\bconfig-key (?:(?:password-encrypt(?:ion)?|ascii|\d+) )?{V}",
    ),
    (Number, r"\b(?:masterip|localip) \S+ ipsec {V}"),
    (Number, r"\bfailover key {T}{V}"),
    (Number, r"\bcak {T}{V}"),
    (Word, r"\bsap pmk {V}"),
    // --- certificates -----------------------------------------------------------------
    (
        Number,
        r"\bcrypto (?:ca|pki) (?:import|export) \S+ pkcs12 \S+ {V}",
    ),
    (
        Number,
        r"\bcrypto (?:key|ca|pki) (?:import|export) \S+ (?:\S+ )?(?:exportable )?pem (?:exportable )?(?:terminal|url \S+) (?:(?:3des|des) )?(?:password )?{T}{V}",
    ),
    (Number, r"\buser-pin {T}{V}"),
    (Word, r"\bidtoken {V}"),
    (Number, r"\battribute type password {T}{V}"),
    (Number, r"{C}pin {V}{E}"),
    (Number, r"\bplain-text-password-value {V}"),
    // What a provisioning server is told, a login among it. In hexadecimal it
    // is the address of a controller, and somebody will want to read that.
    (Word, r"\boption (?:43|125) ascii {V}"),
    (Word, r"\blicense keys key {V}"),
    // --- routing, redundancy, time --------------------------------------------------------
    (
        Number,
        r"\b(?:authentication-key|message-digest-key)(?: \d+)?(?: type)?(?: {A})?(?: value| key)? {T}{V}",
    ),
    (Number, r"\bauthentication mode hmac-sha\S* {T}{V}"),
    (
        Number,
        r"\bauthentication-mode (?:md5|sha\S*|hmac-\S+|simple)(?: (?:usual|nonstandard|rfc\d+|\d+))* (?:(?:cipher|plain|simple) )?{V}",
    ),
    (
        Number,
        r"\bprivacy-mode (?:3?des\S*|aes\S*) (?:(?:cipher|simple) )?{V}",
    ),
    (Number, r"\bmd5 \d+ (?:cipher|plain|simple|key) {T}{V}"),
    (Number, r"\bmd5-password (?:cipher|plain) \S+ {V}"),
    (Number, r"\bmsdp password peer \S+ {T}{V}"),
    (
        Number,
        r"\b(?:isis|hello|lsp|area|domain|simple|login|local)[\x20\t-]password (?:{A} )?{T}{V}",
    ),
    (Number, r"\bauthentication key (?:eigrp \d+ )?{T}{V}"),
    (Word, r"\bipsec spi \d+ [^\n]*?\b(?:md5|sha1) (?:\d )?{V}"),
    (
        Word,
        r"\bipsec spi \d+ esp (?:3des|des|aes-cbc(?: \d+)?) (?:\d )?{V}",
    ),
    (Number, r"\bkey-(?:octet-)?string {T}{V}"),
    (
        Number,
        r"\b(?:encrypted-key|key-value|hex-key|md5-key(?: \d+)?) {T}{V}",
    ),
    (
        Number,
        r"\b(?:standby|vrrp|glbp)(?: \d+)?(?: peer)? authentication (?:text |(?:ietf-)?md5 key-string (?:\d )?)?{V}",
    ),
    (Number, r"{C}(?:text-)?authentication {T}{V}{E}"),
    (Word, r"\bhello-authentication ah-md5 (?:\d )?{V}"),
    (Number, r"\bkey-?id \d+ key {T}{V}"),
    (Number, r"{C}key [0-9a-f]+ (?:0|7|8a) {V}"),
    (
        Number,
        r"{C}secret \d+ (?:\d )?{V} (?:receive|transmit|local-time)",
    ),
    (Word, r"auth=(?:key|token),{V}"),
    (Word, r"\bunsupported-transceiver \S+ {V}"),
    (Word, r"\bsyscon address \S+ {V}"),
    (Word, r"\bmobility-manager \S+ user \S+ {V}"),
    // --- wireless -----------------------------------------------------------------------------
    (Word, r"\b(?:wpa-psk|set-key) (?:ascii|hex)\d?(?: \d)? {V}"),
    (Word, r"\bencryption [^\n]*?\bkey \d+ size \S+ (?:\d )?{V}"),
    (Word, r"\b(?:psk hex|dtls psk) {V}"),
    // --- a name that says it, and the value behind a space ------------------------------------
    (
        Number,
        r"{C}[\w.-]*(?:password|passwords|passwd|passphrase|common-pw|[-_]secret|[-_]psk|hexkey|wep-?key\d?|[-_]pass) {T}{V}{E}",
    ),
    (Word, r"{C}[\w-]+-key {T}{V}{E}"),
    (
        Number,
        r"(?:^|[#>/%\]:'\x22] ?)[ \t]*[+-]?[ \t]*(?:(?:no|undo) )?set (?:[^\n]*? )?(?:[\w.-]*(?:password|passwd|passphrase|uploadpass|secret|[-_]psk|phash|pwd|token|[-_]key|keystring)|key|authkey|enckey)(?:\d|-remote|-token|-l[12])?(?: \d+)? {T}{V}",
    ),
    (
        Number,
        r#"\b(?:[\w-]*(?:password|secret|passphrase|[-_]key)|cak|md5 \d+ key) "(?P<secret>(?:[^"\\\r\n]|\\.)*)""#,
    ),
    (
        Word,
        r#"\bkey "(?P<secret>(?:[^"\\\r\n]|\\.)*)"(?:[ \t]*(?:;|$)| [a-z-])"#,
    ),
    (
        Number,
        r"(?:^|[#>:/] )[ \t]*[+-]? ?(?:[\w-]*(?:secret|password|passphrase|[-_]key|community-string)|key|phash) (?P<secret>[^\s;]+);",
    ),
    // YAML needs no quotes round a password with blanks in it.
    (
        Line,
        r"(?:^|[#$>/:] )[ \t]*[+-]?[ \t]*(?:- )?[\w.-]*(?:password|passwd|passphrase|psk|secret):[ \t]+(?P<secret>[^\s\x22'!|>&*{\[][^\r\n]*)$",
    ),
    // --- name=value and name: value ----------------------------------------------------------------
    (Number, r"{N}[ \t]*:?={V}"),
    (Number, r"{N}[ \t]+:?=[ \t]+{V}"),
    (Number, r"{N}[ \t]*:=[ \t]*{V}"),
    (
        Word,
        r#"\b[\w.-]*private[_-]key=(?P<secret>"[^/"\r\n][^"\r\n]*"?|[^/"\s][^\s]*)"#,
    ),
    (Word, r#"(?:^|[\x20\t;{(,."])key={V}"#),
    (Number, r"\bradio \S+ (?:set key |[^\n]*?\bkey=){V}"),
    (Word, r"(?:{C}|: )key:[ \t]+{V}$"),
    (
        Word,
        r"(?:^|[^\w])(?:[\w-]+[-_])?pwd=(?P<secret>[^/\s][^\s]*)",
    ),
    (Number, r"\b(?:sim-)?pin={V}"),
    (Word, r#"\bidentity=(?P<secret>"?[0-9a-f]{10}:0:[^\s]*)"#),
    (
        Word,
        r#"(?:(?:{C}|^[ \t]*[+-]?[ \t]*- |: )key|private[\x20_-]?key|pre-?shared[\x20_-]?key|private|shared)[ \t]*[:=][ \t]*"?(?P<secret>[A-Za-z0-9+/]{42,43}=)"#,
    ),
    (
        Number,
        r#"\b[\w.-]*(?:password|passwd|passphrase|psk|secret|[-_]pass)\b["']?[ \t]*:[ \t]+(?P<secret>"(?:[^"\\\r\n]|\\.)*"?|'[^'\r\n]*'?)"#,
    ),
    (
        Number,
        r"(?:{C}|^[ \t]*[+-]?[ \t]*- |: )[\w.-]*(?:password|passwd|passphrase|psk|secret|[-_]pass):[ \t]+{V}$",
    ),
    (
        Word,
        r"\b[\w.-]*(?:password|passwd|passphrase|psk|secret):[ \t]*(?P<secret>[^\s\x22']*[\d!#%&*@^~?$+][^\s]*)",
    ),
    (
        Word,
        r#""[\w\x20.-]*(?:password|passwd|passphrase|secret|token|api.?key|community(?:.?(?:name|string))?|psk|(?:private|shared|auth|priv|privacy|encryption).?key|(?:auth|priv)_?pass|pwd|webhook)"[ \t]*:[ \t]*(?P<secret>"(?:[^"\\\r\n]|\\.)*"?)"#,
    ),
    (
        Word,
        r#"\\"[\w\x20.-]*(?:password|passwd|passphrase|secret|token|api.?key|community(?:.?(?:name|string))?|psk|(?:private|shared|auth|priv|privacy|encryption).?key|(?:auth|priv)_?pass|pwd)\\"[ \t]*:[ \t]*(?P<secret>\\"(?:[^"\\\r\n]|\\[^"\r\n])*(?:\\")?)"#,
    ),
    (
        Word,
        r":(?:local|global|set) (?:\w*(?:pass|passwd|password|secret|token|psk|pwd|key)\w*|pw) {V}",
    ),
    // --- logins in an address ------------------------------------------------------------------------
    (
        Word,
        r"\b[a-z][a-z0-9+.-]*://[^\s/:@<>]*:(?P<secret>\d*[^\d\s/@<>][^\s<>]*?)@[\w\[({$]",
    ),
    (
        Word,
        r"\b[a-z][a-z0-9+.-]*://[^\s/:@<>]*:(?P<secret>[^\s/<>]+)@[\w\[({$]",
    ),
    (
        Word,
        r#"\bmail[ \t-]server "?[^\s:"]+:(?P<secret>[^\s"]+)@"#,
    ),
    (
        Word,
        r#"[?&;](?:[\w-]*(?:key|token|password|passwd|pass|pwd|secret|auth|signature))=(?P<secret>[^\s&"'<>]+)"#,
    ),
    (
        Word,
        r#"(?:\bhooks\.slack\.com/(?:services|workflows|triggers)|discord(?:app)?\.com/api/webhooks|webhook\.office\.com/webhookb2|/IncomingWebhook|\.logic\.azure\.com[^\s"'<>]*/triggers)/(?P<secret>[^\s"'<>]+?)(?:/IncomingWebhook|[\s"'<>]|$)"#,
    ),
    (Word, r"\bbot(?P<secret>\d{6,12}:[\w-]{20,})"),
    // --- XML ---------------------------------------------------------------------------------------------
    (
        Number,
        r"<(?:[\w-]*(?:password|passwd|passphrase|phash|secret|pwd|psk|community|community-string|pre.?shared.?key|private-key|authentication-key|auth-key|api-?key|token)|key)>(?P<secret>[^<]+)</",
    ),
    // --- files and commands of a server ----------------------------------------------------------------------
    (Anything, r"\b(?:ro|rw)community6? {V}"),
    (Anything, r"\b(?:trapcommunity|defcommunity) {V}"),
    (Anything, r"\bcom2sec6? (?:-Cn \S+ )?\S+ \S+ {V}"),
    (Anything, r"\b(?:trap2?|inform)sink \S+ {V}"),
    (Word, r"\bcreateUser (?:-e \S+ )?\S+ (?:md5|sha\S*) {V}"),
    (
        Word,
        r#"\bcreateUser (?:-e \S+ )?\S+ (?:md5|sha\S*) (?:"[^"\r\n]*"|\S+) (?:des|aes\S*) {V}"#,
    ),
    (Anything, r"\bsnmp[a-z]+ [^\n]*?(?-i:-c) ?{V}"),
    (Word, r"\bsnmp[a-z]+ [^\n]*?(?-i:-A) ?{V}"),
    (Word, r"\bsnmp[a-z]+ [^\n]*?(?-i:-X) ?{V}"),
    (Word, r"\bsshpass (?:-\w+ )*?-p ?{V}"),
    (
        Word,
        r#"\b(?:curl|wget) [^\n]*?(?:-u|--user|--proxy-user)[\x20\t=]*["']?[^\s:"']+:(?P<secret>[^\s"']+)"#,
    ),
    (Word, r"\bldap[a-z]+ [^\n]*?(?-i:-w) ?{V}"),
    (
        Word,
        r#"(?:^|[\s"'])[\w.-]+:(?P<secret>[^\s"']+)["']?[ \t]*\|[^\n]*\bchpasswd\b"#,
    ),
    (Word, r"\b[\w-]+\.psk {V}"),
    (Word, r"\bwpa_passphrase \S+ {V}"),
    (Word, r"\bconnect \S+ key [d:]*\d:{V}"),
    (Word, r"\bradtest \S+ {V}"),
    (Word, r"\bradtest \S+ \S+ \S+ \d+ {V}"),
    (
        Word,
        r"\b(?:auth|auth-trunc|enc|aead) \S*\(\S+ (?P<secret>0x[0-9a-f]+)",
    ),
    (Word, r"\bmacsec [^\n]*?\bkey [0-9a-f]+ {V}"),
    (Word, r"-pass(?:in|out)? pass:{V}"),
    (Word, r":[ \t]*(?-i:PSK|EAP|XAUTH|NTLM|PIN) {V}"),
    // `ss -ti` of a router that speaks BGP: a key for each neighbour.
    (
        Number,
        r"(?:\bmd5keys:|,)[0-9a-f.:]+(?:%[\w.-]+)?/\d+=(?P<secret>[^\s,]+)",
    ),
    (
        Number,
        r"\bevent manager environment \S*(?:pass|pw|secret|key|token|communit)\S* {V}",
    ),
    (Word, r"\b(?:mysql|mariadb)\S* [^\n]*?[ \t](?-i:-p){V}"),
    (Word, r"\bipmitool [^\n]*?(?-i:-P) {V}"),
    (Word, r"\bnet-snmp-[\w-]+ [^\n]*?(?-i:-A) ?{V}"),
    (Word, r"\bnet-snmp-[\w-]+ [^\n]*?(?-i:-X) ?{V}"),
    (Number, r"\b(?:enrollment|proxy) password {T}{V}"),
    (Word, r"\bredis-cli [^\n]*?(?-i:-a) {V}"),
    (Word, r"\b(?:requirepass|masterauth) {V}"),
    (Word, r"\bssh-keygen (?:[^\n]*? )?(?-i:-N) ?{V}"),
    (Word, r"\bssh-keygen (?:[^\n]*? )?(?-i:-P) ?{V}"),
    (Word, r"\bopenssl [^\n]*? (?-i:-[kK]) {V}"),
    (
        Word,
        r#"\bnet use (?:\S+ )?(?:"\\\\[^"\r\n]+"|\\\\\S+) (?:/user:\S+ )?(?P<secret>"[^"\r\n]*"|[^\s/*"]\S*)"#,
    ),
    (
        Word,
        r#"\bnet user \S+ (?P<secret>"[^"\r\n]*"|[^\s/*"]\S*)"#,
    ),
    (Word, r"[ \t]/(?:p|pass|password):{V}"),
    (
        Word,
        r#"\brasdial (?:"[^"\r\n]*"|\S+) [^\s/]\S* (?P<secret>"[^"\r\n]*"|[^\s/*"]\S*)"#,
    ),
    (
        Word,
        r"\b(?:plink|pscp|psftp|putty)\S* [^\n]*?(?-i:-pw) {V}",
    ),
    (
        Word,
        r"\b(?:docker|podman|nerdctl|helm|skopeo|oras)\b[^\n]*? login (?:[^\n]*? )?(?-i:-p) ?{V}",
    ),
    (Word, r"\bncftp\S* (?:[^\n]*? )?(?-i:-p) ?{V}"),
    (Word, r"\blftp (?:[^\n]*? )?(?-i:-u) ?[^\s,]+,{V}"),
    (
        Word,
        r#"\becho (?:-\w+ )?(?P<secret>"[^"\r\n]*"|'[^'\r\n]*'|[^\s"'|]+) ?\|[^\n]*?(?:stdin\b|\bsudo (?:-\S+ )*-S\b|\bcryptsetup\b|\bkinit\b)"#,
    ),
    (
        Word,
        r#"\becho (?:-\w+ )?["']?(?P<secret>[A-Za-z0-9+/]{42,43}=)"#,
    ),
    (Word, r"\b(?:useradd|usermod) [^\n]*?(?-i:-p) {V}"),
    (
        Word,
        r#"\bsmbclient [^\n]*?(?-i:-U) ?["']?[^\s%"']+%(?P<secret>[^\s"']+)"#,
    ),
    // A RouterOS container's environment: the key says what the value is.
    (
        Number,
        r#"\bkey="?[\w.-]*(?:pass|pw|secret|token|key|psk)[\w.-]*"? [^\n]*?\bvalue={V}"#,
    ),
    (Word, r"\bmachine \S+ login \S+ password {V}"),
    (Word, r"\bauth_pass {V}"),
    // pppd's secrets: who, for whom, the secret, from where.
    (
        Number,
        r#"(?:^|[#>$%\]:/] )[ \t]*[+-]?(?:"[^"\r\n]*"|[^\s#*"]\S*) \* (?P<secret>"[^"\r\n]*"|[^\s*"]\S*) (?:\*|-|\d[\d./]*)[ \t]*$"#,
    ),
    // --- what a device shows when it is asked -----------------------------------------------------------------------
    (Number, r"\bkey \S+ -- text (?:\d )?{V}"),
    (
        Number,
        r"\bauthentication (?:is )?(?:text|md5),? (?:key-)?string {V}",
    ),
    (Number, r"\bvtp password ?: ?{V}"),
    (Anything, r"\bcommunity security-?name ?: ?{V}"),
    (Anything, r"\buser ?: ?{V} security model ?: ?v(?:1|2c)\b"),
    (
        Number,
        r"\b(?:encryption|auth|authentication|shared|secret)(?:[\x20-]secret)?[\x20-]key ?: ?{V}",
    ),
    (Number, r"\bauth type ?: ?\S+ key ?: ?{V}"),
    (Anything, r"\bSNMPv(?:1|2c) (?:\{ )?C={V}"),
    (
        Anything,
        r"[ \t]C={V} (?:\{ ?)?(?:Get|Set|Trap|V2Trap|Inform|Report|Response)",
    ),
    // --- in a comment, a note, a message ---------------------------------------------------------------------------
    (Told, r"\b(?:pass|pwd)(?: (?:is|was|now|[:=]))+ {V}"),
    (
        Given,
        r"(?:^|[^\w]){W}(?:'s| (?:(?:for|of|on|at|to|für|von|auf)(?: [^\s:=]+){1,3}? )?(?:is|are|was|were|ist|sind|war|lautet|(?:will|should) be))(?: (?:now|still|today|jetzt|the|default))*(?: ?:)? {V}",
    ),
    (
        Given,
        r"(?:^|[^\w]){W}(?: (?:for|of|on|at|für|von|auf)(?: [^\s:=]+){1,3}?)?(?: \([^()\r\n]{1,40}\))? ?(?::|=|[-=]>|→|➜) ?{V}",
    ),
    (Given, r"(?:^|[^\w]){W} (?:-|–|—) {V}"),
    // `is tulips or daisies`: the second of two, if the first was one.
    (
        Given,
        r"(?:^|[^\w]){W} (?:is|are|ist|sind) [^\s]+ (?:or|and|oder|und) {V}",
    ),
    (
        Given,
        r"(?:^|[^\w]){W} (?:(?:was|is|has been|now) )?(?:changed|set|reset|geändert) (?:to|auf)(?: ?:)? {V}",
    ),
    // The community a note tells. With a colon it may be a route's.
    (
        Given,
        r"\bcommunity(?: string| name)? (?:is|was|[-=]>|→) {V}",
    ),
    // `PASS: …` by itself is a test that went well.
    (
        Given,
        r"\b(?:user|username|usr|login|admin|root)\b[^\n]{0,40}?[^\w]pass ?[:=] ?{V}",
    ),
    (
        Given,
        r"{AR}(?: [^\s:=]+){0,3}?(?: (?:هي|هو|هى)(?: ?:)? | ?(?::|=|[-=]>|[→←]) ?)[\x20\u{200e}\u{200f}\u{2066}-\u{2069}]*{V}",
    ),
    (Told, r"{AR} {V}"),
    // A word in other letters, in the middle of an Arabic sentence.
    (
        Given,
        r"(?:{AR}|(?:^|[^\u{600}-\u{6ff}])(?:ال)?باس) (?P<secret>[A-Za-z0-9]\S*)",
    ),
    (
        Given,
        r"(?:^|[^\u{600}-\u{6ff}])(?:ال)?باس(?: هو)? ?[:=]? ?(?P<secret>[A-Za-z0-9]\S*)",
    ),
    (Told, r"(?:^|[^\w=-])pw {V}"),
    // What a RouterOS hands out may be anything, a provisioning password too.
    (
        Anything,
        r"/(?:ip|ipv6)[ /]dhcp-(?:server|client)[ /]option[ /][^\n]*? value={V}",
    ),
    // --- a table, a list, a command that a person copied --------------------------------------------------------
    (Number, r"{N}[ \t]?\.{3,}[ \t]*{V}"),
    (Told, r"{N} ?\| ?{V}"),
    (
        Given,
        r"\b(?:password|passphrase|secret|community(?: string)?) (?P<secret>'[^'\r\n]+')",
    ),
    // --- headers, tokens, hashes, wherever they stand -------------------------------------------------------------
    (
        Word,
        r#"\bauthorization["']?[ \t]*[:=][ \t]*["']?(?:bearer|basic|token|digest) (?P<secret>[^\s"']+)"#,
    ),
    (
        Word,
        r#"\b(?:x-[\w-]*(?:token|key)|x?-?api[_-]?key)["']?[ \t]*[:=][ \t]*["']?(?P<secret>[^\s"',]+)"#,
    ),
    (Word, r"(?P<secret>%\^%#.+?%\^%#)"),
    (Word, r"(?P<secret>%@%@.+?%@%@)"),
    (Word, r"(?P<secret>%\$%\$.+?%\$%\$)"),
    (Word, r"(?P<secret>%#%#.+?%#%#)"),
    (
        Word,
        r#"(?P<secret>\$(?:1c?|5|6|7|8|9|14|y|gy|2[abxy]|apr1|sha\d*|[ch]\$\d)\$[^\s";<':]{4,})"#,
    ),
    (Word, r"\b(?P<secret>(?-i:AKIA|ASIA)[0-9A-Z]{16})\b"),
    (
        Word,
        r"\b(?P<secret>eyJ[A-Za-z0-9_-]{10,}\.[A-Za-z0-9_-]{10,}\.[A-Za-z0-9_-]{10,})",
    ),
    (
        Word,
        r"\b(?P<secret>(?:gh[pousr]_[A-Za-z0-9]{20,}|github_pat_\w{20,}|glpat-[\w-]{16,}|xox[abeprs]-[\w-]{10,}|sk-[\w-]{20,}|AIza[\w-]{30,}))",
    ),
];

/// What a line has to hold for a rule to find anything in it.
///
/// A configuration is mostly interfaces and addresses, and a log mostly
/// links going up and down: one look for these in the whole text spares
/// every rule the lines that have none. Each corpus line is found by it, and
/// a rule that needs a word of its own is no use before that word is here.
const WORDS: &str = concat!(
    r"pass|pwd|secret|key|communit|psk|token|auth|cipher|pmk|cak\b|pin=|securityname|usm-user",
    r"|user-pin|nthash|phash|mgmt-user|snmp|snmpwalk|com2sec|sink|trap-group|createuser|://|\$[0-9a-z]{1,4}\$",
    r"|\bpin\b|dhcp-(?:server|client)[ /]option",
    r"|%\^%#|%@%@|%\$%\$|%#%#|akia|asia|eyj|gh[pousr]_|github_pat|glpat|xox[abeprs]-|\bsk-|aiza",
    r"|\bbot\d|hooks\.slack|webhook|curl |wget |ldap|radtest|aead |\benc |ipsec|sap |pkcs12|\bpem\b",
    r"|aaa-server|identity=|mail server|unsupported-transceiver|syscon|mobility-manager",
    r"|security model|event manager env|mail-server|mysql|mariadb|ipmitool|redis-cli|smbclient|useradd|usermod",
    r"|create account|net-snmp-c|mgmtuser|netuser|v3user|enablesecret",
    r"|kennwort|كلم|ورد|رمز|رقم|باس|مفتاح|\bC=|/p:|echo |plink|pscp|psftp|putty|docker|podman|nerdctl|helm|skopeo|oras|ncftp|lftp",
    r"|net use|net user|rasdial|ssh-keygen|openssl|option (?:43|125) ascii|\bpin\b",
    r"|common-pw|\bpw\b|md5keys|private|shared|\beap\b|md5 |privacy-mode|session-key|community|xauth|[ \t]\*[ \t]",
);

pub(super) static BUILTIN: LazyLock<Vec<Rule>> = LazyLock::new(|| {
    RULES
        .iter()
        .map(|(sure, pattern)| Rule {
            regex: compile(pattern).expect("a built-in rule compiles"),
            sure: *sure,
        })
        .collect()
});

pub(super) static WORTH_A_LOOK: LazyLock<Regex> = LazyLock::new(|| {
    RegexBuilder::new(WORDS)
        .case_insensitive(true)
        .unicode(false)
        .build()
        .expect("the words compile")
});

fn compile(pattern: &str) -> Result<Regex, regex::Error> {
    let begins = concat!(
        r"(?:^[ \t]*(?:[+!#-][ \t]*)?|[#>$%\]|][ \t]*|\bcommand[ \t]*[:=][ \t]*|(?:^|[ \t=(:;])\\?[\x22'`][ \t]*|[;{][ \t]*",
        r"|[ \t]/[ \t]+)(?:(?:no|do|undo|set)[ \t]+)?"
    );
    // A class of its own is written out (`[ \t]`, `[\x20;]`) and stays.
    let pattern = pattern
        .replace(r"[ \t]", "\u{1}")
        .replace(" ?", "\u{1}*")
        .replace(' ', "\u{1}+")
        .replace('\u{1}', r"[ \t]")
        .replace("{TT}", TYPES)
        .replace("{T}", &format!(r"(?:text[ \t]+)?(?:{TYPES}[ \t]+)?"))
        .replace("{A}", ALGORITHM)
        .replace("{N}", NAMES)
        .replace("{W}", WRITTEN)
        .replace("{AR}", ARABIC)
        .replace("{Q}", r#"(?:"[^"\r\n]*"|\S+)"#)
        .replace("{C}", begins)
        .replace("{E}", r"(?:[ \t]*$|[ \t]*\(|[ \t]*<cr>)")
        .replace("{V}", VALUE)
        // Commands are ASCII, and the tables of all the letters there are
        // would make each rule fifty times its size. What is no ASCII in a
        // value is part of the value, a no-break space included.
        .replace(r"\w", "[0-9A-Za-z_]")
        .replace(r"\d", "[0-9]")
        .replace(r"\S", r"[^ \t\r\n]")
        .replace(r"\s", r"[ \t\r\n]")
        .replace(r"\b", r"(?-u:\b)");
    RegexBuilder::new(&pattern)
        .case_insensitive(true)
        .multi_line(true)
        .crlf(true)
        .size_limit(4 << 20)
        .build()
}

/// Words that stand where a value may and are never one, whatever follows.
const NEVER: &[&str] = &[
    // the names of algorithms
    "md5",
    "sha",
    "sha1",
    "sha256",
    "sha384",
    "sha512",
    "sha-1",
    "sha-2",
    "sha-256",
    "sha-512",
    "hmac-md5",
    "hmac-sha-256",
    "aes",
    "aes128",
    "aes192",
    "aes256",
    "aes-128",
    "aes-192",
    "aes-256",
    "des",
    "des56",
    "3des",
    "ascii",
    "aes-cbc",
    // other ways to be let in
    "key-chain",
    "keychain",
    "public-key",
    "publickey",
    "keyboard-interactive",
    "shared-secret",
    "pre-share",
    "pre-shared-key",
    "rsa-sig",
    "rsa-encr",
    "ecdsa-sig",
    "message-digest",
    "null",
    "none",
    "local",
    "aaa",
    "scheme",
    "dot1x",
    "mab",
    "chap",
    "pap",
    "eap",
    "open",
    "periodic",
    "psk",
    "sae",
    "password-prompt",
    "certificate",
    "authenticator",
    "required",
    "optional",
    "keyed-md5",
    "webauth",
    "ldap",
    "radius",
    "tacacs+",
    "kerberos",
    "gssapi",
    // what follows a host, a key's number or a server
    "prefer",
    "preferred",
    "iburst",
    "burst",
    "source",
    "source-interface",
    "use-vrf",
    "minpoll",
    "maxpoll",
    "no-export",
    "no-advertise",
    "no-peer",
    "internet",
    "local-as",
    "trusted",
    "send-lifetime",
    "accept-lifetime",
    "start-time",
    "key-string",
    "cryptographic-algorithm",
    // what a person or a program writes about a secret
    "mismatch",
    "exchange",
    "expired",
    "incorrect",
    "invalid",
    "changed",
    "reset",
    "recovery",
    "failed",
    "failure",
    "rejected",
    "refused",
    "accepted",
    "missing",
    "entered",
    "updated",
    "authentication",
    "verification",
    "strength-check",
    "min-length",
    "minimum-length",
    "configuration-control",
    "non-plaintext-sha256",
    "(hidden)",
    "(default)",
    "<cr>",
    "enable",
    "disable",
    "{",
    "}",
    "[",
    "]",
    "|",
    "=",
    ":",
    ";",
    "-",
    "--",
    "->",
    "-->",
    "=>",
    "\u{2192}",
    "\\",
    "yes",
    "no",
    "true",
    "false",
    "print",
    "succeeded",
    "successful",
    "inheritance-disable",
    // which of a radio's keys is in use
    "key-0",
    "key-1",
    "key-2",
    "key-3",
    // what is shown where a key would be
    "off",
    "configured",
    "unset",
    "wep-40",
    "wep-104",
    "wep-128",
];

/// Words that are no value when the line goes on behind them.
const WITH_MORE: &[&str] = &[
    "address",
    "hostname",
    "host",
    "ip",
    "ipv4",
    "ipv6",
    "level",
    "encryption",
    "history",
    "aging",
    "length",
    "composition",
    "complexity",
    "format",
    "policy",
    "profile",
    "lifetime",
    "warntime",
    "gracetime",
    "timeout",
    "retransmit",
    "port",
    "auth-port",
    "acct-port",
    "time-window",
    "dyn-authorization",
    "version",
    "vrf",
    "user",
    "group",
    "type",
    "algorithm",
    "options",
    "secret",
    "password",
    "key",
    "key-id",
    "text",
    "encrypted",
    "clear",
    "cipher",
    "simple",
    "plain",
    "plaintext",
    "ciphertext",
    "hex",
    "hexadecimal",
    "ascii-text",
    "ckn",
    "cak",
    "encrypted-cak",
    "local",
    "remote",
    "fallback",
    "option",
    "index",
    "traps",
    "trap",
    "informs",
    "inform",
    "community",
    "read",
    "write",
    "read-only",
    "read-write",
    "priv",
    "auth",
    "noauth",
    "role",
    "manager",
    "operator",
    "level-1",
    "level-2",
    "set",
    "add",
    "print",
    "remove",
    "export",
    "find",
    "edit",
    "server",
    "mode",
    "chain",
    "config-key",
    "source",
    "generate",
    "authorization",
    "clients",
    "members",
    "with",
    "account",
    "servers",
    "user-name",
    "sha1",
    "sent-username",
    "exportable",
    "pem",
    "terminal",
    "minimum",
    "maximum",
    "string",
    "name",
    "access-list",
    "inbound",
    "outbound",
    "view",
    "pass-phrase",
    "key-value",
    "encrypted-key",
    "enc",
    "udp-port",
    "peer",
    "size",
    "usage",
    "data",
    "password6",
    "auth-pass",
    "priv-pass",
];

/// What stands behind a password on the same line, and is no part of it.
const TRAILERS: &[&str] = &[
    "encrypted",
    "nt-encrypted",
    "pbkdf2",
    "level",
    "privilege",
    "role",
    "secret",
    "password",
    "hidden",
    "access-class",
    "access-limit",
    "store-local",
    "realm",
    "idle-time",
    "group",
    "view",
    "autocommand",
    "nopassword",
    "profile",
    "service",
    "algorithm",
    "authentication",
    "accounting",
    "authorization",
    "timeout",
    "retransmit",
    "port",
    "auth-port",
    "acct-port",
    "vrf",
    "oobm",
    "dyn-authorization",
    "time-window",
    "single-connection",
    "priority",
    "weight",
    "key-id",
    "clearpass",
    "tracking",
    "cryptographic-algorithm",
    "accept-lifetime",
    "send-lifetime",
    "fallback",
    "enablesecret",
];

/// The small words of a sentence: what follows a password in one.
const PROSE: &[&str] = &[
    "is", "was", "are", "were", "be", "been", "for", "must", "should", "has", "have", "had", "not",
    "cannot", "can", "could", "will", "would", "may", "too", "of", "on", "in", "to", "at", "from",
    "and", "or", "that", "which", "when", "if", "then", "by", "via", "the", "a", "an", "as", "it",
    "you", "we", "before", "after", "until", "does", "did", "do", "so", "but", "than", "only",
    "here", "there", "with", "without", "under", "over", "into", "stored", "never",
];

/// What a sentence about a password goes on with, in the languages people
/// here write their notes in.
static GOES_ON: LazyLock<HashSet<&str>> = LazyLock::new(|| {
    include_str!("notes.txt")
        .lines()
        .filter(|line| !line.starts_with('#'))
        .flat_map(str::split_whitespace)
        .collect()
});

/// What stands before a word that is being talked about, not set.
static TALKED_ABOUT: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        // `-A` is an option and no article.
        r"(?i)(?:^|[^\w-])(?:or|and|the|an?|your|his|her|their|its|this|that|wrong|invalid|bad|correct|incorrect|shared|failed|accepted|any|each|every|of|for|with|without|by|via|using|check)[ \t]+(?:[\w-]+[ \t]+)?[\w-]+[ \t]+$",
    )
    .expect("the words compile")
});

/// Who is called `shared`, `any` or `A` has a password like everybody else.
static SET_FOR: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?i)(?:\b(?:username|local-user)|\bset[ \t].*[ \t](?:[\w-]*profile|user|users|client|server|group))[ \t]+[\w-]+[ \t]+[\w-]+[ \t]+$",
    )
    .expect("the words compile")
});

/// A command that sets a password and has said how it is written. What
/// follows is the password, be it `enable`, `local` or `12`.
static TYPED: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?i)\b(?:enable|username[ \t]+\S+(?:[ \t]+privilege[ \t]+\d+)?)[ \t]+(?:password|secret)[ \t]+[05-9][ \t]+$",
    )
    .expect("the words compile")
});

/// A wireless controller says what is done with a community, and for whom a
/// password is, before it says which.
static CONTROLLER: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?i)\b(?:config[ \t]+(?:snmp[ \t]+community|(?:mgmtuser|netuser)[ \t]+password)|mgmtuser[ \t]+add[ \t]+username)[ \t]+$",
    )
    .expect("the words compile")
});

/// Where a line becomes somebody's own words.
static OWN_WORDS: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r#"(?i)(?:^|[\s/"';:])(?:description|remark|contact|location|comments?|alias|banner|sysdescr)(?:[ \t]+|=)"#,
    )
    .expect("the words compile")
});

/// Is `value`, found by a rule that is `sure` of its place, a secret?
/// `before` is the line up to it, `after` the line behind it.
pub(super) fn is_one(sure: Sure, before: &str, value: &str, quoted: bool, after: &str) -> bool {
    if value.is_empty() || value.chars().all(|ch| ch == '\\' || ch == '"') {
        return false;
    }
    if sure != Line && TYPED.is_match(before) {
        return !is_a_variable(value);
    }
    let digits = value.chars().all(|ch| ch.is_ascii_digit());
    if digits && value.len() < if sure == Word { 6 } else { 3 } {
        return false;
    }
    if sure == Told {
        return (digits && value.len() > 3)
            || looks_like_a_credential(value)
            || looks_made_up(value);
    }
    if sure == Given {
        return is_given(before, value, quoted);
    }
    if sure == Line && !is_a_sentence_of_secrets(before, value) {
        return false;
    }
    // `public-key "ssh-ed25519 …"`: what everybody may know.
    let name = before.trim_end_matches(|ch: char| ch.is_ascii_digit() || " \t=:\"'".contains(ch));
    if ends_with_any(
        name,
        &[
            "public-key",
            "public_key",
            "pubkey",
            "publickey",
            "public key",
            // Of a route: `Extended Community: RT:65000:1`.
            "extended community",
            "extcommunity",
            "ext-community",
            "large community",
        ],
    ) {
        return false;
    }
    // `key=DB_PASS value=…`: the name of a setting, whose value is asked for
    // by itself.
    if (before.ends_with("key=") || before.ends_with("key=\""))
        && (after.contains(" value=") || value.contains(";value="))
    {
        return false;
    }
    if CONTROLLER.is_match(before) && after.starts_with([' ', '\t']) {
        return false;
    }
    // `private_key="/etc/cert/host.key"`: where it lies, not what it is.
    if name.to_ascii_lowercase().ends_with("key") && is_a_path(value) {
        return false;
    }
    // Nobody's words have a `://user:` in them; an address has.
    let in_an_address = before
        .rsplit([' ', '\t'])
        .next()
        .is_some_and(|word| word.contains("://"));
    if in_own_words(before) && !in_an_address && !looks_like_a_credential(value) {
        return false;
    }
    if sure == Anything {
        return !is_a_variable(value);
    }
    let lower = value.to_ascii_lowercase();
    let word = lower.trim_end_matches([',', '.', ':', ';', ')', '!', '?', '"', '\'', '\\']);
    if !quoted {
        if NEVER.contains(&word)
            || NEVER.contains(&value)
            || is_an_algorithm(word)
            || PROSE.contains(&word)
        {
            return false;
        }
        let more = !after
            .trim_matches([' ', '\t', '\r', '\'', '"', ';', '.'])
            .is_empty();
        if more && WITH_MORE.contains(&word) {
            return false;
        }
        if is_plain_word(value) && TALKED_ABOUT.is_match(before) && !SET_FOR.is_match(before) {
            return false;
        }
    }
    // An address is where a secret goes; a pair of numbers is the community
    // of a route.
    value.parse::<std::net::IpAddr>().is_err() && !is_of_a_route(value)
}

/// What somebody wrote behind `the password is`: the password, or the rest of
/// a sentence about it?
fn is_given(before: &str, value: &str, quoted: bool) -> bool {
    let word = value
        .trim_matches(|ch: char| !ch.is_alphanumeric())
        .to_lowercase();
    // `-`, `***`, `?`: there is nothing here.
    if word.is_empty() || is_a_variable(value) || is_of_a_route(value) {
        return false;
    }
    // `PWD=/home/joe`: where somebody is.
    let name = before.trim_end_matches([' ', '\t', '=', ':']);
    if ends_with_any(name, &["pwd"]) && value.starts_with('/') {
        return false;
    }
    if value.parse::<std::net::IpAddr>().is_ok() {
        return false;
    }
    // `is wrong or expired`: the second word is what the first one was.
    let mut words = before.split_whitespace().rev();
    if words
        .next()
        .is_some_and(|last| matches!(&*last.to_lowercase(), "or" | "and" | "oder" | "und"))
        && !words.next().is_some_and(|first| is_given("", first, false))
    {
        return false;
    }
    if quoted || looks_like_a_credential(value) {
        return true;
    }
    !(GOES_ON.contains(word.as_str())
        || PROSE.contains(&word.as_str())
        || NEVER.contains(&word.as_str())
        || is_an_algorithm(&word)
        || is_a_type(&word))
}

/// `65000:100`, and the large ones of three numbers. Of more, it is the digest
/// of a key that has no letter in it.
fn is_of_a_route(value: &str) -> bool {
    let value = value.trim_matches(['<', '>', ',']);
    (2..=3).contains(&value.split(':').count())
        && value.split(':').all(|number| {
            (1..=10).contains(&number.len()) && number.bytes().all(|b| b.is_ascii_digit())
        })
}

/// `0x01$(CLIENT_MAC)`: what the device fills in itself.
pub(super) fn is_a_variable(value: &str) -> bool {
    static VARIABLE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"^(?:0x[0-9a-fA-F]+)?\\?\$\([A-Z_]+\)$").expect("the variable compiles")
    });
    VARIABLE.is_match(value)
}

/// Several words that are one password, and not a password with the rest of
/// its command, or a sentence. One word alone is for the other rules.
fn is_a_sentence_of_secrets(before: &str, value: &str) -> bool {
    // `Password (console): …`: where it is for, and then the password.
    if value.starts_with('(') && value.contains("):") {
        return false;
    }
    let words: Vec<String> = value
        .split_whitespace()
        .map(str::to_ascii_lowercase)
        .collect();
    let Some((first, rest)) = words.split_first() else {
        return false;
    };
    let first = first.as_str();
    !rest.is_empty()
        // `executed the 'enable password …' command.`
        && !value.contains(['"', '\''])
        && !(GOES_ON.contains(first) || NEVER.contains(&first) || PROSE.contains(&first) || WITH_MORE.contains(&first))
        && !is_a_type(first)
        // `key 0a1b 7 …`: its name, how it is written, and then the key.
        && !(rest.len() > 1 && rest[0].len() < 3 && is_a_type(&rest[0]) && ends_with_any(before.trim_end(), &["key"]))
        && !rest.iter().any(|word| {
            TRAILERS.contains(&word.as_str())
                || word
                    .split_once('=')
                    .is_some_and(|(name, _)| !name.is_empty())
        })
}

fn is_a_type(word: &str) -> bool {
    static TYPE: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(&format!(r"^{TYPES}$")).expect("the types compile"));
    TYPE.is_match(word)
}

fn is_an_algorithm(word: &str) -> bool {
    ["hmac-", "cmac-", "aes-", "sha-", "sha2-", "sha3-"]
        .iter()
        .any(|family| word.starts_with(family))
        || word
            .strip_prefix("sha")
            .is_some_and(|size| size.bytes().all(|b| b.is_ascii_digit()))
}

fn ends_with_any(text: &str, ends: &[&str]) -> bool {
    ends.iter().any(|end| {
        text.len()
            .checked_sub(end.len())
            .and_then(|at| text.get(at..))
            .is_some_and(|tail| tail.eq_ignore_ascii_case(end))
    })
}

/// Does `before` end in the middle of words somebody wrote?
fn in_own_words(before: &str) -> bool {
    OWN_WORDS.find_iter(before).any(|found| {
        let words = &before[found.end()..];
        match words.strip_prefix(['"', '\'']) {
            // `comment="core / edge" secret=…`: closed again.
            Some(quoted) => !quoted
                .char_indices()
                .any(|(at, ch)| matches!(ch, '"' | '\'') && !quoted[..at].ends_with('\\')),
            // `contact=noc community=…`: one word, and then the next setting.
            None if found.as_str().ends_with('=') => !words.contains([' ', '\t']),
            None => true,
        }
    })
}

fn is_a_path(value: &str) -> bool {
    value.starts_with('/')
        && value.len() != 44
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'/' | b'.' | b'_' | b'-'))
}

fn is_plain_word(value: &str) -> bool {
    value
        .chars()
        .all(|ch| ch.is_ascii_alphabetic() || matches!(ch, ',' | '.' | '-' | ':' | ';'))
}

/// Six characters or more, with a sign or a capital where no word has one.
fn looks_made_up(value: &str) -> bool {
    let word = value.trim_end_matches(|ch: char| !ch.is_alphanumeric());
    word.chars().count() >= 6
        && (word.contains(|ch| "!#$%&*@^~?+=_".contains(ch))
            || word
                .chars()
                .zip(word.chars().skip(1))
                .any(|(one, next)| one.is_lowercase() && next.is_uppercase()))
}

/// Six characters or more, and not only letters: what nobody writes in a
/// description by accident.
fn looks_like_a_credential(value: &str) -> bool {
    value.chars().count() >= 6
        && value.chars().any(|ch| ch.is_ascii_digit())
        && value.chars().any(|ch| ch.is_alphabetic())
}
