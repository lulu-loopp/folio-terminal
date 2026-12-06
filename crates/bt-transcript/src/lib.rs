//! Canonical frozen transcript and mutable staging primitives.

#![cfg_attr(test, allow(clippy::disallowed_methods))]
// Every `stderr` line goes to the writer that owns where `stderr` points, never written by the
// thread that said it (T-TRACE-SINK-OFF-THE-CALLING-THREAD): `bt-app`'s `diagnostics::stderr_line`, or
// the road `fn main` installs in a crate below it. `stdout` is the same file in a Log run, so no
// product line goes there either. Tests: `clippy.toml`'s `allow-print-in-tests`.
#![deny(clippy::print_stderr)]
#![deny(clippy::print_stdout)]

use std::{collections::VecDeque, num::NonZeroUsize, sync::Arc};

use bitflags::bitflags;
use unicode_properties::{GeneralCategoryGroup, UnicodeGeneralCategory};
use unicode_segmentation::UnicodeSegmentation;

pub mod paths;
pub mod search;

pub const DEFAULT_STAGING_QUOTA: NonZeroUsize = NonZeroUsize::new(4096).unwrap();
/// Spike-only value; M0 must replace it with a measured or configured quota.
pub const SPIKE_DEFAULT_FROZEN_QUOTA: NonZeroUsize = NonZeroUsize::new(100_000).unwrap();

/// How many bytes of pane memory one line of the reader's chosen capacity buys
/// (`docs/DESIGN.md` §1.3, §7.1.6g ③).
///
/// **The reader's unit stays lines.** `Scrollback` on the Terminal page counts
/// lines, `settings.json` stores lines, and nothing here adds a knob. This is the
/// engineering ceiling standing behind that answer: `frozen_quota × this` is the
/// most frozen history one pane may hold, and when a pane's lines are wide enough
/// that the ceiling arrives first, [`TranscriptStore`] evicts from the oldest end
/// through the same road a line-count overflow already takes.
///
/// **The number is the published ladder times a margin, not a taste.** §7.1.6g
/// costed one 80-column frozen line and read the ladder off it — 25,000 through
/// 200,000 lines is "about 14 MB to 112 MB a pane". This build measures that same
/// line at 620 bytes (`the_shape_of_a_frozen_line_is_measured_not_remembered`), so
/// 2,048 is **3.3x** the shape the ladder was costed on, and the whole ladder sits
/// under the ceiling it derives: what a pane may hold runs 48 MiB to 391 MiB while
/// what §7.1.6g promises runs 15 MB to 124 MB.
///
/// The margin is spent on the things a plain ASCII line has none of. Measured on
/// this build: a coloured, hyperlinked 80-column line costs 1,244 bytes, and the
/// heaviest 80-column shape there is — a new colour every fourth column, 20 style
/// runs — costs 1,684. So an ordinary pane still gets every line its capacity
/// promised, and the ceiling only overtakes the reader's number when the *average*
/// logical line passes ~363 columns of filled plain text. A history that averages
/// that for 100,000 consecutive lines is a flood, not a session.
///
/// **A `StyleSpan` that grows re-opens this number**, which is why the test
/// asserts the 2,000 rather than describing it: at 72 bytes a span, twenty of them
/// are most of the ceiling, and the arithmetic has to be re-derived rather than
/// remembered the next time that struct gains a field.
///
/// What it stops is the shape the ladder never costed: a program printing 4,000
/// characters to a line joins 50 physical rows into one logical line of 20,232
/// bytes, and 100,000 of those is 1.88 GiB in a single pane. Under this ceiling
/// the same flood settles at 195 MiB, roughly 10,100 lines deep.
pub const FROZEN_BYTES_PER_LINE: usize = 2048;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct HyperlinkRange {
    pub byte_start: usize,
    pub byte_end: usize,
}

/// Recognize deliberately narrow bare web URLs without changing transcript source text.
///
/// Candidates must begin at a scheme boundary ([`is_url_leading_boundary`]), use `http://` or
/// `https://`, and contain an unambiguous host. In particular, single-label hosts are rejected
/// except for the explicitly supported `localhost` development case. A candidate ends at the first
/// byte that cannot be part of an address ([`is_url_terminator`]) or before a bracket it opens and
/// never closes ([`unclosed_bracket_cut`]), and trailing prose punctuation is then released.
///
/// A candidate that is refused still owns its text ([`http_scheme_spans`], §7.1.5k ④): the scan
/// resumes after it, so an address quoted inside a refused one (`http://intranet/?next=http://…`)
/// is never offered as if it stood on its own.
pub fn detect_http_urls(text: &str) -> Vec<HyperlinkRange> {
    let bytes = text.as_bytes();
    let mut ranges = Vec::new();
    let mut cursor = 0usize;
    while cursor < bytes.len() {
        let Some(scheme_len) = http_scheme_len(&bytes[cursor..]) else {
            cursor += 1;
            continue;
        };
        if cursor != 0 && !is_url_leading_boundary(bytes[cursor - 1]) {
            cursor += scheme_len;
            continue;
        }
        let token_end = cursor + url_token_len(&text[cursor..], scheme_len);
        let end = release_url_tail(&text[cursor..token_end]) + cursor;
        if bare_http_url_is_valid(&text[cursor..end], scheme_len) {
            ranges.push(HyperlinkRange {
                byte_start: cursor,
                byte_end: end,
            });
            cursor = end;
        } else {
            cursor = token_end;
        }
    }
    ranges
}

/// Where every `http(s)://` token on one line **starts and stops**, whether or not it turns out to
/// be an address this window would offer.
///
/// Ownership, not recognition (§7.1.5k ④). A scheme declares that the text behind it is addressed
/// the scheme's way, and that declaration stands even when the address is one we refuse: the
/// `D:\case\a.txt` inside `http://localhost:3000/?file=D:\case\a.txt` is a query parameter of
/// somebody else's server and is not this machine's file, so no path scan may claim it. Reading
/// that off [`detect_http_urls`] instead would be exactly wrong — that scan drops the address here,
/// which is precisely when the nested claim would appear.
#[must_use]
pub fn http_scheme_spans(text: &str) -> Vec<HyperlinkRange> {
    let bytes = text.as_bytes();
    let mut spans = Vec::new();
    let mut cursor = 0usize;
    while cursor < bytes.len() {
        let Some(scheme_len) = http_scheme_len(&bytes[cursor..]) else {
            cursor += 1;
            continue;
        };
        if cursor != 0 && !is_url_leading_boundary(bytes[cursor - 1]) {
            cursor += scheme_len;
            continue;
        }
        let end = cursor + url_token_len(&text[cursor..], scheme_len);
        spans.push(HyperlinkRange {
            byte_start: cursor,
            byte_end: end,
        });
        cursor = end;
    }
    spans
}

/// How long the `http(s)://` token at the start of `rest` is: up to the first byte that cannot
/// belong to an address ([`is_url_terminator`]), and then **before the first bracket the token
/// opens and never closes** ([`unclosed_bracket_cut`]).
///
/// The first `scheme_len` bytes are the scheme itself and are never cut.
fn url_token_len(rest: &str, scheme_len: usize) -> usize {
    let bytes = rest.as_bytes();
    let mut end = scheme_len;
    while end < bytes.len() && !is_url_terminator(bytes[end]) {
        end += 1;
    }
    unclosed_bracket_cut(&rest[..end]).max(scheme_len)
}

/// Where an address ends when it opens a `(` or `[` it never closes: **before that bracket**.
///
/// An address may carry brackets — every Wikipedia disambiguation link is
/// `https://en.wikipedia.org/wiki/Foo_(bar)` — but it carries them in pairs. A `(` whose `)` is
/// not inside the candidate is the sentence opening an aside right after the address, as in
/// `http://127.0.0.1:8765/sheets/services.html(Mac 外观加 ?face=mac)` (owner report 2026-09-28):
/// read as part of the address it is `…services.html(Mac`, prose glued onto a working link, the
/// cut/glued address §7.1.5k calls the worst place to be wrong. So the class rule is the pair
/// rule: a bracket that closes inside the candidate stays, and the first one that never does ends
/// the address. The mirror case — a closing bracket the address never opened — is
/// [`release_url_tail`]'s.
fn unclosed_bracket_cut(candidate: &str) -> usize {
    let mut open: Vec<(u8, usize)> = Vec::new();
    for (index, byte) in candidate.bytes().enumerate() {
        match byte {
            b'(' | b'[' => open.push((byte, index)),
            b')' | b']' => {
                let opener = if byte == b')' { b'(' } else { b'[' };
                if open.last().is_some_and(|(top, _)| *top == opener) {
                    open.pop();
                }
            }
            _ => {}
        }
    }
    open.first().map_or(candidate.len(), |(_, index)| *index)
}

/// Release the prose an address swallowed at its end: an opening bracket it never closes and
/// everything behind it ([`unclosed_bracket_cut`]), sentence punctuation, and a closing bracket
/// **only when it closes one the address never opened**.
///
/// Stripping every trailing `)` is what turned `see (https://host/a_(b)?x=(c)).` into a link to
/// `https://host/a_(b)?x=(c` — a shorter address that works and goes somewhere else. Counting is
/// the whole fix: an address that opened a bracket may close it, and the one left over belongs to
/// the sentence. `]` is counted the same way, so `[https://host/a]` yields `https://host/a`.
fn release_url_tail(candidate: &str) -> usize {
    let bytes = candidate.as_bytes();
    let mut end = unclosed_bracket_cut(candidate);
    while end > 0 {
        match bytes[end - 1] {
            b'.' | b',' | b';' | b':' | b'!' | b'?' => end -= 1,
            close @ (b')' | b']') => {
                let opener = if close == b')' { b'(' } else { b'[' };
                let opened = bytes[..end].iter().filter(|byte| **byte == opener).count();
                let closed = bytes[..end].iter().filter(|byte| **byte == close).count();
                if closed <= opened {
                    break;
                }
                end -= 1;
            }
            _ => break,
        }
    }
    end
}

/// Recognize deliberately conservative **scheme-less** bare domains — `microsoft.com/x`,
/// `github.com/a/b`, `example.com` — without changing transcript source text.
///
/// This is the sibling of [`detect_http_urls`] for the address an agent writing CJK prose reaches
/// for most: a host with no `http(s)://` in front of it (§7.38). It is held to a far narrower gate
/// than a schemed URL, because a schemed URL announced itself and a bare host is a guess:
///
/// * the host's last label must be a **known TLD** ([`is_known_tld`]) — a short, curated table of
///   the common ones, never "any dotted pair", which would light `file.txt`, `v2.0` and `a.b`;
/// * the host is a valid DNS name of at least two labels ([`valid_dns_name`]);
/// * a candidate begins only at a prose boundary ([`is_domain_leading_boundary`]) and ends at the
///   first byte that cannot belong to an address ([`is_url_terminator`]), with trailing prose
///   punctuation released exactly as a URL's is ([`release_url_tail`]);
/// * no candidate begins inside an `http(s)://` token ([`http_scheme_spans`]): a scheme owns its
///   text even when its address is refused (§7.1.5k ④), so the `example.com` of
///   `http://intranet/?next=example.com` is that address's query, not a host of its own.
///
/// The range is the printed text; the caller prepends `https://` to open it, so a recognized domain
/// becomes the same object a schemed URL is and is routed by one table (§7.38). A port or a
/// userinfo `@` disqualifies the candidate — both are ambiguous without a scheme, so a host wearing
/// one is left to the schemed scan (`localhost:5173` therefore stays that scan's business).
pub fn detect_bare_domains(text: &str) -> Vec<HyperlinkRange> {
    // A bare domain needs a dot for its TLD and cannot exist on a line without one. Most program
    // output that carries no address still carries a sentence's dots, so this only spares the truly
    // dotless line — but it is free, and it is honest about the equivalence.
    if !text.as_bytes().contains(&b'.') {
        return Vec::new();
    }
    let bytes = text.as_bytes();
    let scheme_spans = http_scheme_spans(text);
    let mut next_span = 0usize;
    let mut ranges = Vec::new();
    let mut cursor = 0usize;
    while cursor < bytes.len() {
        // The spans are ordered and disjoint, and the cursor only moves forward, so one index walks
        // them: a span wholly behind the cursor is done, and a cursor inside one jumps to its end.
        while next_span < scheme_spans.len() && scheme_spans[next_span].byte_end <= cursor {
            next_span += 1;
        }
        if let Some(span) = scheme_spans.get(next_span)
            && span.byte_start <= cursor
        {
            cursor = span.byte_end;
            continue;
        }
        // A host label opens on an ASCII alphanumeric that sits at a prose boundary. Every other
        // position is skipped in O(1), which is what keeps a screenful of prose from being read
        // more than once: after a boundary that fails, the next byte's predecessor is a host
        // character, so it is not a boundary and the scan does not restart inside the token.
        if !bytes[cursor].is_ascii_alphanumeric()
            || (cursor != 0 && !is_domain_leading_boundary(bytes[cursor - 1]))
        {
            cursor += 1;
            continue;
        }
        let mut end = cursor;
        while end < bytes.len() && !is_url_terminator(bytes[end]) {
            end += 1;
        }
        let candidate_end = release_url_tail(&text[cursor..end]) + cursor;
        if bare_domain_is_valid(&text[cursor..candidate_end]) {
            ranges.push(HyperlinkRange {
                byte_start: cursor,
                byte_end: candidate_end,
            });
            cursor = candidate_end.max(cursor + 1);
        } else {
            cursor += 1;
        }
    }
    ranges
}

/// Where a bare domain may begin: at the start of the line, or after **any byte that cannot
/// continue a host label** — the same class shape as [`is_url_leading_boundary`].
///
/// A host label is spelled with ASCII letters, digits and `-`, joined by `.`, and `_` joins
/// identifiers; a byte of that class in front of the candidate means the scan is inside a longer
/// word (`xgithub.com`, `my_github.com`, `v2-github.com`), whose host is not the one it would
/// offer. Every other byte ends what came before, so it is a boundary: whitespace, quotes and
/// brackets, the `:` of `对比表:github.com/a/b`, the `=` of `url=example.com/x`, `,` and `;`, and
/// every non-ASCII byte — the scan reaches this test only from an ASCII host character, so a byte
/// `>= 0x80` behind it is the last byte of a preceding character, which is how `见microsoft.com`
/// arrives in CJK prose.
///
/// Three bytes outside the class still do not open one, and this is where the rule differs from
/// the scheme's. A scheme announces an address wherever it stands; a bare host is a guess, and in
/// front of these bytes the guess is wrong:
///
/// * `@` — the host of `user@example.com` belongs to an e-mail address, not to a web address;
/// * `/` and `\` — a host behind a path separator is a directory or file name inside a path
///   (`/srv/example.com/index.html`, `sites\example.com`), which is the path scan's to verify.
fn is_domain_leading_boundary(byte: u8) -> bool {
    !(byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'@' | b'/' | b'\\'))
}

fn bare_domain_is_valid(candidate: &str) -> bool {
    if candidate
        .bytes()
        .any(|byte| byte.is_ascii_control() || byte == b'\\')
    {
        return false;
    }
    let authority_end = candidate.find(['/', '?', '#']).unwrap_or(candidate.len());
    let authority = &candidate[..authority_end];
    // A bare host wears no port and no userinfo: both are legal in a URL but ambiguous without a
    // scheme (`a:b` is as often a drive or a clock time as a host and a port), so a host carrying
    // either is left to the schemed scan rather than guessed at here.
    if authority.contains(':') || authority.contains('@') {
        return false;
    }
    valid_dns_name(authority) && authority.rsplit('.').next().is_some_and(is_known_tld)
}

/// A short, curated table of common top-level domains — the conservative gate that separates a bare
/// host from an ordinary dotted token.
///
/// It is deliberately **not** the IANA list. A table holding every registered TLD holds `.md`,
/// `.rs`, `.sh`, `.so`, `.pl`, and would light `README.md`, `main.rs` and `build.sh` as web
/// addresses — the very false positives this whole line is written to prevent. Every entry here is
/// either a generic TLD a source file is never named with, or a country code that collides with
/// neither a common file extension nor an English word. `com`/`app` do double as a legacy DOS
/// executable and a bundle suffix, but a bare `something.com` in modern terminal output is an
/// address far more often than a program, and the ruling names them (user ruling 2026-08-28).
fn is_known_tld(label: &str) -> bool {
    const TLDS: &[&str] = &[
        // generic
        "com", "org", "net", "edu", "gov", "mil", "int", "io", "dev", "app", "ai", "co", "me",
        "info", "biz", "xyz", "tech", "cloud",
        // country code — no common file-extension or English-word collision
        "cn", "uk", "jp", "de", "fr", "ru", "ca", "au", "br", "nl", "eu", "kr", "tw", "hk", "sg",
    ];
    TLDS.iter().any(|tld| label.eq_ignore_ascii_case(tld))
}

fn http_scheme_len(bytes: &[u8]) -> Option<usize> {
    bytes
        .starts_with(b"http://")
        .then_some(7)
        .or_else(|| bytes.starts_with(b"https://").then_some(8))
}

/// Whether the byte before `http` lets a scheme begin there: **any byte that cannot be part of a
/// longer scheme-bearing token.**
///
/// A URI scheme is spelled with ASCII letters, digits, `+`, `-` and `.` (RFC 3986 §3.1), and `_`
/// joins identifiers; a byte of that class in front of `http` means the scan is inside some longer
/// word — `xhttp://`, `git+https://`, `my_http://` — whose scheme is not ours. Every other byte
/// ends whatever came before, so it is a boundary: whitespace, quotes and brackets as before, but
/// also the `:` of `对比表:http://…`, the `=` of `url=http://…`, `,` `;` `/`, and **every non-ASCII
/// byte** — the scan reaches this test only at an ASCII `h`, so a byte `>= 0x80` behind it is the
/// last byte of a preceding character, and `见http://…` written without a space is how an address
/// arrives in CJK prose (§7.38). This was a list of allowed bytes until 2026-09-28; a list is
/// always one byte short, and the owner's own line was short by a `:`.
fn is_url_leading_boundary(byte: u8) -> bool {
    !(byte.is_ascii_alphanumeric() || matches!(byte, b'+' | b'-' | b'.' | b'_'))
}

/// Where a bare URL stops: at the first byte that cannot belong to one.
///
/// An address we are willing to offer is pure ASCII — [`bare_http_url_is_valid`] reads nothing
/// else, and a host it would accept cannot be spelled with anything else — so a byte belonging to
/// a UTF-8 sequence (any byte `>= 0x80`) ends the candidate exactly as a space does. Saying it
/// here rather than only at the validator is what keeps prose pressed against an address from
/// swallowing it: the scan reaches such a byte only from ASCII, so it is a lead byte and the range
/// always ends on a character boundary.
fn is_url_terminator(byte: u8) -> bool {
    !byte.is_ascii()
        || byte.is_ascii_whitespace()
        || matches!(byte, b'"' | b'\'' | b'`' | b'<' | b'>')
}

fn bare_http_url_is_valid(candidate: &str, scheme_len: usize) -> bool {
    if candidate
        .bytes()
        .any(|byte| byte.is_ascii_control() || byte == b'\\')
    {
        return false;
    }
    let remainder = &candidate[scheme_len..];
    let authority_end = remainder.find(['/', '?', '#']).unwrap_or(remainder.len());
    let authority = &remainder[..authority_end];
    if authority.is_empty() || authority.contains('@') {
        return false;
    }
    let Some(host) = authority_host(authority) else {
        return false;
    };
    host.eq_ignore_ascii_case("localhost")
        || valid_ipv4(host)
        || host.contains(':')
        || valid_dns_name(host)
}

fn authority_host(authority: &str) -> Option<&str> {
    if let Some(bracketed) = authority.strip_prefix('[') {
        let close = bracketed.find(']')?;
        let host = &bracketed[..close];
        let suffix = &bracketed[close + 1..];
        if host.is_empty()
            || host.parse::<std::net::Ipv6Addr>().is_err()
            || (!suffix.is_empty() && !valid_port(suffix.strip_prefix(':')?))
        {
            return None;
        }
        return Some(host);
    }
    let (host, port) = authority
        .rsplit_once(':')
        .map_or((authority, None), |(host, port)| (host, Some(port)));
    if host.is_empty() || port.is_some_and(|port| !valid_port(port)) {
        return None;
    }
    Some(host)
}

/// **An address as a browser writes it** (0.5.0 T-05-BROWSER-TOOLS, rework 3): the WHATWG URL
/// parser's serialization — the one an engine names a navigation by — so two spellings of one
/// address compare equal (case, a default port, an empty path, IDNA to Punycode, the escapes the
/// parser adds). `None` for text the parser takes for no URL.
#[must_use]
pub fn web_address_as_browsers_write_it(address: &str) -> Option<String> {
    url::Url::parse(address).ok().map(String::from)
}

/// **Whether the host of a web address parses** — the one host-validity check, shared by the
/// declared-link road ([`CapturedRow::trim_program_url_hyperlink_spans`]) and the address door
/// (`webnav` in the application), so that a target the door would refuse is never shown as a
/// program's link.
///
/// `authority` is what an `http`/`https` address carries between its `//` and the first `/`, `?`
/// or `#`. Userinfo and a port are the address's and are set aside; what is left is read by the
/// WHATWG host parser (`url::Host::parse`), the parser a browser reads it with, IDNA mapping
/// included. So `例子.测试`, `localhost`, `127.0.0.1` and `[::1]` are hosts, and
/// `www.glancepc.com：` is not: UTS 46 maps the full-width colon to `:`, which no domain may hold.
pub fn web_host_parses(authority: &str) -> bool {
    let host_and_port = authority
        .rsplit_once('@')
        .map_or(authority, |(_, rest)| rest);
    let host = if host_and_port.starts_with('[') {
        host_and_port
            .find(']')
            .map_or(host_and_port, |close| &host_and_port[..=close])
    } else {
        host_and_port
            .rsplit_once(':')
            .map_or(host_and_port, |(host, _)| host)
    };
    url::Host::parse(host).is_ok()
}

fn valid_port(port: &str) -> bool {
    !port.is_empty()
        && port.bytes().all(|byte| byte.is_ascii_digit())
        && port.parse::<u16>().is_ok_and(|port| port != 0)
}

fn valid_ipv4(host: &str) -> bool {
    let mut parts = host.split('.');
    (0..4).all(|_| {
        parts
            .next()
            .is_some_and(|part| !part.is_empty() && part.parse::<u8>().is_ok())
    }) && parts.next().is_none()
}

fn valid_dns_name(host: &str) -> bool {
    host.contains('.')
        && host.len() <= 253
        && host
            .rsplit('.')
            .next()
            .is_some_and(|label| label.bytes().any(|byte| byte.is_ascii_alphabetic()))
        && host.split('.').all(|label| {
            !label.is_empty()
                && label.len() <= 63
                && label
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
                && label
                    .as_bytes()
                    .first()
                    .is_some_and(u8::is_ascii_alphanumeric)
                && label
                    .as_bytes()
                    .last()
                    .is_some_and(u8::is_ascii_alphanumeric)
        })
}

#[derive(Clone, Copy, Debug, Default, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct TranscriptId(pub u64);

#[derive(Clone, Copy, Debug, Default, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct StagingId(pub u64);

#[derive(Clone, Copy, Debug, Default, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct SourceGeneration(pub u64);

#[derive(Clone, Copy, Debug, Default, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct GraphemeOffset(pub u32);

/// Stable transcript color vocabulary; no upstream discriminants cross this boundary.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum TerminalColor {
    Named(u8),
    Indexed(u8),
    Rgb(u8, u8, u8),
}

/// What [`TerminalColor::Indexed`] means for the 240 slots the *protocol* owns
/// rather than the palette.
///
/// The 256-colour space is two different kinds of thing wearing one numbering.
/// `0..16` are the scheme's sixteen — nothing here can answer them, and this
/// returns `None` so that a caller which has no palette cannot be handed a
/// plausible-looking wrong colour. `16..232` is xterm's 6x6x6 cube and
/// `232..256` its 24-step grey ramp, and those two are **constants of the
/// escape-code protocol**: every terminal on earth resolves index 196 to
/// `#ff0000`, no scheme gets a vote, and a window that answered `OSC 4;196;?`
/// with something else would simply be wrong.
///
/// It lives in the transcript crate because that is the one crate both readers
/// share. The renderer resolves an `Indexed` cell with it, and the terminal
/// answers `OSC 4;N;?` with it; before this existed the cube was written out
/// twice, which is one arithmetic slip away from a window that draws a colour
/// it does not admit to.
#[must_use]
pub fn indexed_cube_color(index: u8) -> Option<[u8; 3]> {
    if index < 16 {
        return None;
    }
    if index < 232 {
        let cube = index - 16;
        // 0, 95, 135, 175, 215, 255 - xterm's own five-step ramp, which is not
        // linear: the first step is 95 and every later one is 40.
        let component = |value: u8| if value == 0 { 0 } else { 55 + 40 * value };
        return Some([
            component(cube / 36),
            component((cube % 36) / 6),
            component(cube % 6),
        ]);
    }
    let grey = 8 + 10 * (index - 232);
    Some([grey, grey, grey])
}

bitflags! {
    /// Stable transcript style flags. Bit positions are owned by Folio.
    #[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq)]
    pub struct CellFlags: u16 {
        const INVERSE = 1 << 0;
        const BOLD = 1 << 1;
        const ITALIC = 1 << 2;
        const UNDERLINE = 1 << 3;
        const DIM = 1 << 4;
        const HIDDEN = 1 << 5;
        const STRIKEOUT = 1 << 6;
        const DOUBLE_UNDERLINE = 1 << 7;
        const UNDERCURL = 1 << 8;
        const DOTTED_UNDERLINE = 1 << 9;
        const DASHED_UNDERLINE = 1 << 10;
        const WIDE_CHAR = 1 << 11;
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CellStyle {
    pub flags: CellFlags,
    pub foreground: TerminalColor,
    pub background: TerminalColor,
}

impl Default for CellStyle {
    fn default() -> Self {
        Self {
            flags: CellFlags::empty(),
            // Named codes are Folio-owned; 16/17 mean default foreground/background.
            foreground: TerminalColor::Named(16),
            background: TerminalColor::Named(17),
        }
    }
}

/// A cell's hyperlink: the target `uri` plus the OSC 8 `id` grouping key. The id is what makes a
/// soft-wrapped multi-segment link one link (the vendor terminal synthesizes a per-emission id
/// when the application sends none), but it is presentation grouping metadata only: it changes on
/// every application repaint, so it MUST NOT participate in content identity. Equality and
/// hashing therefore cover the uri alone — content fingerprints, preservation's proven-source
/// exact equality, and shaped-row caches all stay byte-stable across repaints, exactly as when
/// only the uri was stored. Link grouping reads `.id` explicitly.
///
/// **Both fields are `Arc<str>` and that is load-bearing.** One `OSC 8` target covers every cell
/// of the run it opens, and the vendor terminal already stores it once behind an `Arc` for
/// exactly that reason. Owning a copy per cell turned one target into rows times columns copies
/// of it — a two-hundred-column row under a long target paid for it on every capture, and the row
/// cache captures on every repaint. Cloning one of these clones two pointers.
#[derive(Clone, Debug)]
pub struct CellHyperlink {
    pub id: Option<Arc<str>>,
    pub uri: Arc<str>,
}

impl CellHyperlink {
    /// An implicitly detected link (bare URL in transcript text): no OSC 8 id exists, so the
    /// link's extent is defined by cell contiguity.
    pub fn implicit(uri: impl Into<Arc<str>>) -> Self {
        Self {
            id: None,
            uri: uri.into(),
        }
    }
}

impl PartialEq for CellHyperlink {
    fn eq(&self, other: &Self) -> bool {
        self.uri == other.uri
    }
}

impl Eq for CellHyperlink {}

impl std::hash::Hash for CellHyperlink {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        self.uri.hash(state);
    }
}

/// How many UTF-8 bytes a cell's text keeps without touching the heap.
///
/// A cell holds one grapheme cluster: a base character plus whatever zero-width
/// marks the terminal attached to it. Four bytes covers every single codepoint;
/// twenty-two covers a base character with several combining marks, a regional
/// indicator pair, and the ZWJ sequences that ordinary emoji are made of. It is
/// also the number that makes [`CellText`] exactly the size of the [`String`] it
/// replaced — twenty-four bytes — so the grids, rows and frames built out of
/// these are byte-for-byte the same size they were.
const CELL_TEXT_INLINE_BYTES: usize = 22;

#[derive(Clone, Debug)]
enum CellTextRepr {
    Inline {
        bytes: [u8; CELL_TEXT_INLINE_BYTES],
        len: u8,
    },
    /// A cluster longer than any terminal cell realistically holds. Kept
    /// because "realistically" is not "never" — a pathological ZWJ chain is
    /// still text somebody typed, and losing it would be a lie about the grid.
    Spilled(Box<str>),
}

/// One cell's text, stored inline.
///
/// **This was a `String`, and the `String` was the single largest cost in this
/// application.** A cell is one grapheme cluster — one to four bytes, nearly
/// always — and an eighty-by-thirty grid is 2,600 of them. Capturing the grid
/// therefore made 2,600 heap allocations, and the grid was captured several
/// times per published frame: sampling the main thread found it *allocator
/// bound*, with ntdll at 50% self time and `__rdl_dealloc` on three quarters of
/// all stacks.
///
/// Inline storage removes every one of those allocations without changing what
/// a cell is. It derefs to `str`, so everything that read a cell's text still
/// reads it the same way.
#[derive(Clone)]
pub struct CellText(CellTextRepr);

impl CellText {
    /// The empty cluster — a blank cell.
    pub const fn new() -> Self {
        Self(CellTextRepr::Inline {
            bytes: [0; CELL_TEXT_INLINE_BYTES],
            len: 0,
        })
    }

    /// Empty the cluster, back to inline storage.
    ///
    /// A blanked cell releases whatever it had spilled, because a cell that was
    /// cleared is a cell nobody is going to ask for the old bytes of.
    pub fn clear(&mut self) {
        self.0 = CellTextRepr::Inline {
            bytes: [0; CELL_TEXT_INLINE_BYTES],
            len: 0,
        };
    }

    /// How many bytes of *heap* this cluster is holding — zero for every cell
    /// that fits inline, which is very nearly all of them.
    ///
    /// The question the resident-bytes accounting is actually asking. A
    /// `String`'s `capacity()` answered it too, back when every cell had one.
    pub fn heap_bytes(&self) -> usize {
        match &self.0 {
            CellTextRepr::Inline { .. } => 0,
            CellTextRepr::Spilled(text) => text.len(),
        }
    }

    pub fn as_str(&self) -> &str {
        match &self.0 {
            CellTextRepr::Inline { bytes, len } => std::str::from_utf8(&bytes[..usize::from(*len)])
                .expect("a CellText's inline bytes are UTF-8 by construction"),
            CellTextRepr::Spilled(text) => text,
        }
    }

    /// Extend the cluster with one more character.
    ///
    /// The capture path's only mutation: a base character, then whatever
    /// zero-width marks the terminal hung on it. Spills to the heap at the
    /// first cluster that outgrows the inline room, and never comes back —
    /// a cell that long is not going to get shorter mid-frame.
    pub fn push(&mut self, character: char) {
        let mut encoded = [0_u8; 4];
        let encoded = character.encode_utf8(&mut encoded).as_bytes();
        match &mut self.0 {
            CellTextRepr::Inline { bytes, len } => {
                let end = usize::from(*len) + encoded.len();
                if end <= CELL_TEXT_INLINE_BYTES {
                    bytes[usize::from(*len)..end].copy_from_slice(encoded);
                    *len = end as u8;
                    return;
                }
                let mut spilled = String::with_capacity(end);
                spilled.push_str(
                    std::str::from_utf8(&bytes[..usize::from(*len)])
                        .expect("a CellText's inline bytes are UTF-8 by construction"),
                );
                spilled.push(character);
                self.0 = CellTextRepr::Spilled(spilled.into_boxed_str());
            }
            CellTextRepr::Spilled(text) => {
                let mut spilled = String::with_capacity(text.len() + encoded.len());
                spilled.push_str(text);
                spilled.push(character);
                *text = spilled.into_boxed_str();
            }
        }
    }

    /// Extend the cluster with a whole string — the reflow path's form of
    /// [`Self::push`], where a cluster arrives already assembled.
    pub fn push_str(&mut self, addition: &str) {
        if addition.is_empty() {
            return;
        }
        match &mut self.0 {
            CellTextRepr::Inline { bytes, len } => {
                let end = usize::from(*len) + addition.len();
                if end <= CELL_TEXT_INLINE_BYTES {
                    bytes[usize::from(*len)..end].copy_from_slice(addition.as_bytes());
                    *len = end as u8;
                    return;
                }
                let mut spilled = String::with_capacity(end);
                spilled.push_str(
                    std::str::from_utf8(&bytes[..usize::from(*len)])
                        .expect("a CellText's inline bytes are UTF-8 by construction"),
                );
                spilled.push_str(addition);
                self.0 = CellTextRepr::Spilled(spilled.into_boxed_str());
            }
            CellTextRepr::Spilled(text) => {
                let mut spilled = String::with_capacity(text.len() + addition.len());
                spilled.push_str(text);
                spilled.push_str(addition);
                *text = spilled.into_boxed_str();
            }
        }
    }
}

impl Default for CellText {
    fn default() -> Self {
        Self::new()
    }
}

impl std::ops::Deref for CellText {
    type Target = str;

    fn deref(&self) -> &str {
        self.as_str()
    }
}

impl AsRef<str> for CellText {
    fn as_ref(&self) -> &str {
        self.as_str()
    }
}

impl From<&str> for CellText {
    fn from(text: &str) -> Self {
        let bytes = text.as_bytes();
        if bytes.len() <= CELL_TEXT_INLINE_BYTES {
            let mut inline = [0_u8; CELL_TEXT_INLINE_BYTES];
            inline[..bytes.len()].copy_from_slice(bytes);
            return Self(CellTextRepr::Inline {
                bytes: inline,
                len: bytes.len() as u8,
            });
        }
        Self(CellTextRepr::Spilled(Box::from(text)))
    }
}

impl From<String> for CellText {
    fn from(text: String) -> Self {
        Self::from(text.as_str())
    }
}

impl From<&String> for CellText {
    fn from(text: &String) -> Self {
        Self::from(text.as_str())
    }
}

impl From<char> for CellText {
    fn from(character: char) -> Self {
        let mut text = Self::new();
        text.push(character);
        text
    }
}

impl std::fmt::Debug for CellText {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        std::fmt::Debug::fmt(self.as_str(), formatter)
    }
}

impl std::fmt::Display for CellText {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl PartialEq for CellText {
    fn eq(&self, other: &Self) -> bool {
        self.as_str() == other.as_str()
    }
}

impl Eq for CellText {}

impl PartialEq<str> for CellText {
    fn eq(&self, other: &str) -> bool {
        self.as_str() == other
    }
}

impl PartialEq<&str> for CellText {
    fn eq(&self, other: &&str) -> bool {
        self.as_str() == *other
    }
}

impl PartialEq<String> for CellText {
    fn eq(&self, other: &String) -> bool {
        self.as_str() == other.as_str()
    }
}

impl PartialEq<CellText> for str {
    fn eq(&self, other: &CellText) -> bool {
        self == other.as_str()
    }
}

impl PartialEq<CellText> for &str {
    fn eq(&self, other: &CellText) -> bool {
        *self == other.as_str()
    }
}

impl PartialOrd for CellText {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for CellText {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.as_str().cmp(other.as_str())
    }
}

impl std::hash::Hash for CellText {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        self.as_str().hash(state);
    }
}

impl std::borrow::Borrow<str> for CellText {
    fn borrow(&self) -> &str {
        self.as_str()
    }
}

impl FromIterator<char> for CellText {
    fn from_iter<I: IntoIterator<Item = char>>(characters: I) -> Self {
        let mut text = Self::new();
        for character in characters {
            text.push(character);
        }
        text
    }
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct CapturedCell {
    pub text: CellText,
    pub style: CellStyle,
    pub hyperlink: Option<CellHyperlink>,
    /// A terminal wide-character spacer has no source text of its own.
    pub wide_spacer: bool,
    /// A shell command's output put this cell's text here — it was written between that command's
    /// OSC 133 `C` and its `D`.
    ///
    /// **Provenance, not style.** It is a fact about the write and it rides on the cell because the
    /// cell is the thing that moves: a scroll, a scroll region, `IL`/`DL`, `RI`, `CSI S`/`T`, a
    /// reflow that re-cuts the row, all carry it without anything having to be kept in step.
    ///
    /// **It is the claim, and a reader asks for it rather than for its absence.** Text that arrived
    /// by a road nobody stamped — `DECALN`, a reset, a cell a shift created, anything unaudited —
    /// therefore claims nothing and is refused, which is the conservative direction to fail in.
    pub command_output_write: bool,
}

impl CapturedCell {
    /// Does this cell carry text that no command's output claims?
    ///
    /// The question a line's provenance is folded from, in one place so that the live grid and the
    /// freeze cannot come to answer it differently. A wide-character spacer has no text of its own —
    /// its base cell answers for the pair — and a blank cell carries none either, so an untouched
    /// gap claims nothing in either direction and neither is asked.
    #[must_use]
    pub fn carries_unclaimed_text(&self) -> bool {
        !self.wide_spacer
            && !self.command_output_write
            && !self.text.chars().all(char::is_whitespace)
    }
}

impl CapturedCell {
    pub fn plain(text: impl Into<CellText>) -> Self {
        Self {
            text: text.into(),
            ..Self::default()
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CapturedRow {
    pub cells: Vec<CapturedCell>,
    /// True when this physical row soft-wraps into the next physical row.
    pub continues: bool,
    pub shell_mark: Option<String>,
    /// How wide the terminal grid was when this row was taken off it.
    ///
    /// Capture geometry, and nothing else. It is what [`PhysicalFragment::captured_columns`] is
    /// made of, and the reason it has to be recorded rather than recomputed is that the pane is
    /// resized and the frozen line is not: after a resize there is no longer anything on the
    /// screen that remembers how wide the row was when the application chose to end it.
    ///
    /// Zero means a row with no capture geometry — a synthetic row, a fixture — and the truncation
    /// gate declines to run on such a row rather than guessing a width for it.
    pub captured_columns: u32,
}

impl CapturedRow {
    /// One row of narrow characters, captured on a grid exactly as wide as the text.
    pub fn plain(text: &str, continues: bool) -> Self {
        let cells: Vec<CapturedCell> = text.chars().map(CapturedCell::plain).collect();
        Self {
            captured_columns: cells.len() as u32,
            cells,
            continues,
            shell_mark: None,
        }
    }

    /// One row of narrow characters, captured on a grid of a stated width.
    ///
    /// For the case the truncation gate is entirely about: text that stops short of the row's
    /// last column, and text that fills it, are the same string and differ only in the grid they
    /// were written on.
    pub fn plain_on_grid(text: &str, continues: bool, captured_columns: u32) -> Self {
        Self {
            captured_columns,
            ..Self::plain(text, continues)
        }
    }

    /// Keep a program-declared HTTP(S) reference on the address its label spells.
    ///
    /// This runs when vendor cells become a stable captured row, before either the live row or a
    /// transcript [`StyleSpan`] can be windowed. A label the program chose remains the complete
    /// link; only an address-shaped label uses the terminator class of a bare address.
    pub fn trim_program_url_hyperlink_spans(&mut self) {
        let mut first = 0;
        while first < self.cells.len() {
            let Some(link) = self.cells[first].hyperlink.clone() else {
                first += 1;
                continue;
            };
            let mut end = first + 1;
            while end < self.cells.len()
                && self.cells[end]
                    .hyperlink
                    .as_ref()
                    .is_some_and(|candidate| candidate.uri == link.uri && candidate.id == link.id)
            {
                end += 1;
            }

            let uri = link.uri.as_ref();
            let scheme_len = if uri
                .get(.."https://".len())
                .is_some_and(|scheme| scheme.eq_ignore_ascii_case("https://"))
            {
                "https://".len()
            } else if uri
                .get(.."http://".len())
                .is_some_and(|scheme| scheme.eq_ignore_ascii_case("http://"))
            {
                "http://".len()
            } else {
                first = end;
                continue;
            };
            // **A declared web target whose host does not parse is no declaration** (owner
            // ruling 2026-10-06). An autolinker that trims only ASCII punctuation declares
            // `http://www.glancepc.com：` for the text `http://www.glancepc.com：`; the address
            // door would refuse that target, so the span is handed back as plain text and the
            // recogniser reads it — the visible address becomes the link and the full-width mark
            // stays prose.
            let after_scheme = &uri[scheme_len..];
            let authority = &after_scheme[..after_scheme
                .find(['/', '?', '#'])
                .unwrap_or(after_scheme.len())];
            if !web_host_parses(authority) {
                for cell in &mut self.cells[first..end] {
                    cell.hyperlink = None;
                }
                first = end;
                continue;
            }
            let matched_prefix = if span_starts_with(&self.cells[first..end], uri) {
                uri
            } else if scheme_len < uri.len()
                && span_starts_with(&self.cells[first..end], &uri[scheme_len..])
            {
                &uri[scheme_len..]
            } else {
                first = end;
                continue;
            };
            let prefix_len = declared_url_prefix_len(matched_prefix);
            let Some(boundary_after_prefix) = self.cells[first..end]
                .iter()
                .filter(|cell| !cell.wide_spacer)
                .flat_map(|cell| cell.text.bytes())
                .skip(prefix_len)
                .position(is_url_terminator)
            else {
                first = end;
                continue;
            };
            let boundary = prefix_len + boundary_after_prefix;

            let mut bytes = 0;
            let mut trimming = false;
            for cell in &mut self.cells[first..end] {
                if !cell.wide_spacer {
                    trimming |= bytes + cell.text.len() > boundary;
                    bytes += cell.text.len();
                }
                if trimming {
                    cell.hyperlink = None;
                }
            }
            first = end;
        }
    }
}

fn span_starts_with(cells: &[CapturedCell], prefix: &str) -> bool {
    let mut label = cells
        .iter()
        .filter(|cell| !cell.wide_spacer)
        .flat_map(|cell| cell.text.bytes());
    prefix.bytes().all(|byte| label.next() == Some(byte))
}

/// Protect IRI text inside a declared target without letting sentence punctuation become part of
/// the visible address. ASCII keeps the shared terminator class, whose exclusions include `.`.
fn declared_url_prefix_len(prefix: &str) -> usize {
    prefix
        .char_indices()
        .find_map(|(offset, character)| {
            let is_boundary = if character.is_ascii() {
                is_url_terminator(character as u8)
            } else {
                character.is_whitespace()
                    || character.general_category_group() == GeneralCategoryGroup::Punctuation
            };
            is_boundary.then_some(offset)
        })
        .unwrap_or(prefix.len())
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct StyleSpan {
    pub byte_start: u32,
    pub byte_end: u32,
    pub style: CellStyle,
    pub hyperlink: Option<CellHyperlink>,
}

/// One physical row's share of a rejoined logical line, and the grid geometry it was taken on.
///
/// # Why the width is stored and not recomputed
///
/// §7.1.5k ①'s truncation gate asks one question — did the printed reference reach the last cell
/// of the row the application wrote it on — and until 2026-08-24 the only way to answer it was to
/// replay the wrap at whatever width the pane happens to be **now**. That answer changes when the
/// reader drags the window: a reference that filled an eighty-column row stops being suspect the
/// moment the pane is a hundred columns wide, though nothing about what the application did has
/// changed. `captured_columns` is immutable provenance, so the gate has a fixed ruler
/// (`docs/plans/horizontal-scroll/plan.md` §5.4).
///
/// One logical line may hold fragments captured at different widths — a resize in the middle of
/// a wrapped line is ordinary — so the gate reads each fragment's own number and never spreads
/// one across the line.
///
/// It is **not** the line's content width. What can be presented is a question about the retained
/// payload and is answered by the flattened column count; this is a question about the grid.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PhysicalFragment {
    pub byte_start: u32,
    pub byte_end: u32,
    pub soft_wrapped: bool,
    /// The physical grid width this fragment was captured at; zero when the row carried no
    /// capture geometry at all.
    pub captured_columns: u32,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FrozenLine {
    pub id: TranscriptId,
    pub source_generation: SourceGeneration,
    pub text: String,
    /// UTF-8 byte positions for every grapheme boundary, including 0 and len.
    pub grapheme_boundaries: Vec<u32>,
    pub styles: Vec<StyleSpan>,
    pub fragments: Vec<PhysicalFragment>,
    pub shell_marks: Vec<(u32, String)>,
    pub wrap_split: bool,
    /// A shell command's output wrote every cell of this line that carries text — the fold of
    /// [`CapturedCell::carries_unclaimed_text`] over all of its rows.
    ///
    /// **The frozen half of the same fact the live grid reads off the cells directly.** A line does
    /// not change who wrote it by scrolling, and this is the last moment its cells are in hand, so
    /// it is folded here rather than worked out afterwards from where the line's coordinates fell.
    /// One cell of unclaimed text anywhere in the line answers for the whole of it, which is the
    /// reading the live plane's own fold takes — the same predicate, asked once each.
    pub command_output_write: bool,
}

impl FrozenLine {
    /// Everything this line costs the process: its own struct plus every
    /// allocation hanging off it.
    ///
    /// `capacity`, not `len`, because a pane's working set is what the allocator
    /// is holding and not what the line would need if it were rebuilt. The copy
    /// [`TranscriptStore`] keeps is a clone, and cloning a `Vec`/`String`
    /// allocates exactly its length, so for the stored line the two agree — but a
    /// caller measuring a line it built itself gets the truth about that line.
    ///
    /// It is the arithmetic the byte ceiling is made of, so it must count the
    /// parts that actually grow with a line's width: `text`, and the u32 per
    /// grapheme boundary that shadows it. On a 4,000-column line those two are
    /// 4,000 and 16,004 bytes, which is why such a line costs 32x an 80-column
    /// one rather than the 50x its text alone would suggest.
    #[must_use]
    pub fn resident_bytes(&self) -> usize {
        // The ceiling's only walk, and therefore the only thing worth counting about
        // it. See `weigh_ledger`.
        #[cfg(test)]
        crate::weigh_ledger::note();
        // The two targets are shared — one allocation serves every cell of a run and every row
        // the run crosses — so this counts what one line would need if it were the only holder.
        // That is the conservative reading, and the one the ceiling wants.
        let hyperlink_bytes = |link: &Option<CellHyperlink>| {
            link.as_ref().map_or(0, |link| {
                link.uri.len() + link.id.as_ref().map_or(0, |id| id.len())
            })
        };
        std::mem::size_of::<Self>()
            + self.text.capacity()
            + self.grapheme_boundaries.capacity() * std::mem::size_of::<u32>()
            + self.styles.capacity() * std::mem::size_of::<StyleSpan>()
            + self
                .styles
                .iter()
                .map(|span| hyperlink_bytes(&span.hyperlink))
                .sum::<usize>()
            + self.fragments.capacity() * std::mem::size_of::<PhysicalFragment>()
            + self.shell_marks.capacity() * std::mem::size_of::<(u32, String)>()
            + self
                .shell_marks
                .iter()
                .map(|(_, mark)| mark.capacity())
                .sum::<usize>()
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct StagedRow {
    pub id: StagingId,
    pub row: CapturedRow,
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct FreezeCandidate {
    rows: Vec<StagedRow>,
    /// Mutable snapshot of the still-live continuation. It is never copied into frozen source;
    /// the authoritative cells are captured when that physical row actually scrolls out.
    live_tail: Option<CapturedRow>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AnchorMapping {
    pub staging_id: StagingId,
    pub transcript_id: TranscriptId,
    pub grapheme_base: GraphemeOffset,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FinalizedLine {
    pub line: FrozenLine,
    pub mappings: Vec<AnchorMapping>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CaptureResult {
    pub staging_id: StagingId,
    pub finalized: Vec<FinalizedLine>,
}

/// The only owner and quota authority for frozen terminal history.
#[derive(Clone, Debug)]
pub struct TranscriptStore {
    staging_quota: usize,
    frozen_quota: usize,
    next_staging: u64,
    next_transcript: u64,
    source_generation: SourceGeneration,
    staging_rows: usize,
    staging: VecDeque<FreezeCandidate>,
    /// Resize-owned rows temporarily transferred out of vendor history between actor operations.
    /// They are ordinary staging-plane sources for projection, but are not freeze candidates: the
    /// next resize/output operation returns the whole batch to vendor reflow first.
    resize_staging: Vec<StagedRow>,
    frozen: VecDeque<FrozenLine>,
    /// Running sum of [`FrozenLine::resident_bytes`] over `frozen`, maintained at
    /// every push and pop so the ceiling never has to walk history to ask how big
    /// it is.
    frozen_bytes: usize,
    pending_evictions: Vec<TranscriptId>,
}

impl Default for TranscriptStore {
    fn default() -> Self {
        Self::new(DEFAULT_STAGING_QUOTA)
    }
}

impl TranscriptStore {
    pub fn new(quota: NonZeroUsize) -> Self {
        Self::with_quotas(quota, SPIKE_DEFAULT_FROZEN_QUOTA)
    }

    pub fn with_quotas(staging_quota: NonZeroUsize, frozen_quota: NonZeroUsize) -> Self {
        Self {
            staging_quota: staging_quota.get(),
            frozen_quota: frozen_quota.get(),
            next_staging: 1,
            next_transcript: 1,
            source_generation: SourceGeneration(1),
            staging_rows: 0,
            staging: VecDeque::new(),
            resize_staging: Vec::new(),
            frozen: VecDeque::new(),
            frozen_bytes: 0,
            pending_evictions: Vec::new(),
        }
    }

    pub fn staging_len(&self) -> usize {
        self.staging_rows + self.resize_staging.len()
    }

    /// How many frozen logical lines this store will hold.
    pub fn frozen_quota(&self) -> usize {
        self.frozen_quota
    }

    /// What the frozen history in this store currently costs the process.
    ///
    /// A running sum, not a walk: it is asked once per frozen line and the answer
    /// has to be free at that rate.
    #[must_use]
    pub fn frozen_bytes(&self) -> usize {
        self.frozen_bytes
    }

    /// The most memory this store's frozen history may hold — the reader's line
    /// capacity read as a memory budget (`FROZEN_BYTES_PER_LINE`).
    ///
    /// **It is derived, never stored.** There is no second setting and no second
    /// source of truth: move `Scrollback` and the ceiling moves with it in the same
    /// call, which is why [`Self::set_frozen_quota`] needs no ceiling argument.
    #[must_use]
    pub fn frozen_byte_budget(&self) -> usize {
        self.frozen_quota.saturating_mul(FROZEN_BYTES_PER_LINE)
    }

    /// Name a new frozen capacity and hand back the lines it costs, oldest first.
    ///
    /// **The number binds now.** Installing it and waiting would not spare a single
    /// line: [`Self::finalize`] evicts `len - quota` in one batch, so a smaller
    /// quota already collapses history the next time anything is frozen — at
    /// whichever later moment that happens to be. Doing the eviction here makes it
    /// happen because of the answer that caused it, and in the same turn, which is
    /// what lets the caller push the ids through its ordinary history-deletion
    /// pipeline instead of discovering them later in the pending channel.
    ///
    /// Growing is the asymmetric half and it is honest rather than lossy: nothing
    /// is returned, nothing is resurrected — a deleted line is gone — and the only
    /// thing a larger number changes is how much of the future is kept.
    ///
    /// The removals are **returned** rather than added to `pending_evictions`,
    /// because this is a call and not an observation: the caller is standing right
    /// here holding the answer, whereas that channel exists for lines evicted
    /// inside a `capture` the caller only learns about afterwards.
    pub fn set_frozen_quota(&mut self, quota: NonZeroUsize) -> Vec<TranscriptId> {
        self.frozen_quota = quota.get();
        self.enforce_frozen_limits()
    }
    pub fn frozen(&self) -> &VecDeque<FrozenLine> {
        &self.frozen
    }

    /// Frozen history as `(id, logical line)` pairs, oldest first — the shape the pattern engine
    /// eats (`search::find_all`).
    ///
    /// "Logical" is the whole point and is free here: `FrozenLine::text` is already the rejoined
    /// line with the styling held beside it, so a match spanning a soft-wrap boundary is an
    /// ordinary match, and so is one spanning two differently-coloured runs — the engine never sees
    /// the seam. Both were prototype-only limits the native indexer was promised not to inherit
    /// (DESIGN §7.1.5d, "原型双限已注记").
    ///
    /// **This is history and only history.** Staged rows are still `CapturedRow` cells with no
    /// rejoined text of their own, and the live grid is not in this store at all — so a caller that
    /// wants the word the user can see on the prompt line right now has to supply those two planes
    /// itself, in document order after these (`History < Staging < Live`, DESIGN §3.2). Materializing
    /// staged text here would mean a second copy of `normalize`'s wrap/padding rules, and two
    /// implementations of "what is this row's text" is exactly the drift this store exists to avoid.
    pub fn logical_lines(&self) -> impl Iterator<Item = (crate::search::LineId, &str)> {
        self.frozen
            .iter()
            .map(|line| (crate::search::LineId::History(line.id), line.text.as_str()))
    }

    /// Mutable scroll-out rows in capture order. Viewports may window these rows, but must never
    /// treat them as frozen source or mutate them outside the transcript owner.
    pub fn staged_rows(&self) -> impl Iterator<Item = &StagedRow> {
        self.staging
            .iter()
            .flat_map(|candidate| candidate.rows.iter())
            .chain(self.resize_staging.iter())
    }

    /// The same rows, newest first — [`Self::staged_rows`] walked from the other
    /// end.
    ///
    /// It exists for a reader that wants the *end* of what has left the screen
    /// rather than all of it: the focus column's thumbnails walk up from the
    /// bottom of a pane until they have as many lines as a card holds
    /// (`docs/DESIGN.md` §7.1.6b′ F2), and this is the plane they cross between
    /// the live screen and history. Asking in capture order and reversing would
    /// touch every staged row to keep a dozen of them, and a resize can leave a
    /// whole vendor history in `resize_staging` — so the walk is published from
    /// the end it is read from, exactly as `bt_term`'s `live_row` is published
    /// beside `live_rows` for the same caller.
    ///
    /// The order is the reverse of [`Self::staged_rows`] and stays that way by
    /// construction: both are written over the same two collections, and the
    /// resize batch is the newer of the two in both directions.
    pub fn staged_rows_newest_first(&self) -> impl Iterator<Item = &StagedRow> {
        self.resize_staging.iter().rev().chain(
            self.staging
                .iter()
                .rev()
                .flat_map(|candidate| candidate.rows.iter().rev()),
        )
    }

    pub fn resize_staging_len(&self) -> usize {
        self.resize_staging.len()
    }

    /// Admit one vendor history snapshot into the existing staging plane without guessing which
    /// physical row closes a logical line. The batch is reversible as a whole until the resize
    /// transaction reaches its final harvest.
    pub fn stage_resize_rows(&mut self, rows: Vec<CapturedRow>) -> Vec<StagingId> {
        debug_assert!(self.resize_staging.is_empty());
        let mut ids = Vec::with_capacity(rows.len());
        for row in rows {
            let id = StagingId(self.next_staging);
            self.next_staging += 1;
            ids.push(id);
            self.resize_staging.push(StagedRow { id, row });
        }
        ids
    }

    /// Return the reversible resize batch to its vendor escrow before native reflow continues.
    pub fn take_resize_staging(&mut self) -> Vec<StagedRow> {
        std::mem::take(&mut self.resize_staging)
    }

    pub fn resize_staged_rows(&self) -> &[StagedRow] {
        &self.resize_staging
    }

    /// Commit the final reversible resize batch into the normal freeze-candidate pipeline without
    /// changing its staging identities. Viewport anchors can therefore resolve through the same
    /// staging-to-history relocation as ordinary scroll-out instead of vanishing at quiescence.
    pub fn commit_resize_staging(&mut self) -> Vec<CaptureResult> {
        let staged = std::mem::take(&mut self.resize_staging);
        staged
            .into_iter()
            .map(|row| self.capture_staged(row))
            .collect()
    }
    pub fn source_generation(&self) -> SourceGeneration {
        self.source_generation
    }

    pub fn take_evictions(&mut self) -> Vec<TranscriptId> {
        std::mem::take(&mut self.pending_evictions)
    }

    pub fn capture(&mut self, row: CapturedRow) -> CaptureResult {
        let id = StagingId(self.next_staging);
        self.next_staging += 1;
        self.capture_staged(StagedRow { id, row })
    }

    fn capture_staged(&mut self, staged: StagedRow) -> CaptureResult {
        let id = staged.id;
        let completes_candidate = !staged.row.continues;

        if let Some(candidate) = self
            .staging
            .back_mut()
            .filter(|candidate| candidate.rows.last().is_some_and(|row| row.row.continues))
        {
            candidate.rows.push(staged);
        } else {
            self.staging.push_back(FreezeCandidate {
                rows: vec![staged],
                live_tail: None,
            });
        }
        self.staging_rows += 1;

        let mut finalized = Vec::new();
        if completes_candidate && let Some(candidate) = self.staging.pop_back() {
            self.staging_rows -= candidate.rows.len();
            finalized.push(self.finalize(candidate, false));
        }
        finalized.extend(self.enforce_staging_quota());

        CaptureResult {
            staging_id: id,
            finalized,
        }
    }

    /// Freeze one harvested physical row as an independent wrap-split candidate.
    ///
    /// Resize-transaction harvest cannot prove whether a native `WRAPLINE` belongs to the next
    /// repainted row. Keeping the original row flag preserves every boundary cell, while forcing a
    /// candidate boundary prevents an observationally unrelated next row from being welded on.
    pub fn capture_wrap_split(&mut self, row: CapturedRow) -> CaptureResult {
        let id = StagingId(self.next_staging);
        self.next_staging += 1;
        let candidate = FreezeCandidate {
            rows: vec![StagedRow { id, row }],
            live_tail: None,
        };
        let finalized = vec![self.finalize(candidate, true)];
        CaptureResult {
            staging_id: id,
            finalized,
        }
    }

    /// A width change never joins a staged head with a live-grid tail.
    pub fn finalize_all_candidates(&mut self) -> Vec<FinalizedLine> {
        let candidates = self.staging.drain(..).collect::<Vec<_>>();
        self.staging_rows -= candidates
            .iter()
            .map(|candidate| candidate.rows.len())
            .sum::<usize>();
        candidates
            .into_iter()
            .map(|candidate| self.finalize(candidate, true))
            .collect()
    }

    pub fn rewrite_staged(&mut self, id: StagingId, row: CapturedRow) -> bool {
        for candidate in &mut self.staging {
            if candidate.rows.iter().any(|staged| staged.id == id) {
                candidate.live_tail = Some(row);
                return true;
            }
        }
        false
    }

    pub fn staged_tail(&self, id: StagingId) -> Option<&CapturedRow> {
        self.staging
            .iter()
            .find(|candidate| candidate.rows.iter().any(|staged| staged.id == id))
            .and_then(|candidate| candidate.live_tail.as_ref())
    }

    /// Number of physical rows in the sole candidate which still continues into live row zero.
    pub fn unclosed_candidate_len(&self) -> usize {
        self.staging
            .back()
            .filter(|candidate| candidate.rows.last().is_some_and(|row| row.row.continues))
            .map_or(0, |candidate| candidate.rows.len())
    }

    /// Return the unfinished logical-line prefix to its vendor-native resize owner.
    ///
    /// This is the bounded inverse of a resize harvest. Finalized lines never enter this path.
    pub fn take_unclosed_candidate(&mut self) -> Vec<StagedRow> {
        if self.unclosed_candidate_len() == 0 {
            return Vec::new();
        }
        let candidate = self
            .staging
            .pop_back()
            .expect("an unclosed candidate was observed immediately before removal");
        self.staging_rows -= candidate.rows.len();
        candidate.rows
    }

    pub fn evict_oldest(&mut self, count: usize) -> Vec<TranscriptId> {
        let mut removed = Vec::new();
        for _ in 0..count {
            if let Some(line) = self.frozen.pop_front() {
                self.frozen_bytes = self.frozen_bytes.saturating_sub(line.resident_bytes());
                removed.push(line.id);
            }
        }
        if !removed.is_empty() {
            self.source_generation.0 += 1;
        }
        removed
    }

    /// ED3 and quota eviction intentionally share this deletion pipeline: the caller runs the
    /// returned ids through the document's deletion, exactly as it does an eviction's.
    pub fn clear_history(&mut self) -> Vec<TranscriptId> {
        let mut removed = self
            .frozen
            .drain(..)
            .map(|line| line.id)
            .collect::<Vec<_>>();
        self.frozen_bytes = 0;
        self.staging.clear();
        self.staging_rows = 0;
        self.resize_staging.clear();
        self.source_generation.0 += 1;
        // Staging IDs are not among the removed. The caller must explicitly relocate their anchors by
        // invoking HistoryDocument::delete_transaction with clear_staging=true; generation only
        // invalidates versioned work and is not an anchor-deletion mechanism.
        removed.shrink_to_fit();
        removed
    }

    /// RIS/DECCOLM invalidates candidates but retains already frozen history.
    pub fn invalidate_staging(&mut self) {
        self.staging.clear();
        self.staging_rows = 0;
        self.resize_staging.clear();
        self.source_generation.0 += 1;
    }

    fn finalize(&mut self, candidate: FreezeCandidate, wrap_split: bool) -> FinalizedLine {
        let id = TranscriptId(self.next_transcript);
        self.next_transcript += 1;
        let (line, mappings) = normalize(id, self.source_generation, candidate.rows, wrap_split);
        self.frozen.push_back(line.clone());
        // The stored copy, not the one handed back: cloning a `Vec`/`String` sizes
        // the allocation to its length, so the store's line is the cheaper of the
        // two and it is the one the process is holding.
        self.frozen_bytes += self
            .frozen
            .back()
            .expect("the line was pushed immediately above")
            .resident_bytes();
        let removed = self.enforce_frozen_limits();
        self.pending_evictions.extend(removed);
        FinalizedLine { line, mappings }
    }

    /// Bring frozen history back inside **both** of its limits, oldest first.
    ///
    /// The reader named a number of lines; [`FROZEN_BYTES_PER_LINE`] turns that
    /// same number into the memory it may cost. Whichever arrives first is the one
    /// that binds, and neither is a second eviction mechanism: both count how many
    /// lines have to go and then hand that one number to [`Self::evict_oldest`], so
    /// the removed ids, the single source-generation bump, and everything
    /// `delete_history` retires downstream are character for character what a
    /// line-count overflow has always produced.
    ///
    /// **The newest line is never evicted.** A capacity of N lines promises at
    /// minimum the line just printed, so a single line wider than the whole ceiling
    /// stays and the ceiling is exceeded — the alternative is a terminal that
    /// forgets its own last output.
    ///
    /// Costed at the rate it is called: the line-count arm is a subtraction, and
    /// the byte arm walks only the lines it is about to delete, which in steady
    /// state is one. On a pane that is inside both limits — every ordinary pane —
    /// it is two comparisons and a return. That is counted rather than timed, by
    /// `the_byte_ceiling_costs_an_ordinary_pane_nothing`: the weighings a capture
    /// performs are the same two integers whether the store holds a thousand lines
    /// or fifty thousand.
    fn enforce_frozen_limits(&mut self) -> Vec<TranscriptId> {
        let budget = self.frozen_byte_budget();
        let count_overflow = self.frozen.len().saturating_sub(self.frozen_quota);
        if self.frozen_bytes <= budget {
            // The ordinary pane, and the reason this costs nothing there: history
            // is inside the ceiling, so the reader's line count is the only limit
            // that has anything to say and the ceiling is one comparison.
            return if count_overflow == 0 {
                Vec::new()
            } else {
                self.evict_oldest(count_overflow)
            };
        }
        let total = self.frozen.len();
        let mut doomed = 0_usize;
        let mut carried = self.frozen_bytes;
        for line in &self.frozen {
            let over_lines = doomed < count_overflow;
            let over_bytes = carried > budget && total - doomed > 1;
            if !over_lines && !over_bytes {
                break;
            }
            carried -= line.resident_bytes();
            doomed += 1;
        }
        if doomed == 0 {
            return Vec::new();
        }
        self.evict_oldest(doomed)
    }

    fn enforce_staging_quota(&mut self) -> Vec<FinalizedLine> {
        let mut finalized = Vec::new();
        while self.staging_rows > self.staging_quota {
            let Some(candidate) = self.staging.pop_front() else {
                break;
            };
            self.staging_rows -= candidate.rows.len();
            let wrap_split = candidate.rows.last().is_some_and(|row| row.row.continues);
            finalized.push(self.finalize(candidate, wrap_split));
        }
        finalized
    }
}

fn normalize(
    id: TranscriptId,
    generation: SourceGeneration,
    rows: Vec<StagedRow>,
    wrap_split: bool,
) -> (FrozenLine, Vec<AnchorMapping>) {
    let mut text = String::new();
    let mut styles: Vec<StyleSpan> = Vec::new();
    let mut fragments = Vec::new();
    let mut shell_marks = Vec::new();
    let mut mappings = Vec::new();
    let mut command_output_write = true;

    for staged in rows {
        let fragment_start = text.len() as u32;
        let grapheme_base = text.graphemes(true).count() as u32;
        mappings.push(AnchorMapping {
            staging_id: staged.id,
            transcript_id: id,
            grapheme_base: GraphemeOffset(grapheme_base),
        });
        let CapturedRow {
            mut cells,
            continues,
            shell_mark,
            captured_columns,
        } = staged.row;
        if let Some(mark) = shell_mark {
            shell_marks.push((fragment_start, mark));
        }
        // Over every cell the row arrived with, before the padding trim below, so that this asks
        // exactly what the live plane asks of the same row.
        command_output_write &= !cells.iter().any(CapturedCell::carries_unclaimed_text);

        // A WRAPLINE fragment owns every cell through its wrap boundary.  In particular a space
        // in the final column is source text, not padding; trimming it turns "find path" into
        // "findpath" when logical rows are later rejoined.  Only hard line ends trim padding,
        // and only visually inert padding: a trailing space carrying a non-default background
        // (or reverse video) paints a bar the application drew — Codex's prompt echo — so it is
        // content and must survive freezing.
        if !continues {
            while cells.last().is_some_and(|c| {
                !c.wide_spacer
                    && c.text.chars().all(char::is_whitespace)
                    && c.style.background == TerminalColor::Named(17)
                    && !c.style.flags.contains(CellFlags::INVERSE)
            }) {
                cells.pop();
            }
        }
        for cell in cells.into_iter().filter(|c| !c.wide_spacer) {
            let start = text.len() as u32;
            text.push_str(&cell.text);
            let end = text.len() as u32;
            if let Some(previous) = styles.last_mut().filter(|s| {
                s.byte_end == start && s.style == cell.style && s.hyperlink == cell.hyperlink
            }) {
                previous.byte_end = end;
            } else if start != end {
                styles.push(StyleSpan {
                    byte_start: start,
                    byte_end: end,
                    style: cell.style,
                    hyperlink: cell.hyperlink,
                });
            }
        }
        fragments.push(PhysicalFragment {
            byte_start: fragment_start,
            byte_end: text.len() as u32,
            soft_wrapped: continues,
            captured_columns,
        });
    }

    let mut grapheme_boundaries = text
        .grapheme_indices(true)
        .map(|(i, _)| i as u32)
        .collect::<Vec<_>>();
    grapheme_boundaries.push(text.len() as u32);
    grapheme_boundaries.dedup();
    (
        FrozenLine {
            id,
            source_generation: generation,
            text,
            grapheme_boundaries,
            styles,
            fragments,
            shell_marks,
            wrap_split,
            command_output_write,
        },
        mappings,
    )
}

/// **Test-only: how many frozen lines this thread has weighed.**
///
/// [`FrozenLine::resident_bytes`] is the only walk the byte ceiling performs, and
/// the claim `the_byte_ceiling_costs_an_ordinary_pane_nothing` protects is a count
/// of it: one weighing for the line just frozen, one more for a line on its way
/// out, and never one per line already resident.
///
/// It is a counter rather than a clock because the regression it exists to catch
/// is invisible to both of the other instruments. Re-deriving the running sum —
/// `self.frozen_bytes = self.frozen.iter().map(FrozenLine::resident_bytes).sum()`
/// — is one line, is O(resident lines), and **allocates nothing**, so the heap
/// ledger below cannot see it; and a wall clock can only see it on a machine that
/// happens not to be busy. The number of weighings is the same integer in every
/// run, on any machine, in any build.
///
/// Thread-local on purpose: the rest of this crate's tests are freezing lines on
/// their own threads while a measured arm runs, and must not land in its total.
#[cfg(test)]
pub(crate) mod weigh_ledger {
    use std::cell::Cell;

    thread_local! {
        static WEIGHINGS: Cell<u64> = const { Cell::new(0) };
    }

    /// This thread's running total. The absolute value belongs to whatever else the
    /// thread has already done, so a measurement is always the difference between
    /// two readings.
    pub(crate) fn read() -> u64 {
        WEIGHINGS.with(Cell::get)
    }

    pub(crate) fn note() {
        WEIGHINGS.with(|weighings| weighings.set(weighings.get().wrapping_add(1)));
    }
}

/// **Test-only: the heap, counted per thread, underneath this crate's own unit
/// tests.**
///
/// The other half of the ceiling's cost claim. [`weigh_ledger`] counts the one
/// call the ceiling is allowed to make; this counts every allocation the thread
/// makes, because "and nothing else" has no single call site to put a counter in —
/// a ceiling that started collecting history into a `Vec`, or cloning a line to
/// measure it, would be the heap and would be no particular function this file
/// could have known to instrument in advance.
///
/// Modelled on `bt_term::session`'s ledger of the same name, for the same reason
/// it was built: the heap draw does not move when the machine does.
/// `#[cfg(test)]` keeps it to the lib's test binary — the shipped crate has no
/// allocator of its own, and this crate has no integration test target whose
/// allocator this could displace.
///
/// Thread-local on purpose, exactly as above.
#[cfg(test)]
pub(crate) mod heap_ledger {
    use std::cell::Cell;

    thread_local! {
        static BYTES: Cell<u64> = const { Cell::new(0) };
        static ALLOCATIONS: Cell<u64> = const { Cell::new(0) };
    }

    /// One reading of this thread's heap. Absolute values belong to whatever else
    /// the thread has done; a measurement is always a difference — see
    /// [`Draw::since`].
    #[derive(Clone, Copy, Debug, Eq, PartialEq)]
    pub(crate) struct Draw {
        pub(crate) bytes: u64,
        pub(crate) allocations: u64,
    }

    impl Draw {
        /// What this thread has asked the allocator for since `before` was read.
        pub(crate) fn since(self, before: Self) -> Self {
            Self {
                bytes: self.bytes - before.bytes,
                allocations: self.allocations - before.allocations,
            }
        }
    }

    pub(crate) fn read() -> Draw {
        Draw {
            bytes: BYTES.with(Cell::get),
            allocations: ALLOCATIONS.with(Cell::get),
        }
    }

    fn charge(bytes: u64) {
        BYTES.with(|counter| counter.set(counter.get().wrapping_add(bytes)));
        ALLOCATIONS.with(|counter| counter.set(counter.get().wrapping_add(1)));
    }

    struct HeapCounter;

    #[expect(
        unsafe_code,
        reason = "a global allocator has no safe form. Every method here forwards to \
                  `std::alloc::System` with its arguments unchanged and adds nothing but two \
                  thread-local counter bumps, so the safety contract is exactly System's."
    )]
    unsafe impl std::alloc::GlobalAlloc for HeapCounter {
        unsafe fn alloc(&self, layout: std::alloc::Layout) -> *mut u8 {
            charge(layout.size() as u64);
            unsafe { std::alloc::System.alloc(layout) }
        }

        unsafe fn alloc_zeroed(&self, layout: std::alloc::Layout) -> *mut u8 {
            charge(layout.size() as u64);
            unsafe { std::alloc::System.alloc_zeroed(layout) }
        }

        unsafe fn realloc(
            &self,
            ptr: *mut u8,
            layout: std::alloc::Layout,
            new_size: usize,
        ) -> *mut u8 {
            // A grow is charged for the growth only; a shrink returns memory and is charged
            // nothing. Forwarding to System's own `realloc` matters for more than speed: routing
            // it through `alloc` + copy + `dealloc` instead would change what every `Vec` in this
            // binary does.
            charge(new_size.saturating_sub(layout.size()) as u64);
            unsafe { std::alloc::System.realloc(ptr, layout, new_size) }
        }

        unsafe fn dealloc(&self, ptr: *mut u8, layout: std::alloc::Layout) {
            unsafe { std::alloc::System.dealloc(ptr, layout) }
        }
    }

    #[global_allocator]
    static HEAP_COUNTER: HeapCounter = HeapCounter;
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_two_hundred_forty_protocol_slots_are_xterms_and_the_sixteen_are_nobodys() {
        use super::indexed_cube_color;

        // The scheme's sixteen have no protocol answer.
        for index in 0..16u8 {
            assert_eq!(indexed_cube_color(index), None, "index {index}");
        }
        // The cube's corners, which every terminal agrees on.
        assert_eq!(indexed_cube_color(16), Some([0x00, 0x00, 0x00]));
        assert_eq!(indexed_cube_color(21), Some([0x00, 0x00, 0xff]));
        assert_eq!(indexed_cube_color(196), Some([0xff, 0x00, 0x00]));
        assert_eq!(indexed_cube_color(231), Some([0xff, 0xff, 0xff]));
        // The grey ramp's ends, which stop short of both black and white on
        // purpose - 8 and 238, not 0 and 255.
        assert_eq!(indexed_cube_color(232), Some([0x08, 0x08, 0x08]));
        assert_eq!(indexed_cube_color(255), Some([0xee, 0xee, 0xee]));
    }

    use super::*;

    fn osc_8_row_with_continuation(label: &str, target: &str, continues: bool) -> CapturedRow {
        let hyperlink = CellHyperlink {
            id: Some(Arc::from("program-link")),
            uri: Arc::from(target),
        };
        let cells = label
            .chars()
            .map(|character| CapturedCell {
                text: character.into(),
                hyperlink: Some(hyperlink.clone()),
                ..CapturedCell::default()
            })
            .collect::<Vec<_>>();
        let mut row = CapturedRow {
            captured_columns: cells.len() as u32,
            cells,
            continues,
            shell_mark: None,
        };
        row.trim_program_url_hyperlink_spans();
        row
    }

    fn osc_8_row(label: &str, target: &str) -> CapturedRow {
        osc_8_row_with_continuation(label, target, false)
    }

    fn assert_osc_8_span(label: &str, target: &str, linked_text: &str) -> CapturedRow {
        let row = osc_8_row(label, target);
        let captured_label = row
            .cells
            .iter()
            .filter(|cell| !cell.wide_spacer)
            .map(|cell| cell.text.as_str())
            .collect::<String>();
        let captured_link = row
            .cells
            .iter()
            .filter(|cell| cell.hyperlink.is_some() && !cell.wide_spacer)
            .map(|cell| cell.text.as_str())
            .collect::<String>();
        assert_eq!(captured_label, label);
        assert_eq!(captured_link, linked_text);
        assert!(
            row.cells
                .iter()
                .filter_map(|cell| cell.hyperlink.as_ref())
                .all(|link| link.uri.as_ref() == target)
        );
        row
    }

    /// RED (T-71B): bypass `trim_program_url_hyperlink_spans` in `osc_8_row`.
    #[test]
    fn osc_8_url_ends_before_chinese_punctuation() {
        assert_osc_8_span(
            "https://x.test/a。顶部四组开关",
            "https://x.test/a",
            "https://x.test/a",
        );
        assert_osc_8_span(
            "https://x.test/a。顶部",
            "https://x.test/a。顶部",
            "https://x.test/a",
        );
    }

    /// RED (T-71B): bypass `trim_program_url_hyperlink_spans` in `osc_8_row`.
    #[test]
    fn osc_8_url_ends_before_an_ideograph() {
        assert_osc_8_span(
            "https://x.test/a中文",
            "https://x.test/a",
            "https://x.test/a",
        );
    }

    /// RED (T-71B): remove the address-prefix guard in `trim_program_url_hyperlink_spans`.
    #[test]
    fn osc_8_url_keeps_a_program_chosen_label() {
        for label in ["文档", "[1]", "English 中文", "https://other.test/a。文档"] {
            assert_osc_8_span(label, "https://x.test/a", label);
        }
    }

    /// RED (F-SWEEP-2-048) — **a declared web target whose host does not parse is no
    /// declaration**: every cell of the span is handed back as plain text, label and all, so the
    /// recogniser reads it.
    ///
    /// MUTATION: trust every declaration (drop the `web_host_parses` arm in
    /// `trim_program_url_hyperlink_spans`) and the first rows keep a link to a target with a
    /// full-width colon in its host.
    #[test]
    fn a_declared_target_whose_host_does_not_parse_is_no_declaration() {
        for (label, target) in [
            ("http://www.glancepc.com：", "http://www.glancepc.com："),
            ("http://www.glancepc.com：官网", "http://www.glancepc.com："),
            ("官网", "https://例子.测试：/文档"),
            ("https://a b.test/", "https://a b.test/"),
        ] {
            let row = osc_8_row(label, target);
            assert!(
                row.cells.iter().all(|cell| cell.hyperlink.is_none()),
                "{label:?} declared {target:?}, whose host does not parse"
            );
        }
    }

    /// RED (F-SWEEP-2-048) — **a declared target with a host keeps its declaration**, exactly as
    /// before: a program-chosen label, an internationalised host, a port, a loopback address.
    ///
    /// MUTATION: refuse every non-ASCII host in `web_host_parses` and the IDN rows go red.
    #[test]
    fn a_declared_target_whose_host_parses_is_kept() {
        for (label, target) in [
            ("官网", "http://www.glancepc.com/"),
            ("https://例子.测试/文档", "https://例子.测试/文档"),
            ("文档", "https://例子.测试/文档"),
            ("http://localhost:5173/", "http://localhost:5173/"),
            ("[::1]", "http://[::1]:8080/"),
        ] {
            assert_osc_8_span(label, target, label);
        }
    }

    /// RED (F-SWEEP-2-048) — **the one host check reads a host the way a browser does.**
    ///
    /// MUTATION: return `true` for any non-empty host and the full-width colon passes; read the
    /// whole authority without setting the port aside and `localhost:5173` fails.
    #[test]
    fn the_host_check_reads_a_host_the_way_a_browser_does() {
        for (authority, parses) in [
            ("www.glancepc.com", true),
            ("www.glancepc.com：", false),
            ("www.glancepc.com。", true),
            ("例子.测试", true),
            ("例子.测试：8080", false),
            ("localhost:5173", true),
            ("127.0.0.1", true),
            ("[::1]:8080", true),
            ("user@example.com", true),
            ("a b.test", false),
            ("[::1", false),
            ("", false),
        ] {
            assert_eq!(web_host_parses(authority), parses, "{authority:?}");
        }
    }

    /// RED (T-71B): turn the no-terminator branch into a boundary before the last byte.
    #[test]
    fn osc_8_url_keeps_an_exact_address() {
        for label in ["https://x.test/a", "x.test/a", "https://x.test/%E4%B8%AD"] {
            let target = if label.starts_with("https://") {
                label
            } else {
                "https://x.test/a"
            };
            assert_osc_8_span(label, target, label);
        }
    }

    /// RED (T-71B): scan for a terminator from byte zero instead of after `prefix_len`.
    #[test]
    fn osc_8_url_keeps_an_exact_iri_address() {
        assert_osc_8_span(
            "https://例子.test/a",
            "https://例子.test/a",
            "https://例子.test/a",
        );
    }

    /// RED (T-71B): scan for a terminator from byte zero instead of after `prefix_len`.
    #[test]
    fn osc_8_url_trims_an_iri_tail_after_the_address() {
        assert_osc_8_span(
            "https://例子.test/a。顶部",
            "https://例子.test/a",
            "https://例子.test/a",
        );
    }

    /// RED (T-71B): scan for a terminator from byte zero instead of after `prefix_len`.
    #[test]
    fn osc_8_url_trims_a_scheme_elided_iri_after_the_address() {
        assert_osc_8_span("例子.test/a顶部", "https://例子.test/a", "例子.test/a");
    }

    /// RED (T-71B): remove the scheme-elided prefix alternative.
    #[test]
    fn osc_8_url_trims_a_scheme_elided_address() {
        assert_osc_8_span("x.test/a。b", "https://x.test/a", "x.test/a");
        assert_osc_8_span("x.test/a中文", "http://x.test/a", "x.test/a");
    }

    /// RED (T-71B): remove the address-prefix guard so the continuation is trimmed too.
    #[test]
    fn osc_8_url_soft_wrap_trims_only_the_address_row() {
        let address_row =
            osc_8_row_with_continuation("https://x.test/a。顶部四", "https://x.test/a", true);
        let continuation_row = osc_8_row("组开关", "https://x.test/a");

        assert!(address_row.continues);
        assert_eq!(
            address_row
                .cells
                .iter()
                .filter(|cell| cell.hyperlink.is_some())
                .map(|cell| cell.text.as_str())
                .collect::<String>(),
            "https://x.test/a"
        );
        assert_eq!(
            continuation_row
                .cells
                .iter()
                .filter(|cell| cell.hyperlink.is_some())
                .map(|cell| cell.text.as_str())
                .collect::<String>(),
            "组开关"
        );
        assert!(!continuation_row.continues);
    }

    /// RED (T-71B): let non-HTTP(S) targets pass the scheme gate with a zero-length scheme.
    #[test]
    fn osc_8_url_keeps_non_http_targets_whole() {
        assert_osc_8_span("file:///tmp/a 文档", "file:///tmp/a", "file:///tmp/a 文档");
        assert_osc_8_span(
            "mailto:x@example.test 中文",
            "mailto:x@example.test",
            "mailto:x@example.test 中文",
        );
    }

    /// RED (T-71B): add `.` to `is_url_terminator`.
    #[test]
    fn osc_8_url_keeps_an_ascii_punctuation_tail() {
        assert_osc_8_span("https://x.test/a.", "https://x.test/a", "https://x.test/a.");
    }

    /// RED (T-71B): bypass capture-time trimming; the visible suffix regains the OSC 8 claim.
    #[test]
    fn osc_8_url_clipped_prefix_leaves_trailing_chinese_plain() {
        let address = "https://x.test/a";
        let row = osc_8_row("https://x.test/a。顶部四组开关", address);
        let address_end = address.chars().count();
        assert!(row.cells[..address_end].iter().all(|cell| {
            cell.hyperlink
                .as_ref()
                .is_some_and(|link| link.uri.as_ref() == address)
        }));
        let clipped = &row.cells[address_end..];
        assert_eq!(
            clipped
                .iter()
                .map(|cell| cell.text.as_str())
                .collect::<String>(),
            "。顶部四组开关"
        );
        assert!(
            clipped.iter().all(|cell| cell.hyperlink.is_none()),
            "horizontal windowing after capture must not restore the trimmed claim"
        );
    }

    fn nz(value: usize) -> NonZeroUsize {
        NonZeroUsize::new(value).unwrap()
    }

    #[test]
    fn partial_wrap_waits_then_freezes_as_one_logical_line() {
        let mut store = TranscriptStore::new(nz(8));
        let first = store.capture(CapturedRow::plain("ab  ", true));
        assert!(first.finalized.is_empty());
        let second = store.capture(CapturedRow::plain("c", false));
        assert_eq!(second.finalized[0].line.text, "ab  c");
        assert_eq!(second.finalized[0].line.fragments.len(), 2);
    }

    /// Every fragment carries the grid it came off, and a resize in the middle of a wrapped line
    /// leaves one logical line holding two different ones.
    ///
    /// It has to be recorded here because there is nowhere later to recover it from: the pane is
    /// resized and the frozen line is not, so once the row is off the grid nothing on the screen
    /// remembers how wide it was when the application chose to end it. §7.1.5k ①'s gate is the
    /// consumer (`docs/plans/horizontal-scroll/plan.md` §5.4), and it reads each fragment's own
    /// number rather than spreading one across the line.
    #[test]
    fn every_fragment_remembers_the_grid_it_was_captured_on() {
        let mut store = TranscriptStore::new(nz(8));
        store.capture(CapturedRow::plain_on_grid("first half ", true, 20));
        let finalized = store.capture(CapturedRow::plain_on_grid("tail", false, 9));
        let line = &finalized.finalized[0].line;
        assert_eq!(line.text, "first half tail");
        assert_eq!(
            line.fragments
                .iter()
                .map(|fragment| (fragment.soft_wrapped, fragment.captured_columns))
                .collect::<Vec<_>>(),
            vec![(true, 20), (false, 9)]
        );
        // `plain` states its own width, so an ordinary fixture is honest without being told.
        assert_eq!(CapturedRow::plain("abc", false).captured_columns, 3);
    }

    #[test]
    fn soft_wrap_preserves_a_boundary_space_while_hard_end_trims_padding() {
        let mut store = TranscriptStore::new(nz(8));
        store.capture(CapturedRow::plain("find ", true));
        let finalized = store.capture(CapturedRow::plain("path   ", false));
        assert_eq!(finalized.finalized[0].line.text, "find path");
    }

    #[test]
    fn harvested_wrap_split_preserves_boundary_cells_without_joining_the_next_row() {
        let mut store = TranscriptStore::new(nz(8));
        let first = store.capture_wrap_split(CapturedRow::plain("find ", true));
        let second = store.capture_wrap_split(CapturedRow::plain("path", false));

        assert_eq!(first.finalized[0].line.text, "find ");
        assert!(first.finalized[0].line.wrap_split);
        assert_eq!(second.finalized[0].line.text, "path");
        assert_eq!(store.frozen().len(), 2);
    }

    #[test]
    fn harvest_batch_boundary_prevents_wrapline_from_joining_the_next_batch() {
        let mut store = TranscriptStore::new(nz(8));
        store.capture(CapturedRow::plain("batch-one", true));
        let first = store.finalize_all_candidates();
        let second = store.capture(CapturedRow::plain("batch-two", false));

        assert_eq!(first[0].line.text, "batch-one");
        assert!(first[0].line.wrap_split);
        assert_eq!(second.finalized[0].line.text, "batch-two");
        assert_eq!(store.frozen().len(), 2);
    }

    #[test]
    fn resize_and_quota_force_wrap_split() {
        let mut store = TranscriptStore::new(nz(1));
        let first = store.capture(CapturedRow::plain("head", true));
        assert!(first.finalized.is_empty());
        let overflow = store.capture(CapturedRow::plain("tail", true));
        assert!(overflow.finalized[0].line.wrap_split);

        store.capture(CapturedRow::plain("again", true));
        assert!(store.finalize_all_candidates()[0].line.wrap_split);
    }

    #[test]
    fn resize_staging_is_projectable_but_stays_reversible_as_one_batch() {
        let mut store = TranscriptStore::new(nz(8));
        let ids = store.stage_resize_rows(vec![
            CapturedRow::plain("closed", false),
            CapturedRow::plain("wrapped", true),
        ]);

        assert_eq!(store.staging_len(), 2);
        assert_eq!(
            store.staged_rows().map(|row| row.id).collect::<Vec<_>>(),
            ids
        );
        assert!(store.frozen().is_empty());

        let returned = store.take_resize_staging();
        assert_eq!(returned.len(), 2);
        assert_eq!(store.staging_len(), 0);
        assert!(store.frozen().is_empty());
    }

    #[test]
    fn final_resize_commit_preserves_staging_ids_for_anchor_relocation() {
        let mut store = TranscriptStore::new(nz(8));
        let ids = store.stage_resize_rows(vec![
            CapturedRow::plain("closed", false),
            CapturedRow::plain("wrapped", true),
        ]);

        let committed = store.commit_resize_staging();
        assert_eq!(committed.len(), 2);
        assert_eq!(committed[0].finalized[0].mappings[0].staging_id, ids[0]);
        assert!(committed[1].finalized.is_empty());
        assert_eq!(store.staged_rows().next().map(|row| row.id), Some(ids[1]));
        assert_eq!(store.unclosed_candidate_len(), 1);
    }

    #[test]
    fn normalization_keeps_graphemes_links_and_drops_wide_spacers() {
        let mut store = TranscriptStore::new(nz(8));
        let linked = CapturedCell {
            text: "e\u{301}".into(),
            hyperlink: Some(CellHyperlink::implicit("https://example.test")),
            ..CapturedCell::default()
        };
        let spacer = CapturedCell {
            wide_spacer: true,
            ..CapturedCell::default()
        };
        let result = store.capture(CapturedRow {
            cells: vec![linked, spacer, CapturedCell::plain(" ")],
            continues: false,
            shell_mark: Some("prompt".into()),
            captured_columns: 3,
        });
        let line = &result.finalized[0].line;
        assert_eq!(line.text, "e\u{301}");
        assert_eq!(line.grapheme_boundaries, vec![0, 3]);
        assert_eq!(
            line.styles[0].hyperlink.as_ref().map(|link| &*link.uri),
            Some("https://example.test")
        );
        assert_eq!(line.shell_marks[0].1, "prompt");
    }

    #[test]
    fn mutable_staging_can_be_rewritten_and_eviction_names_the_line() {
        let mut store = TranscriptStore::new(nz(8));
        let staged = store.capture(CapturedRow::plain("old", true));
        assert!(store.rewrite_staged(staged.staging_id, CapturedRow::plain("new", true)));
        assert_eq!(
            store.staged_tail(staged.staging_id),
            Some(&CapturedRow::plain("new", true))
        );
        let finalized = store.finalize_all_candidates().remove(0);
        assert_eq!(finalized.line.text, "old");
        let removed = store.evict_oldest(1);
        assert_eq!(removed, vec![finalized.line.id]);
        assert!(
            store.frozen().is_empty(),
            "the evicted line is no longer held"
        );
    }

    #[test]
    fn unfinished_candidate_can_return_to_vendor_without_thawing_frozen_lines() {
        let mut store = TranscriptStore::new(nz(8));
        let frozen = store.capture(CapturedRow::plain("closed", false));
        assert_eq!(frozen.finalized.len(), 1);
        let first = store.capture(CapturedRow::plain("active-1", true));
        let second = store.capture(CapturedRow::plain("active-2", true));

        assert_eq!(store.unclosed_candidate_len(), 2);
        assert_eq!(
            store
                .take_unclosed_candidate()
                .into_iter()
                .map(|row| row.id)
                .collect::<Vec<_>>(),
            [first.staging_id, second.staging_id]
        );
        assert_eq!(store.unclosed_candidate_len(), 0);
        assert_eq!(store.staging_len(), 0);
        assert_eq!(store.frozen().len(), 1);
        assert_eq!(store.frozen()[0].text, "closed");
    }

    #[test]
    fn frozen_quota_is_enforced_by_the_store() {
        let mut store = TranscriptStore::with_quotas(nz(8), nz(2));
        for text in ["one", "two", "three"] {
            store.capture(CapturedRow::plain(text, false));
        }
        assert_eq!(
            store
                .frozen()
                .iter()
                .map(|line| line.text.as_str())
                .collect::<Vec<_>>(),
            vec!["two", "three"]
        );
        assert_eq!(store.take_evictions(), vec![TranscriptId(1)]);
    }

    /// PIN — **a capacity binds the moment it is named**, and lowering one deletes
    /// the oldest lines at once rather than waiting for output that may never come.
    ///
    /// The alternative was never "keep them": `finalize` already evicts
    /// `len - quota` in one go, so a smaller number installed lazily would still
    /// drop every overflowing line — just at whichever unpredictable later moment
    /// the next line was frozen. Doing it here makes the deletion attributable to
    /// the answer that caused it, which is also what lets a caller run the removed
    /// ids through the ordinary history-deletion pipeline in the same turn.
    #[test]
    fn lowering_the_frozen_quota_evicts_the_oldest_at_once() {
        let mut store = TranscriptStore::with_quotas(nz(8), nz(8));
        for text in ["one", "two", "three", "four"] {
            store.capture(CapturedRow::plain(text, false));
        }
        assert_eq!(store.frozen().len(), 4);
        assert!(store.take_evictions().is_empty());

        let removed = store.set_frozen_quota(nz(2));
        assert_eq!(removed, vec![TranscriptId(1), TranscriptId(2)]);
        assert_eq!(
            store
                .frozen()
                .iter()
                .map(|line| line.text.as_str())
                .collect::<Vec<_>>(),
            vec!["three", "four"],
            "the oldest go, because history is read from its newest end"
        );
        assert_eq!(store.frozen_quota(), 2);
        assert!(
            store.take_evictions().is_empty(),
            "the removal is handed to the caller directly, not left in the pending \
             channel for whoever drains it next"
        );
    }

    /// PIN — **raising a capacity resurrects nothing and admits more**, which is
    /// the honest asymmetry of the pair: a line already deleted is gone, so the
    /// only thing a larger number can change is the future.
    #[test]
    fn raising_the_frozen_quota_keeps_what_is_there_and_admits_more() {
        let mut store = TranscriptStore::with_quotas(nz(8), nz(2));
        for text in ["one", "two", "three"] {
            store.capture(CapturedRow::plain(text, false));
        }
        assert_eq!(store.frozen().len(), 2);

        assert!(
            store.set_frozen_quota(nz(4)).is_empty(),
            "growing deletes nothing"
        );
        assert_eq!(
            store
                .frozen()
                .iter()
                .map(|line| line.text.as_str())
                .collect::<Vec<_>>(),
            vec!["two", "three"],
            "and `one` does not come back"
        );
        for text in ["four", "five"] {
            store.capture(CapturedRow::plain(text, false));
        }
        assert_eq!(
            store
                .frozen()
                .iter()
                .map(|line| line.text.as_str())
                .collect::<Vec<_>>(),
            vec!["two", "three", "four", "five"],
            "the new room is real"
        );
    }

    /// One 80-column line's cost, and the shapes that leave it behind.
    ///
    /// §7.1.6g read the whole `Scrollback` ladder off a single measurement — "one
    /// 80-column frozen line occupies 588 bytes, so the ladder spans about 14 MB to
    /// 112 MB a pane" — and then the measurement was left to drift: `CellHyperlink`
    /// grew its OSC 8 `id`, which widened every `StyleSpan` by eight bytes. A number
    /// a document quotes has to be a number something re-derives, so this is where
    /// the ladder's arithmetic lives from now on — in both directions, since the
    /// day `CellHyperlink` began sharing those two strings the ladder got shorter.
    ///
    /// It also prints the shape the ladder never costed, which is the whole reason
    /// there is a byte ceiling at all.
    #[test]
    fn the_shape_of_a_frozen_line_is_measured_not_remembered() {
        fn cost(text: &str) -> usize {
            let mut store = TranscriptStore::new(DEFAULT_STAGING_QUOTA);
            store.capture(CapturedRow::plain(text, false));
            store.frozen()[0].resident_bytes()
        }

        let plain_80 = cost(&"x".repeat(80));
        let wide_4000 = cost(&"x".repeat(4_000));
        let cjk_80 = cost(&"漢".repeat(40));

        // The heaviest ordinary line there is: 80 columns changing colour every
        // fourth one, which is about as much styling as a terminal ever paints.
        let mut store = TranscriptStore::new(DEFAULT_STAGING_QUOTA);
        store.capture(CapturedRow {
            cells: (0..80_u8)
                .map(|column| {
                    let mut cell = CapturedCell::plain("x");
                    cell.style.foreground = TerminalColor::Indexed(16 + column / 4);
                    cell
                })
                .collect(),
            continues: false,
            shell_mark: None,
            captured_columns: 80,
        });
        let rainbow_80 = store.frozen()[0].resident_bytes();

        eprintln!(
            "FROZEN_LINE_COST style_span={} frozen_line_struct={} plain_80={plain_80} \
             cjk_80={cjk_80} rainbow_80={rainbow_80} wide_4000={wide_4000} \
             ceiling_per_line={FROZEN_BYTES_PER_LINE}",
            std::mem::size_of::<StyleSpan>(),
            std::mem::size_of::<FrozenLine>(),
        );
        // Asserted, not described: twenty style spans are most of the ceiling, so
        // a `StyleSpan` that gains a field has to re-open `FROZEN_BYTES_PER_LINE`
        // rather than quietly shorten a rainbow pane's history.
        //
        // Re-derived 2026-08-24 when `captured_columns` joined every fragment
        // (horizontal step one): four bytes a line, 2,000 → 2,004, and the
        // ceiling still clears it with 2.1% to spare — so the ceiling stands.
        //
        // Re-derived 2026-09-08 when `CellHyperlink` began sharing its two strings
        // instead of owning a copy per cell: a `String` is twenty-four bytes and an
        // `Arc<str>` is sixteen, so every `StyleSpan` lost sixteen and the heaviest
        // line lost twenty of those. The rare direction — a line got cheaper — and
        // the ceiling stays where it is, because what it bounds is the flood below
        // and not this line.
        assert_eq!(rainbow_80, 1_684, "the heaviest 80-column line there is");
        assert!(
            rainbow_80 < FROZEN_BYTES_PER_LINE,
            "the heaviest 80-column line costs {rainbow_80}, which the ceiling would take \
             history for"
        );

        // The ladder §7.1.6g published, re-derived rather than remembered.
        assert_eq!(plain_80, 620, "one 80-column frozen line");
        for (lines, megabytes) in [(25_000, 15), (100_000, 62), (200_000, 124)] {
            assert_eq!((lines * plain_80) / 1_000_000, megabytes, "{lines} lines");
        }

        // And the shape that is not on it: joining fifty physical rows into one
        // logical line costs its text once and a u32 per grapheme on top.
        assert!(
            wide_4000 > 20 * plain_80,
            "a 4,000-column line costs {wide_4000}, only {:.1}x an 80-column one",
            wide_4000 as f64 / plain_80 as f64
        );
        assert!(
            SPIKE_DEFAULT_FROZEN_QUOTA.get() * wide_4000 > 1_500 * 1024 * 1024,
            "the flood the ceiling exists for should still measure over 1.5 GiB a pane"
        );
    }

    /// RED (user report 2026-08-24, activity line) — **a line quota is not a memory
    /// bound**, and one pane can spend gigabytes obeying it exactly.
    ///
    /// `for(;;){ [Console]::Out.WriteLine('x'*4000) }` freezes one logical line per
    /// fifty physical rows, each about 20 KB, and the store keeps 100,000 of them
    /// because 100,000 is what it was told to keep. The window stayed usable (that
    /// was the livelock, fixed separately); the memory did not stop.
    ///
    /// Red run, before the ceiling existed: `lines_kept=2000 of 2000
    /// resident=40464000 budget=4096000`. Green: `lines_kept=202
    /// resident=4086864`. The store here is scaled down 50x; the shipped
    /// configuration is the same arithmetic — 1.88 GiB becomes 195 MiB.
    #[test]
    fn a_wide_line_flood_is_stopped_by_bytes_before_it_is_stopped_by_lines() {
        const LINE_QUOTA: usize = 2_000;
        const WIDTH: usize = 4_000;

        let mut store = TranscriptStore::with_quotas(DEFAULT_STAGING_QUOTA, nz(LINE_QUOTA));
        let wide = "x".repeat(WIDTH);
        let mut first = None;
        let mut last = None;
        let mut evicted = Vec::new();
        for _ in 0..LINE_QUOTA {
            for finalized in store.capture(CapturedRow::plain(&wide, false)).finalized {
                first.get_or_insert(finalized.line.id);
                last = Some(finalized.line.id);
            }
            evicted.extend(store.take_evictions());
        }
        let first = first.expect("the flood froze at least one line");
        let last = last.expect("the flood froze at least one line");

        let resident = store
            .frozen()
            .iter()
            .map(FrozenLine::resident_bytes)
            .sum::<usize>();
        eprintln!(
            "WIDE_FLOOD lines_kept={} of {LINE_QUOTA} resident={resident} budget={}",
            store.frozen().len(),
            store.frozen_byte_budget()
        );

        // The ceiling holds, and it is the thing that bound: far fewer lines than
        // the reader's number are still here.
        assert_eq!(
            resident,
            store.frozen_bytes(),
            "the running sum is the truth"
        );
        assert!(
            resident <= store.frozen_byte_budget(),
            "a pane held {resident} bytes of frozen history against a {} byte ceiling",
            store.frozen_byte_budget()
        );
        assert!(
            store.frozen().len() < LINE_QUOTA / 4,
            "bytes must bind before lines under a wide flood, but {} of {LINE_QUOTA} lines \
             survived",
            store.frozen().len()
        );

        // Oldest first, newest still arriving — the same order every other eviction
        // in this store uses.
        assert!(
            !store.frozen().iter().any(|line| line.id == first),
            "the oldest line is the one that goes"
        );
        assert_eq!(
            store.frozen().back().map(|line| line.id),
            Some(last),
            "and the newest line is still admitted"
        );
        assert!(
            evicted.contains(&first),
            "a byte-evicted line is handed out for deletion as a line-evicted one is"
        );
    }

    /// PIN — **the reader's number is still the number that binds** for a pane
    /// printing ordinary output. A ceiling that quietly shortened everybody's
    /// history would be a second, worse answer to a question the `Scrollback` row
    /// already answers.
    #[test]
    fn an_ordinary_pane_keeps_every_line_its_capacity_promised() {
        const LINE_QUOTA: usize = 5_000;

        let mut store = TranscriptStore::with_quotas(DEFAULT_STAGING_QUOTA, nz(LINE_QUOTA));
        // 80 columns, eight style runs and an OSC 8 target — a coloured `ls` line,
        // which is far heavier than the plain line the ladder was costed on.
        let mut cells = Vec::new();
        for column in 0..80_u8 {
            let mut cell = CapturedCell::plain("x");
            cell.style.foreground = TerminalColor::Indexed(16 + column / 10);
            if column < 12 {
                cell.hyperlink = Some(CellHyperlink::implicit("https://example.test/a/b/c"));
            }
            cells.push(cell);
        }
        for _ in 0..LINE_QUOTA {
            store.capture(CapturedRow {
                cells: cells.clone(),
                continues: false,
                shell_mark: None,
                captured_columns: 80,
            });
        }

        eprintln!(
            "ORDINARY_PANE lines={} resident={} budget={} per_line={}",
            store.frozen().len(),
            store.frozen_bytes(),
            store.frozen_byte_budget(),
            store.frozen_bytes() / store.frozen().len().max(1),
        );
        assert_eq!(
            store.frozen().len(),
            LINE_QUOTA,
            "the ceiling took history from a pane of ordinary width"
        );
        assert!(store.take_evictions().is_empty());
    }

    /// The ceiling has to be free on the pane that never meets it, because every
    /// pane asks it once per frozen line forever. What it may add to a freeze is one
    /// comparison against a running sum, plus one `resident_bytes` weighing of the
    /// line it is evicting — and `resident_bytes` is O(style runs) where `normalize`
    /// was already O(cells). What it may never do is walk the history it is standing
    /// on: no re-summing, no second pass, no allocation per resident line.
    ///
    /// **This used to be a ratio of two wall clocks and could not stay one.** It
    /// timed a store at its line quota against the same store with room to spare and
    /// gated the quotient at 2.0 — but the evicting arm honestly does more work than
    /// the roomy one, so the honest quotient sits just under the gate and what
    /// decides a release is whatever else the machine was doing. A shared CI runner
    /// read 998.9 ms against 490.8 ms — 2.04x, red — on a branch that does not touch
    /// this crate.
    ///
    /// The claim is a **shape**, and a shape can be counted. Three arms freeze the
    /// same four thousand lines: two panes at their line quota, fifty times apart in
    /// the history the ceiling is standing on, and one with room to spare that evicts
    /// nothing. Measured 2026-09-17, and these are integers rather than samples — the
    /// same in every run, on any machine, in any build:
    ///
    /// * **two weighings a capture at both quotas** — the line just frozen, and the
    ///   line evicted to make room for it — against **one** in the arm that evicts
    ///   nothing, which is the ceiling's early return costing exactly what it claims.
    /// * **22 allocations and 6,772 B a capture, equal to the byte** across the fifty
    ///   times difference in resident history (88,011 allocations and 27,088,768 B
    ///   over each window).
    ///
    /// Both currencies are here because neither one sees the other's regression, and
    /// the wall clock saw neither. Re-deriving the running sum —
    /// `frozen.iter().map(FrozenLine::resident_bytes).sum()` in
    /// `TranscriptStore::finalize` — does not move the heap draw by a single byte,
    /// and takes the weighings to 1,002 and 50,002 a capture. Its mirror image, an
    /// O(resident) walk that never weighs a line — collecting every line's width in
    /// `TranscriptStore::enforce_frozen_limits` — leaves the weighings at two and
    /// takes the draw from 14,780 B to 406,780 B a capture. **Both were run, and the old
    /// quotient over the same arms reads 0.57 and 0.92: green, twice.** A cost
    /// proportional to resident history slows the roomy arm *more* than the evicting
    /// one, because the roomy arm is the one holding more history — so the ratio the
    /// old gate watched moves the wrong way for the very regression it was guarding.
    ///
    /// The clock is still printed, because it is what a human reads to ask whether
    /// this got slower. It is no longer what the test concludes from.
    #[test]
    fn the_byte_ceiling_costs_an_ordinary_pane_nothing() {
        /// Captures inside the measured window, taken after the store already holds
        /// everything it is going to hold.
        const MEASURED: usize = 4_000;

        struct Arm {
            weighings: u64,
            draw: heap_ledger::Draw,
            elapsed: std::time::Duration,
        }

        /// One arm: fill a store whose capacity is `quota` lines with `resident` of
        /// them, then freeze `MEASURED` more and report what those cost.
        fn steady_state(quota: usize, resident: usize) -> Arm {
            let mut store = TranscriptStore::with_quotas(DEFAULT_STAGING_QUOTA, nz(quota));
            let row = CapturedRow::plain(
                "cargo:rerun-if-changed=crates/bt-term/src/session.rs   ok  0.42s",
                false,
            );
            for _ in 0..resident {
                store.capture(row.clone());
                store.take_evictions();
            }
            assert_eq!(
                store.frozen().len(),
                resident,
                "the fill is what the measured window will be standing on"
            );

            // Read once the store is as deep as it will get: filling it is not what
            // is being weighed.
            let weighed_before = weigh_ledger::read();
            let drawn_before = heap_ledger::read();
            let started = std::time::Instant::now();
            for _ in 0..MEASURED {
                store.capture(row.clone());
                store.take_evictions();
            }
            let arm = Arm {
                elapsed: started.elapsed(),
                weighings: weigh_ledger::read() - weighed_before,
                draw: heap_ledger::read().since(drawn_before),
            };
            assert!(store.frozen_bytes() <= store.frozen_byte_budget());
            arm
        }

        // Two panes at their line quota, fifty times apart in how much history the
        // ceiling is standing on, and one with room to spare that never evicts.
        let small = steady_state(1_000, 1_000);
        let large = steady_state(50_000, 50_000);
        let roomy = steady_state(MEASURED + 1_001, 1_000);
        for (name, arm) in [
            ("quota=1k", &small),
            ("quota=50k", &large),
            ("roomy", &roomy),
        ] {
            eprintln!(
                "CEILING_COST {name} captures={MEASURED} weighings_per_capture={} \
                 allocations_per_capture={} bytes_per_capture={} elapsed={:?}",
                arm.weighings as f64 / MEASURED as f64,
                arm.draw.allocations as f64 / MEASURED as f64,
                arm.draw.bytes as f64 / MEASURED as f64,
                arm.elapsed,
            );
        }

        assert_eq!(
            small.weighings,
            2 * MEASURED as u64,
            "a capture at the quota weighs the line it freezes and the line it evicts, and \
             nothing else"
        );
        assert_eq!(
            large.weighings, small.weighings,
            "fifty times the resident history must be weighed the same number of times: work \
             per resident line is the regression this counts"
        );
        assert_eq!(
            roomy.weighings, MEASURED as u64,
            "a pane inside both limits evicts nothing, so the only weighing is the running \
             sum's own"
        );
        assert_eq!(
            large.draw.allocations, small.draw.allocations,
            "the same captures against fifty times the history asked the allocator {} times \
             against {}",
            large.draw.allocations, small.draw.allocations,
        );
        assert_eq!(
            large.draw.bytes, small.draw.bytes,
            "the same captures against fifty times the history asked for {} B against {} B",
            large.draw.bytes, small.draw.bytes,
        );
    }

    /// PIN — **a capacity of N lines promises the newest line unconditionally.**
    /// One line wider than the whole ceiling is still that pane's most recent
    /// output, and a store that answered "nothing" would be a terminal that forgets
    /// the line it just printed.
    #[test]
    fn the_byte_ceiling_never_evicts_the_only_line() {
        let mut store = TranscriptStore::with_quotas(DEFAULT_STAGING_QUOTA, nz(1));
        let enormous = "x".repeat(FROZEN_BYTES_PER_LINE * 4);
        store.capture(CapturedRow::plain(&enormous, false));

        assert_eq!(store.frozen().len(), 1);
        assert!(store.frozen_bytes() > store.frozen_byte_budget());
        assert_eq!(store.frozen()[0].text.len(), enormous.len());
    }

    /// PIN — **the ceiling is derived, not stored.** `Scrollback` moves and the
    /// ceiling moves with it in the same turn, through the same
    /// [`TranscriptStore::set_frozen_quota`] that hands its removals back to the
    /// caller rather than leaving them in the pending channel.
    #[test]
    fn retuning_the_line_capacity_retunes_the_byte_ceiling_with_it() {
        const WIDTH: usize = 4_000;

        let mut store = TranscriptStore::with_quotas(DEFAULT_STAGING_QUOTA, nz(2_000));
        let wide = "x".repeat(WIDTH);
        for _ in 0..400 {
            store.capture(CapturedRow::plain(&wide, false));
        }
        let before = store.frozen().len();
        assert_eq!(store.frozen_byte_budget(), 2_000 * FROZEN_BYTES_PER_LINE);
        // The flood's own evictions are the capture path's; drain them so what is
        // left is the retune's alone.
        assert!(!store.take_evictions().is_empty());

        let removed = store.set_frozen_quota(nz(100));
        assert_eq!(store.frozen_byte_budget(), 100 * FROZEN_BYTES_PER_LINE);
        assert!(
            !removed.is_empty() && store.frozen().len() < before,
            "a smaller capacity binds now, by bytes as well as by lines"
        );
        assert!(store.frozen_bytes() <= store.frozen_byte_budget());
        assert!(
            store.frozen().len() < 100,
            "the new ceiling arrives before the new line count: {} lines kept for a \
             capacity of 100",
            store.frozen().len()
        );
        assert!(
            store.take_evictions().is_empty(),
            "a retune's removals are returned to the caller, not left pending"
        );
    }

    /// PIN — clearing history clears the ceiling's arithmetic with it. A running
    /// sum that survived `ESC [ 3 J` would refuse to admit lines into an empty
    /// store.
    #[test]
    fn clearing_history_returns_the_byte_ledger_to_zero() {
        let mut store = TranscriptStore::with_quotas(DEFAULT_STAGING_QUOTA, nz(8));
        for text in ["one", "two", "three"] {
            store.capture(CapturedRow::plain(text, false));
        }
        assert!(store.frozen_bytes() > 0);

        store.clear_history();
        assert_eq!(store.frozen_bytes(), 0);

        store.capture(CapturedRow::plain("after", false));
        assert_eq!(store.frozen().len(), 1);
        assert_eq!(store.frozen_bytes(), store.frozen()[0].resident_bytes());
    }

    #[test]
    fn bare_http_urls_strip_terminal_prose_punctuation() {
        let text = "See (https://example.test/a?q=1). Then \"http://localhost:3000/x!\"";
        let ranges = detect_http_urls(text);
        assert_eq!(
            ranges
                .iter()
                .map(|range| &text[range.byte_start..range.byte_end])
                .collect::<Vec<_>>(),
            ["https://example.test/a?q=1", "http://localhost:3000/x"]
        );
    }

    #[test]
    fn bare_http_urls_require_conservative_boundaries_and_hosts() {
        let text = concat!(
            "xhttps://example.test ",
            "ftp://example.test ",
            "http://intranet ",
            "http://localhost:0 ",
            "http://localhost:65536 ",
            "https://good.example"
        );
        let ranges = detect_http_urls(text);
        assert_eq!(ranges.len(), 1);
        assert_eq!(
            &text[ranges[0].byte_start..ranges[0].byte_end],
            "https://good.example"
        );
    }

    /// PIN (user report 2026-08-20) — **a bare URL ends at the first byte that cannot belong to
    /// it, and every non-ASCII byte is such a byte.**
    ///
    /// Claude Code printed three bare addresses in a row. The two with a line break after them
    /// were links; the third, followed immediately by `（带图片和表格，内容更复杂）`, was not a
    /// link at all — the scan ran on through the prose to the end of the line, and the validator
    /// then threw the entire candidate away for not being ASCII. The validator's demand that a
    /// candidate be pure ASCII and the scanner's idea of where a candidate stops must say the
    /// same sentence, so a byte `>= 0x80` terminates exactly like a space does.
    #[test]
    fn a_bare_url_ends_at_the_first_non_ascii_byte() {
        for (text, expected) in [
            (
                "https://raw.githubusercontent.com/microsoft/terminal/main/README.md（带图片和表",
                Some("https://raw.githubusercontent.com/microsoft/terminal/main/README.md"),
            ),
            (
                "https://example.test/a.md（中文）",
                Some("https://example.test/a.md"),
            ),
            (
                "https://example.test/a.md。",
                Some("https://example.test/a.md"),
            ),
            (
                "https://example.test/a.md，下一句",
                Some("https://example.test/a.md"),
            ),
            // Prose pressed against the scheme opens it (T-URL-BOUNDARY, 2026-09-28): a CJK
            // character cannot continue a scheme, so it is a boundary like a space.
            (
                "中文https://example.test/x。",
                Some("https://example.test/x"),
            ),
        ] {
            let ranges = detect_http_urls(text);
            assert_eq!(
                ranges
                    .iter()
                    .map(|range| &text[range.byte_start..range.byte_end])
                    .collect::<Vec<_>>(),
                expected.into_iter().collect::<Vec<_>>(),
                "reading `{text}`"
            );
            if expected.is_some() {
                assert!(
                    !text.as_bytes()[ranges[0].byte_end].is_ascii(),
                    "the byte the address stops before is the non-ASCII one, in `{text}`"
                );
            }
        }
    }

    /// PIN (2026-09-17, beside the printed-path scan's own promotion of the opening bracket to a
    /// terminator) — **an address keeps its ASCII brackets, and that is not the same question.**
    ///
    /// [`paths::is_opening_delimiter`] reads `(` as the end of a *name* because the closing half of
    /// the pair already ended one, so a filename carrying a bracket was unreadable either way. An
    /// address is the other case on both counts: `)` is no terminator here, `(` is legal and
    /// ordinary inside a path — every Wikipedia disambiguation link carries a balanced pair — and
    /// [`release_url_tail`] already tells a closing bracket of the address's own from the one a
    /// sentence wrapped it in by counting them. The mark the report arrived on needs nothing added
    /// here either: `（` is non-ASCII, and every non-ASCII byte has terminated an address since
    /// 2026-08-20 (the test above).
    ///
    /// [`paths::is_opening_delimiter`]: crate::paths
    #[test]
    fn an_address_keeps_the_brackets_a_filename_gives_up() {
        for (text, expected) in [
            (
                "https://en.wikipedia.org/wiki/Rust_(programming_language)",
                "https://en.wikipedia.org/wiki/Rust_(programming_language)",
            ),
            // The sentence's own bracket is still released, because it is the unbalanced one.
            ("(https://example.test/a.md)", "https://example.test/a.md"),
            // And the full-width bracket the printed-path scan was reported on needs no clause of
            // its own: it is not ASCII.
            ("https://example.test/x（见附件）", "https://example.test/x"),
        ] {
            let ranges = detect_http_urls(text);
            assert_eq!(
                ranges
                    .iter()
                    .map(|range| &text[range.byte_start..range.byte_end])
                    .collect::<Vec<_>>(),
                [expected],
                "reading `{text}`"
            );
        }
    }

    /// Every schemed address one line offers, as the printed text of each range.
    fn urls(text: &str) -> Vec<&str> {
        detect_http_urls(text)
            .into_iter()
            .map(|range| &text[range.byte_start..range.byte_end])
            .collect()
    }

    /// RED (T-URL-BOUNDARY) — **a scheme opens after any byte that cannot continue a scheme, so an
    /// address glued to CJK prose, to a colon or to an `=` is a link.**
    ///
    /// The owner's own Folio printed `对比表:http://127.0.0.1:8765/sheets/services.html(…)` and
    /// drew nothing: the byte in front of `http` was an ASCII `:`, and the leading boundary was a
    /// list — whitespace, quotes, opening brackets — that did not name it. The same list refused
    /// `见http://…`, the CJK-prose case §7.38 was written for, and `url=http://…`. The boundary is
    /// now the class: anything that is not an ASCII letter, digit, `+`, `-`, `.` or `_` (the bytes a
    /// longer scheme or identifier is spelled with). Those still refuse, so `xhttp://`,
    /// `git+https://` and `my_http://` stay dark.
    ///
    /// MUTATION: restore `is_url_leading_boundary` to
    /// `byte.is_ascii_whitespace() || matches!(byte, b'"' | b'\'' | b'(' | b'[' | b'{' | b'<')`.
    #[test]
    fn a_scheme_opens_after_any_byte_that_cannot_continue_a_scheme() {
        for (text, expected) in [
            (
                "对比表:http://example.test/b.html",
                Some("http://example.test/b.html"),
            ),
            ("见http://example.test/b。", Some("http://example.test/b")),
            ("url=http://example.test/b", Some("http://example.test/b")),
            ("a,http://example.test/b", Some("http://example.test/b")),
            ("a;https://example.test/b", Some("https://example.test/b")),
            (
                "对比表：http://example.test/b",
                Some("http://example.test/b"),
            ),
            ("见，http://example.test/b", Some("http://example.test/b")),
            ("xhttp://example.test/b", None),
            ("git+https://example.test/b", None),
            ("my_http://example.test/b", None),
            ("v2-http://example.test/b", None),
            ("a.http://example.test/b", None),
            ("9https://example.test/b", None),
        ] {
            assert_eq!(
                urls(text),
                expected.into_iter().collect::<Vec<_>>(),
                "reading `{text}`"
            );
        }
    }

    /// RED (T-URL-BOUNDARY) — **an opening bracket the address never closes ends the address
    /// before it; a balanced pair stays.**
    ///
    /// Had the scan above reached the owner's line, `(` was no terminator, and the range would have
    /// been `…services.html(Mac` — a working link with prose glued onto it, the cut/glued address
    /// §7.1.5k calls the worst place to be wrong. [`release_url_tail`] already released a `)` the
    /// address never opened; this is its mirror: a `(` or `[` the address never closes is the
    /// sentence's, and the address ends in front of it. A Wikipedia disambiguation link keeps its
    /// pair, and a sentence's brackets around an address are still released.
    ///
    /// MUTATION: make `unclosed_bracket_cut` return `candidate.len()`.
    #[test]
    fn an_opening_bracket_the_address_never_closes_ends_it() {
        for (text, expected) in [
            (
                "对比表:http://127.0.0.1:8765/sheets/a.html(Mac 外观加 ?face=mac),报告在 docs\\a.md。",
                "http://127.0.0.1:8765/sheets/a.html",
            ),
            (
                "对比表:http://example.test/b.html(Mac 外观)",
                "http://example.test/b.html",
            ),
            (
                "see http://example.test/b.html(Mac",
                "http://example.test/b.html",
            ),
            ("http://example.test/b(", "http://example.test/b"),
            ("http://example.test/b[", "http://example.test/b"),
            ("http://example.test/b.(note", "http://example.test/b"),
            ("http://example.test/a_(b)(c", "http://example.test/a_(b)"),
            ("http://example.test/a(b[c)d", "http://example.test/a"),
            (
                "https://en.wikipedia.org/wiki/Foo_(bar)",
                "https://en.wikipedia.org/wiki/Foo_(bar)",
            ),
            ("(http://example.test/b)", "http://example.test/b"),
            ("[http://example.test/b]", "http://example.test/b"),
            ("http://[::1]:8080/x", "http://[::1]:8080/x"),
        ] {
            assert_eq!(urls(text), [expected], "reading `{text}`");
        }
    }

    /// PIN (T-URL-BOUNDARY) — **the text a scheme owns ends where its address ends, and an address
    /// quoted inside a refused one is not offered on its own.**
    ///
    /// Two consequences of the rules above, pinned so the two scans keep saying one sentence
    /// (§7.1.5k ④). [`http_scheme_spans`] stops before the unclosed bracket exactly as
    /// [`detect_http_urls`] does, so the prose behind it belongs to nobody's scheme. And now that `=`
    /// and `/` open a scheme, a refused address (`intranet` is a single-label host) must still own
    /// its query string: the scan resumes after the refused token rather than inside it, or
    /// `http://example.test/x` would light as if it stood alone.
    ///
    /// MUTATION: in `detect_http_urls`, resume a refused candidate at `cursor += scheme_len`.
    #[test]
    fn a_schemes_text_ends_where_its_address_ends() {
        let text = "对比表:http://example.test/b.html(Mac 外观)";
        let spans = http_scheme_spans(text);
        assert_eq!(
            spans
                .iter()
                .map(|range| &text[range.byte_start..range.byte_end])
                .collect::<Vec<_>>(),
            ["http://example.test/b.html"]
        );
        assert!(urls("http://intranet/?next=http://example.test/x").is_empty());
        assert!(urls("http://intranet/http://example.test/x").is_empty());
        assert!(
            urls("http://intranet/a(http://example.test/x)").is_empty(),
            "a pair the refused address closes is still the refused address's"
        );
        assert_eq!(
            urls("http://intranet/a(http://example.test/x"),
            ["http://example.test/x"],
            "an address ends before a bracket it never closes, so what follows is its own"
        );
    }

    /// Every bare domain one line offers, as the printed text of each range.
    fn domains(text: &str) -> Vec<&str> {
        detect_bare_domains(text)
            .into_iter()
            .map(|range| &text[range.byte_start..range.byte_end])
            .collect()
    }

    /// §7.38 boundary table: the rows that a scheme-less host **is** recognized on. A host with a
    /// path is the most trustworthy; a pure `host` with a known TLD and at least two labels is the
    /// least, but still recognized.
    #[test]
    fn a_bare_domain_with_a_known_tld_is_recognized() {
        assert_eq!(
            domains("microsoft.com/software-download/windows10ISO"),
            ["microsoft.com/software-download/windows10ISO"]
        );
        assert_eq!(
            domains("github.com/oil-oil/beautify-github-readme"),
            ["github.com/oil-oil/beautify-github-readme"]
        );
        assert_eq!(domains("microsoft.com/x"), ["microsoft.com/x"]);
        assert_eq!(domains("github.com/a/b"), ["github.com/a/b"]);
        assert_eq!(domains("example.com"), ["example.com"]);
    }

    /// §7.38 boundary table: the rows a scheme-less host is **not** recognized on. None of these has
    /// a known TLD — the whole guard is the table, never "any dotted pair" — so a filename, a version
    /// number and a two-letter initialism all stay dark.
    #[test]
    fn an_ordinary_dotted_token_is_not_a_bare_domain() {
        for text in [
            "file.txt",
            "v2.0",
            "a.b",
            "main.rs",
            "README.md",
            "config.json",
        ] {
            assert!(
                domains(text).is_empty(),
                "`{text}` must not light up as a domain, got {:?}",
                domains(text)
            );
        }
    }

    /// §7.38: prose punctuation is released off a bare domain's tail exactly as it is off a URL's —
    /// a non-ASCII sentence stop ends the scan before it, and trailing ASCII sentence punctuation is
    /// stripped. CJK prose with no space before the host still opens one, as it opens a schemed URL
    /// since T-URL-BOUNDARY (2026-09-28).
    #[test]
    fn a_bare_domain_releases_its_prose_tail_and_opens_after_cjk() {
        assert_eq!(domains("见 microsoft.com。"), ["microsoft.com"]);
        assert_eq!(domains("见microsoft.com"), ["microsoft.com"]);
        assert_eq!(domains("见github.com/a/b"), ["github.com/a/b"]);
        assert_eq!(domains("见github.com/a/b(备注)"), ["github.com/a/b"]);
        assert_eq!(domains("see github.com/a/b(note"), ["github.com/a/b"]);
        assert_eq!(domains("see example.com, then go"), ["example.com"]);
        assert_eq!(domains("(github.com/a/b)"), ["github.com/a/b"]);
    }

    /// §7.38: a bare host wearing a port or a userinfo `@` is left to the schemed scan — `a:b` is as
    /// often a drive or a clock time as a host and a port. This is what keeps `localhost:5173` the
    /// URL scan's business and off this one.
    #[test]
    fn a_bare_host_with_a_port_or_userinfo_is_left_to_the_schemed_scan() {
        assert!(domains("localhost:5173").is_empty());
        assert!(domains("example.com:8080").is_empty());
        assert!(domains("user@example.com").is_empty());
    }

    /// RED (T-URL-BARE-COLON) — **a bare domain opens after any byte that cannot continue a host
    /// label, so a host glued to CJK prose, to a colon or to an `=` is a link.**
    ///
    /// The owner's line `对比表:github.com/a/b` drew nothing: the byte in front of the host was an
    /// ASCII `:`, and the leading boundary was a list — whitespace, quotes, opening brackets,
    /// non-ASCII — that did not name it, exactly the gap T-URL-BOUNDARY closed for schemes. The
    /// boundary is now the class: anything that is not an ASCII letter, digit, `-`, `.` or `_`.
    /// Those still refuse (`xgithub.com`, `my_github.com`, `v2-github.com`, `9github.com`), and
    /// three bytes outside the class stay refused on purpose: `@` (an e-mail's host) and the path
    /// separators `/` and `\` (a directory or file named like a host inside a path).
    ///
    /// MUTATION: restore `is_domain_leading_boundary` to
    /// `!byte.is_ascii() || byte.is_ascii_whitespace() || matches!(byte, b'"' | b'\'' | b'`' | b'(' | b'[' | b'{' | b'<')`.
    #[test]
    fn a_bare_domain_opens_after_any_byte_that_cannot_continue_a_label() {
        for (text, expected) in [
            ("对比表:github.com/a/b", Some("github.com/a/b")),
            ("见:example.com", Some("example.com")),
            ("对比表：github.com/a/b", Some("github.com/a/b")),
            ("url=example.com/x", Some("example.com/x")),
            ("a,example.com", Some("example.com")),
            (";example.com", Some("example.com")),
            ("（example.com）", Some("example.com")),
            ("见，example.com/x。", Some("example.com/x")),
            // Inside a longer word the `github.com` never lights on its own; the whole word may
            // still be a host of its own, or not a host at all (`_` is not a label byte).
            ("xgithub.com", Some("xgithub.com")),
            ("my_github.com", None),
            ("v2-github.com", Some("v2-github.com")),
            ("9github.com", Some("9github.com")),
            ("user@example.com", None),
            ("mailto:user@example.com", None),
            ("/etc/hosts.d", None),
            ("/srv/example.com/index.html", None),
            (r"sites\example.com", None),
        ] {
            assert_eq!(
                domains(text),
                expected.into_iter().collect::<Vec<_>>(),
                "reading `{text}`"
            );
        }
    }

    /// RED (T-URL-BARE-COLON) — **no bare domain begins inside an `http(s)://` token, even one
    /// whose address is refused.**
    ///
    /// A scheme owns its text (§7.1.5k ④). With `=`, `,` and `:` now opening a bare domain, the
    /// query of a refused single-label address — `http://intranet/?next=example.com` — would offer
    /// its `example.com` as a host of its own, a working link to somewhere the line never pointed
    /// at. A balanced bracket inside such an address already did before the class rule
    /// (`http://intranet/(example.com)`). An address the scheme scan accepts is untouched by this:
    /// the projection gives it the line first.
    ///
    /// MUTATION: drop the `http_scheme_spans` skip at the top of `detect_bare_domains`' loop.
    #[test]
    fn a_bare_domain_never_begins_inside_a_schemes_text() {
        for text in [
            "http://intranet/?next=example.com",
            "http://intranet/a,example.com",
            "https://intranet/x:example.com/y",
            "http://intranet/(example.com)",
            "https://example.com/?next=github.com",
        ] {
            assert!(
                domains(text).is_empty(),
                "`{text}` must offer no bare domain, got {:?}",
                domains(text)
            );
        }
        assert_eq!(
            domains("http://intranet/a then github.com/x"),
            ["github.com/x"],
            "the scheme's text ends where its address ends; what follows is its own"
        );
    }

    /// Misjudgment self-check (user requirement 2026-08-28): a line mixing filenames, a version
    /// number, an initialism and real domains lights **only** the domains.
    #[test]
    fn a_mixed_line_lights_only_the_domains() {
        let text =
            "edit main.rs and README.md v2.0 a.b config.json, see github.com/x and microsoft.com.";
        assert_eq!(domains(text), ["github.com/x", "microsoft.com"]);
    }

    #[test]
    fn trailing_spaces_with_a_painted_background_survive_freezing() {
        // Codex echoes the user's prompt on a background bar that extends past the text with
        // background-colored spaces. Those cells are visible content, not padding: trimming them
        // truncated the bar at the last glyph once the line froze into history.
        let mut store = TranscriptStore::new(NonZeroUsize::new(4).unwrap());
        let mut bar_space = CapturedCell::plain(" ");
        bar_space.style.background = TerminalColor::Rgb(41, 41, 41);
        let mut glyph = CapturedCell::plain("x");
        glyph.style.background = TerminalColor::Rgb(41, 41, 41);
        let result = store.capture(CapturedRow {
            cells: vec![
                glyph,
                bar_space.clone(),
                bar_space.clone(),
                CapturedCell::plain(" "),
            ],
            continues: false,
            shell_mark: None,
            captured_columns: 4,
        });
        let line = &result.finalized[0].line;
        assert_eq!(
            line.text, "x  ",
            "background-painted spaces stay; the default-background pad is trimmed"
        );
        let last = line.styles.last().unwrap();
        assert_eq!(last.byte_end, 3);
        assert_eq!(last.style.background, TerminalColor::Rgb(41, 41, 41));
    }
}
