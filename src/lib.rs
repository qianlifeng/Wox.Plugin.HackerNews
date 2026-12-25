mod widget;

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::time::{SystemTime, UNIX_EPOCH};
use wox_plugin::{
    export_wox_plugin, Context, CopyParams, GetWidgetSnapshotsOption, GetWidgetSnapshotsResult,
    HttpFetchOption, InitParams, OpenUrlOption, PlainQuery, PluginResult, Query, QueryResponse,
    QueryResult, QueryResultAction, QueryResultRestore, QueryResultTail, ReadCacheOption,
    RestoreQueryResultRequest, RunWidgetActionOption, RunWidgetActionResult, WoxApi, WoxImage,
    WoxPlugin, WriteCacheOption,
};

const OPEN_ICON_SVG: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="var(--wox-theme-icon-color)" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M14 5h5v5M19 5l-9 9"/><path d="M13 7H6a2 2 0 0 0-2 2v9a2 2 0 0 0 2 2h9a2 2 0 0 0 2-2v-7"/></svg>"#;
const COMMENT_ICON_SVG: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="var(--wox-theme-icon-color)" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M5 4h14a2 2 0 0 1 2 2v10a2 2 0 0 1-2 2H9l-5 3v-3a2 2 0 0 1-1-2V6a2 2 0 0 1 2-2zM7.5 9h9M7.5 13h5"/></svg>"#;
const COPY_ICON_SVG: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="var(--wox-theme-icon-color)" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><rect x="8" y="8" width="13" height="13" rx="2"/><path d="M16 8V6a2 2 0 0 0-2-2H6a2 2 0 0 0-2 2v8a2 2 0 0 0 2 2h2"/><path d="M12 12h5m-2.5 0v5"/></svg>"#;
const LINK_ICON_SVG: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="var(--wox-theme-icon-color)" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M9 15l6-6M10 7l1.8-1.8a5 5 0 0 1 7 7L17 14M14 17l-1.8 1.8a5 5 0 0 1-7-7L7 10"/></svg>"#;
const COMMENT_LINK_ICON_SVG: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="var(--wox-theme-icon-color)" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M5 4h14a2 2 0 0 1 2 2v10a2 2 0 0 1-2 2H9l-5 3v-3a2 2 0 0 1-1-2V6a2 2 0 0 1 2-2zM10 9H9a2 2 0 0 0 0 4h1m4 0h1a2 2 0 0 0 0-4h-1m-4 2h4"/></svg>"#;
const TOPIC_ICON_SVG: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="var(--wox-theme-icon-color)" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><circle cx="11" cy="11" r="7"/><path d="m20 20-4-4"/></svg>"#;

const HN_HOME: &str = "https://news.ycombinator.com";
const RSS_BASE: &str = "https://hnrss.org";
const CACHE_TTL_SECONDS: i64 = 90;
const USER_AGENT: &str = "Wox.Plugin.HackerNews/2.0";

const TOPICS: [&str; 15] = [
    "frontpage",
    "newest",
    "ask",
    "show",
    "best",
    "active",
    "jobs",
    "launches",
    "polls",
    "pool",
    "classic",
    "invited",
    "bestcomments",
    "newcomments",
    "whoishiring",
];

/// A single Hacker News entry, shared by the RSS parser, Algolia parser, cache and restore data.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Story {
    title: String,
    link: String,
    comments: String,
    creator: String,
    pub_date: String,
    points: i64,
    comment_count: i64,
}

#[derive(Serialize, Deserialize)]
struct CachePayload {
    schema: i64,
    fetched_at: i64,
    items: Vec<Story>,
}

fn plugin_icon() -> WoxImage {
    WoxImage::relative_path("images/app.svg")
}

fn now_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

fn translate_or(ctx: &Context, api: &WoxApi, key: &str, fallback: &str) -> String {
    let v = api.get_translation(ctx, key);
    if v.is_empty() || v == key {
        fallback.to_string()
    } else {
        v
    }
}

// ---------------------------------------------------------------------------
// Date handling (no tz database: everything is UTC epoch seconds)
// ---------------------------------------------------------------------------

/// Days since 1970-01-01 for a proleptic Gregorian civil date.
fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe - 719468
}

fn month_from_name(name: &str) -> Option<i64> {
    let lower = name.to_ascii_lowercase();
    let months = [
        "jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec",
    ];
    let prefix = lower.get(0..3)?;
    months
        .iter()
        .position(|m| *m == prefix)
        .map(|i| i as i64 + 1)
}

/// Parses `HH:MM[:SS]` into seconds since midnight.
fn parse_hms(text: &str) -> Option<i64> {
    let mut parts = text.split(':');
    let h: i64 = parts.next()?.parse().ok()?;
    let m: i64 = parts.next()?.parse().ok()?;
    let s: i64 = match parts.next() {
        Some(v) => v.split('.').next()?.parse().ok()?,
        None => 0,
    };
    if h > 24 || m > 59 || s > 60 {
        return None;
    }
    Some(h * 3600 + m * 60 + s)
}

/// Zone offset in seconds east of UTC for RFC 2822 style zones.
fn parse_rfc_zone(zone: &str) -> i64 {
    let bytes = zone.as_bytes();
    if bytes.len() == 5 && (bytes[0] == b'+' || bytes[0] == b'-') {
        if let (Ok(h), Ok(m)) = (zone[1..3].parse::<i64>(), zone[3..5].parse::<i64>()) {
            let secs = h * 3600 + m * 60;
            return if bytes[0] == b'-' { -secs } else { secs };
        }
    }
    match zone.to_ascii_uppercase().as_str() {
        "EST" => -5 * 3600,
        "EDT" => -4 * 3600,
        "CST" => -6 * 3600,
        "CDT" => -5 * 3600,
        "MST" => -7 * 3600,
        "MDT" => -6 * 3600,
        "PST" => -8 * 3600,
        "PDT" => -7 * 3600,
        _ => 0,
    }
}

/// Parses an RFC 2822 date such as `Tue, 09 Dec 2026 13:41:37 +0000`.
fn parse_rfc2822(text: &str) -> Option<i64> {
    let body = match text.find(',') {
        Some(i) => &text[i + 1..],
        None => text,
    };
    let tokens: Vec<&str> = body.split_whitespace().collect();
    if tokens.len() < 4 {
        return None;
    }
    let day: i64 = tokens[0].parse().ok()?;
    let month = month_from_name(tokens[1])?;
    let mut year: i64 = tokens[2].parse().ok()?;
    if tokens[2].len() <= 2 {
        year += if year < 70 { 2000 } else { 1900 };
    }
    let secs = parse_hms(tokens[3])?;
    let offset = tokens.get(4).map(|z| parse_rfc_zone(z)).unwrap_or(0);
    if !(1..=31).contains(&day) {
        return None;
    }
    Some(days_from_civil(year, month, day) * 86400 + secs - offset)
}

/// Parses ISO 8601 such as `2026-12-09T13:41:37.000Z` or `...+08:00`.
fn parse_iso8601(text: &str) -> Option<i64> {
    let text = text.trim();
    if text.len() < 10 || !text.is_char_boundary(10) {
        return None;
    }
    let date = &text[..10];
    let mut dp = date.split('-');
    let y: i64 = dp.next()?.parse().ok()?;
    let m: i64 = dp.next()?.parse().ok()?;
    let d: i64 = dp.next()?.parse().ok()?;
    if !(1..=12).contains(&m) || !(1..=31).contains(&d) {
        return None;
    }
    let rest = &text[10..];
    let rest = rest
        .strip_prefix('T')
        .or_else(|| rest.strip_prefix(' '))
        .unwrap_or("");
    if rest.is_empty() {
        return Some(days_from_civil(y, m, d) * 86400);
    }
    let (time_part, offset) =
        if let Some(t) = rest.strip_suffix('Z').or_else(|| rest.strip_suffix('z')) {
            (t, 0)
        } else if let Some(idx) = rest.rfind(|c| c == '+' || c == '-') {
            let sign = if rest.as_bytes()[idx] == b'-' { -1 } else { 1 };
            let digits: String = rest[idx + 1..]
                .chars()
                .filter(|c| c.is_ascii_digit())
                .collect();
            if digits.len() < 2 {
                return None;
            }
            let h: i64 = digits[0..2].parse().ok()?;
            let mi: i64 = if digits.len() >= 4 {
                digits[2..4].parse().ok()?
            } else {
                0
            };
            (&rest[..idx], sign * (h * 3600 + mi * 60))
        } else {
            (rest, 0)
        };
    let secs = parse_hms(time_part)?;
    Some(days_from_civil(y, m, d) * 86400 + secs - offset)
}

/// Parses either RFC 2822 or ISO 8601 into UTC epoch seconds.
fn parse_pubdate(text: &str) -> Option<i64> {
    let text = text.trim();
    if text.is_empty() {
        return None;
    }
    let b = text.as_bytes();
    if b.len() >= 10 && b[4] == b'-' && b[7] == b'-' {
        parse_iso8601(text)
    } else {
        parse_rfc2822(text)
    }
}

/// Builds a relative time label such as `5 m ago`; `tr` returns localized `rel.*` words.
fn relative_text(diff_secs: i64, tr: &dyn Fn(&str) -> String) -> String {
    let future = diff_secs < 0;
    let seconds = diff_secs.abs();
    if seconds < 45 {
        return tr("rel.just_now");
    }
    let (amount, unit) = if seconds < 3600 {
        ((seconds / 60).max(1), "minutes")
    } else if seconds < 86400 {
        (seconds / 3600, "hours")
    } else {
        (seconds / 86400, "days")
    };
    let key = format!("rel.{}_{}", unit, if future { "later" } else { "ago" });
    format!("{} {}", amount, tr(&key))
}

// ---------------------------------------------------------------------------
// RSS / XML parsing
// ---------------------------------------------------------------------------

fn decode_entities(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        let tail = &rest[i..];
        match tail.find(';').filter(|&e| e <= 10) {
            Some(e) => {
                let ent = &tail[1..e];
                let decoded = match ent {
                    "amp" => Some('&'),
                    "lt" => Some('<'),
                    "gt" => Some('>'),
                    "quot" => Some('"'),
                    "apos" => Some('\''),
                    _ => ent
                        .strip_prefix("#x")
                        .or_else(|| ent.strip_prefix("#X"))
                        .and_then(|h| u32::from_str_radix(h, 16).ok())
                        .or_else(|| ent.strip_prefix('#').and_then(|d| d.parse().ok()))
                        .and_then(char::from_u32),
                };
                match decoded {
                    Some(c) => {
                        out.push(c);
                        rest = &tail[e + 1..];
                    }
                    None => {
                        out.push('&');
                        rest = &tail[1..];
                    }
                }
            }
            None => {
                out.push('&');
                rest = &tail[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

/// Converts element inner text into plain text: CDATA is kept verbatim, other text is entity-decoded.
fn element_text(inner: &str) -> String {
    let mut out = String::new();
    let mut rest = inner;
    while let Some(i) = rest.find("<![CDATA[") {
        out.push_str(&decode_entities(&rest[..i]));
        let after = &rest[i + 9..];
        match after.find("]]>") {
            Some(e) => {
                out.push_str(&after[..e]);
                rest = &after[e + 3..];
            }
            None => {
                out.push_str(after);
                rest = "";
            }
        }
    }
    out.push_str(&decode_entities(rest));
    out.trim().to_string()
}

/// Returns direct children of an item body as (local name, text), ignoring namespace prefixes.
fn item_children(body: &str) -> Vec<(String, String)> {
    let mut children = Vec::new();
    let mut pos = 0;
    while let Some(off) = body[pos..].find('<') {
        let start = pos + off;
        let tail = &body[start..];
        if tail.starts_with("<![CDATA[") {
            pos = tail
                .find("]]>")
                .map(|e| start + e + 3)
                .unwrap_or(body.len());
            continue;
        }
        if tail.starts_with("<!--") {
            pos = tail
                .find("-->")
                .map(|e| start + e + 3)
                .unwrap_or(body.len());
            continue;
        }
        if tail.starts_with("</") || tail.starts_with("<!") || tail.starts_with("<?") {
            pos = tail.find('>').map(|e| start + e + 1).unwrap_or(body.len());
            continue;
        }
        let Some(tag_end) = tail.find('>') else { break };
        let tag = &tail[1..tag_end];
        let name_end = tag
            .find(|c: char| c.is_whitespace() || c == '/')
            .unwrap_or(tag.len());
        let full_name = &tag[..name_end];
        if tag.ends_with('/') {
            pos = start + tag_end + 1;
            continue;
        }
        let content_start = start + tag_end + 1;
        let close = format!("</{}>", full_name);
        match body[content_start..].find(&close) {
            Some(ce) => {
                let local = full_name
                    .rsplit(':')
                    .next()
                    .unwrap_or(full_name)
                    .to_string();
                children.push((
                    local,
                    element_text(&body[content_start..content_start + ce]),
                ));
                pos = content_start + ce + close.len();
            }
            None => pos = content_start,
        }
    }
    children
}

fn child_text(children: &[(String, String)], name: &str) -> String {
    children
        .iter()
        .find(|(n, _)| n == name)
        .map(|(_, t)| t.clone())
        .unwrap_or_default()
}

/// Finds `label` (case-insensitive) followed by optional whitespace and digits, like `label:\s*(\d+)`.
fn find_count(text: &str, label: &str) -> i64 {
    let lower = text.to_ascii_lowercase();
    let mut from = 0;
    while let Some(i) = lower[from..].find(label) {
        let after = from + i + label.len();
        let digits: String = lower[after..]
            .trim_start()
            .chars()
            .take_while(|c| c.is_ascii_digit())
            .collect();
        if !digits.is_empty() {
            return digits.parse().unwrap_or(0);
        }
        from = after;
    }
    0
}

/// Parses RSS XML into stories, skipping items without a title.
fn parse_rss(xml: &str) -> Vec<Story> {
    let mut stories = Vec::new();
    let mut pos = 0;
    while let Some(off) = xml[pos..].find("<item") {
        let start = pos + off;
        let after_name = start + 5;
        let next = xml.as_bytes().get(after_name).copied().unwrap_or(b'>');
        if next != b'>' && !next.is_ascii_whitespace() {
            pos = after_name;
            continue;
        }
        let Some(open_end) = xml[start..].find('>') else {
            break;
        };
        let body_start = start + open_end + 1;
        let Some(end) = xml[body_start..].find("</item>") else {
            break;
        };
        let children = item_children(&xml[body_start..body_start + end]);
        pos = body_start + end + 7;

        let title = child_text(&children, "title");
        if title.is_empty() {
            continue;
        }
        let description = child_text(&children, "description");
        let link = child_text(&children, "link");
        let comments = child_text(&children, "comments");
        stories.push(Story {
            title,
            link: if link.is_empty() {
                comments.clone()
            } else {
                link.clone()
            },
            comments: if comments.is_empty() { link } else { comments },
            creator: child_text(&children, "creator"),
            pub_date: child_text(&children, "pubDate"),
            points: find_count(&description, "points:"),
            comment_count: find_count(&description, "comments:"),
        });
    }
    stories
}

// ---------------------------------------------------------------------------
// Algolia fallback
// ---------------------------------------------------------------------------

/// Maps a topic to an Algolia endpoint plus query parameters; None when unsupported.
fn algolia_endpoint(topic: &str) -> Option<(&'static str, Vec<(&'static str, &'static str)>)> {
    Some(match topic {
        "frontpage" => ("search", vec![("tags", "front_page")]),
        "newest" => ("search_by_date", vec![("tags", "story")]),
        "ask" => ("search", vec![("tags", "ask_hn")]),
        "show" => ("search", vec![("tags", "show_hn")]),
        "best" => ("search", vec![("tags", "story")]),
        "jobs" => ("search", vec![("tags", "job")]),
        "polls" => ("search", vec![("tags", "poll")]),
        "bestcomments" => ("search", vec![("tags", "comment")]),
        "newcomments" => ("search_by_date", vec![("tags", "comment")]),
        "whoishiring" => (
            "search_by_date",
            vec![("tags", "story"), ("query", "who is hiring")],
        ),
        _ => return None,
    })
}

fn url_encode(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for byte in input.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(byte as char)
            }
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

fn json_str(hit: &serde_json::Value, key: &str) -> String {
    hit.get(key)
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string()
}

fn json_int(hit: &serde_json::Value, key: &str) -> i64 {
    hit.get(key).and_then(|v| v.as_i64()).unwrap_or(0)
}

/// Converts an Algolia search payload into stories.
fn parse_algolia(body: &str) -> Result<Vec<Story>, String> {
    let payload: serde_json::Value = serde_json::from_str(body).map_err(|e| e.to_string())?;
    let mut stories = Vec::new();
    let Some(hits) = payload.get("hits").and_then(|h| h.as_array()) else {
        return Ok(stories);
    };
    for hit in hits.iter().filter(|h| h.is_object()) {
        let object_id = json_str(hit, "objectID");
        let mut title = json_str(hit, "title");
        if title.is_empty() {
            title = json_str(hit, "story_title");
        }
        if title.is_empty() {
            title = json_str(hit, "comment_text").chars().take(120).collect();
        }
        if title.is_empty() {
            continue;
        }
        let comments = if object_id.is_empty() {
            String::new()
        } else {
            format!("{HN_HOME}/item?id={object_id}")
        };
        let url = json_str(hit, "url");
        stories.push(Story {
            title,
            link: if url.is_empty() {
                comments.clone()
            } else {
                url
            },
            comments,
            creator: json_str(hit, "author"),
            pub_date: json_str(hit, "created_at"),
            points: json_int(hit, "points"),
            comment_count: json_int(hit, "num_comments"),
        });
    }
    Ok(stories)
}

// ---------------------------------------------------------------------------
// Fetching and caching
// ---------------------------------------------------------------------------

fn cache_key(topic: &str, count: i64) -> String {
    format!("feed-{topic}-{count}")
}

/// Returns fresh cached stories, or None when missing, stale or invalid.
fn read_feed_cache(ctx: &Context, api: &WoxApi, topic: &str, count: i64) -> Option<Vec<Story>> {
    let res = api.read_cache(ctx, ReadCacheOption::new(cache_key(topic, count)));
    if !res.success || !res.found {
        return None;
    }
    let payload: CachePayload = serde_json::from_str(&res.data).ok()?;
    if payload.schema != 1 || now_secs() - payload.fetched_at > CACHE_TTL_SECONDS {
        return None;
    }
    Some(payload.items)
}

fn write_feed_cache(ctx: &Context, api: &WoxApi, topic: &str, count: i64, items: &[Story]) {
    let payload = CachePayload {
        schema: 1,
        fetched_at: now_secs(),
        items: items.to_vec(),
    };
    if let Ok(data) = serde_json::to_string(&payload) {
        api.write_cache(ctx, WriteCacheOption::new(cache_key(topic, count), data));
    }
}

/// GETs a URL, retrying once on network failures and 5xx responses.
fn http_get(ctx: &Context, api: &WoxApi, url: &str) -> Result<String, String> {
    let mut last_error = String::new();
    for _ in 0..2 {
        let res = api.http_fetch(
            ctx,
            HttpFetchOption::new(url)
                .header("User-Agent", USER_AGENT)
                .timeout_ms(8_000),
        );
        if !res.success {
            last_error = if res.err_msg.is_empty() {
                "Network error".to_string()
            } else {
                res.err_msg
            };
            continue;
        }
        if (200..300).contains(&res.status_code) {
            return Ok(res.body);
        }
        last_error = format!("HTTP {}", res.status_code);
        if res.status_code < 500 {
            break;
        }
    }
    Err(last_error)
}

fn fetch_rss(ctx: &Context, api: &WoxApi, topic: &str, count: i64) -> Result<Vec<Story>, String> {
    let body = http_get(
        ctx,
        api,
        &format!("{RSS_BASE}/{}?count={count}", url_encode(topic)),
    )?;
    Ok(parse_rss(&body))
}

fn fetch_algolia(
    ctx: &Context,
    api: &WoxApi,
    topic: &str,
    count: i64,
) -> Result<Vec<Story>, String> {
    let Some((method, params)) = algolia_endpoint(topic) else {
        return Ok(Vec::new());
    };
    let mut url = format!("https://hn.algolia.com/api/v1/{method}?hitsPerPage={count}");
    for (k, v) in params {
        url.push_str(&format!("&{k}={}", url_encode(v)));
    }
    parse_algolia(&http_get(ctx, api, &url)?)
}

/// Loads stories from cache, then RSS, then Algolia; Err carries the first failure message.
fn fetch_feed(ctx: &Context, api: &WoxApi, topic: &str, count: i64) -> Result<Vec<Story>, String> {
    fetch_feed_with_force(ctx, api, topic, count, false)
}

fn fetch_feed_with_force(
    ctx: &Context,
    api: &WoxApi,
    topic: &str,
    count: i64,
    force_refresh: bool,
) -> Result<Vec<Story>, String> {
    if !force_refresh {
        if let Some(cached) = read_feed_cache(ctx, api, topic, count) {
            return Ok(cached);
        }
    }
    let mut errors: Vec<String> = Vec::new();
    for loader in [fetch_rss, fetch_algolia] {
        match loader(ctx, api, topic, count) {
            Ok(items) if !items.is_empty() => {
                write_feed_cache(ctx, api, topic, count, &items);
                return Ok(items);
            }
            Ok(_) => errors.push("empty feed".to_string()),
            Err(e) => errors.push(e),
        }
    }
    Err(errors
        .into_iter()
        .next()
        .unwrap_or_else(|| "empty feed".to_string()))
}

// ---------------------------------------------------------------------------
// Query handling and scoring
// ---------------------------------------------------------------------------

fn is_alnum_byte(b: u8) -> bool {
    b.is_ascii_lowercase() || b.is_ascii_digit()
}

/// True when `token` occurs in `haystack` not adjacent to [a-z0-9] characters.
fn contains_token(haystack: &str, token: &str) -> bool {
    if token.is_empty() {
        return false;
    }
    let bytes = haystack.as_bytes();
    let mut from = 0;
    while let Some(i) = haystack[from..].find(token) {
        let start = from + i;
        let end = start + token.len();
        let before_ok = start == 0 || !is_alnum_byte(bytes[start - 1]);
        let after_ok = end >= bytes.len() || !is_alnum_byte(bytes[end]);
        if before_ok && after_ok {
            return true;
        }
        // Advance by one char to keep slicing on a UTF-8 boundary.
        from = start
            + haystack[start..]
                .chars()
                .next()
                .map(|c| c.len_utf8())
                .unwrap_or(1);
    }
    false
}

/// Scores how well `needle` (already lowercased) matches the title plus extra text.
fn match_score(needle: &str, title: &str, extra: &str) -> i64 {
    if needle.is_empty() {
        return 0;
    }
    let haystack = format!("{title} {extra}").to_lowercase();
    if haystack == needle {
        return 80;
    }
    if haystack.starts_with(needle) {
        return 50;
    }
    if contains_token(&haystack, needle) {
        return 40;
    }
    if needle.chars().count() >= 3 && haystack.contains(needle) {
        return 30;
    }
    let tokens: Vec<&str> = needle.split_whitespace().collect();
    if !tokens.is_empty() && tokens.iter().all(|t| contains_token(&haystack, t)) {
        return 20;
    }
    0
}

/// Resolves (topic, keyword, show_topics) from the parsed command and search text.
fn normalize_query(command: &str, search: &str, default_topic: &str) -> (String, String, bool) {
    let mut command = command.trim().to_lowercase();
    let mut search = search.trim().to_string();
    if command.is_empty() && !search.is_empty() {
        let mut parts = search.splitn(2, char::is_whitespace);
        command = parts.next().unwrap_or("").to_lowercase();
        search = parts.next().unwrap_or("").trim_start().to_string();
    }
    if command == "topics" || command == "topic" {
        return (String::new(), search, true);
    }
    if TOPICS.contains(&command.as_str()) {
        return (command, search, false);
    }
    if !command.is_empty() {
        return (
            default_topic.to_string(),
            format!("{command} {search}").trim().to_string(),
            false,
        );
    }
    (default_topic.to_string(), search, false)
}

fn resolve_default_topic(raw: &str) -> String {
    let topic = raw.trim().to_lowercase();
    if TOPICS.contains(&topic.as_str()) {
        topic
    } else {
        "frontpage".to_string()
    }
}

fn resolve_story_count(raw: &str) -> i64 {
    raw.trim()
        .parse::<i64>()
        .map(|n| n.clamp(1, 60))
        .unwrap_or(30)
}

/// Web page that corresponds to a topic on news.ycombinator.com.
fn topic_page(topic: &str) -> String {
    match topic {
        "frontpage" | "classic" | "invited" | "pool" => HN_HOME.to_string(),
        "whoishiring" => format!("{HN_HOME}/submitted?id=whoishiring"),
        _ => format!("{HN_HOME}/{topic}"),
    }
}

// ---------------------------------------------------------------------------
// Result builders
// ---------------------------------------------------------------------------

fn open_url_action(
    api: &WoxApi,
    ctx: &Context,
    name: &str,
    url: &str,
    icon: &str,
    default: bool,
) -> QueryResultAction {
    let url = url.to_string();
    api.action(ctx, name, move |c, a, _| {
        a.open_url(c, OpenUrlOption::new(&url));
    })
    .with_icon(WoxImage::svg(icon))
    .with_default(default)
}

fn copy_action(api: &WoxApi, ctx: &Context, name: &str, text: &str) -> QueryResultAction {
    let text = text.to_string();
    api.action(ctx, name, move |c, a, _| {
        a.copy(c, CopyParams::text(&text));
    })
    .with_icon(WoxImage::svg(match name {
        "i18n:action.copy_url" => LINK_ICON_SVG,
        "i18n:action.copy_comments" => COMMENT_LINK_ICON_SVG,
        _ => COPY_ICON_SVG,
    }))
}

fn change_query_action(api: &WoxApi, ctx: &Context, query: String) -> QueryResultAction {
    api.action(ctx, "i18n:action.switch", move |c, a, _| {
        a.change_query(c, PlainQuery::input(query.clone()));
    })
    .with_icon(WoxImage::svg(TOPIC_ICON_SVG))
    .with_default(true)
    .with_prevent_hide(true)
}

fn warn_result(title: &str, subtitle: impl Into<String>, score: i64) -> QueryResult {
    QueryResult::new(title)
        .with_subtitle(subtitle)
        .with_icon(WoxImage::emoji("⚠️"))
        .with_score(score)
}

fn topic_results(api: &WoxApi, ctx: &Context, trigger: &str, needle: &str) -> Vec<QueryResult> {
    let query = needle.to_lowercase();
    let results: Vec<QueryResult> = TOPICS
        .iter()
        .enumerate()
        .filter(|(_, t)| query.is_empty() || t.contains(query.as_str()))
        .map(|(index, topic)| {
            QueryResult::new(*topic)
                .with_subtitle(format!("i18n:topic.{topic}"))
                .with_icon(plugin_icon())
                .with_score(200 - index as i64)
                .with_actions(vec![
                    change_query_action(api, ctx, format!("{trigger} {topic} ")),
                    open_url_action(
                        api,
                        ctx,
                        "i18n:action.open_hn",
                        &topic_page(topic),
                        OPEN_ICON_SVG,
                        false,
                    ),
                ])
        })
        .collect();
    if results.is_empty() {
        return vec![warn_result("i18n:error.none", needle, 10)];
    }
    results
}

fn topic_header(
    api: &WoxApi,
    ctx: &Context,
    trigger: &str,
    topic: &str,
    total: usize,
) -> QueryResult {
    QueryResult::new(format!("i18n:topic.{topic}"))
        .with_subtitle("i18n:hint.switch")
        .with_icon(plugin_icon())
        .with_score(400)
        .with_tails(vec![QueryResultTail::text(total.to_string())])
        .with_actions(vec![
            change_query_action(api, ctx, format!("{trigger} topics ")),
            open_url_action(
                api,
                ctx,
                "i18n:action.open_hn",
                &topic_page(topic),
                OPEN_ICON_SVG,
                false,
            ),
        ])
}

/// Serializes a story into the string map stored in QueryResultRestore.
fn story_to_restore_data(story: &Story) -> HashMap<String, String> {
    HashMap::from([
        ("title".to_string(), story.title.clone()),
        ("link".to_string(), story.link.clone()),
        ("comments".to_string(), story.comments.clone()),
        ("creator".to_string(), story.creator.clone()),
        ("pub_date".to_string(), story.pub_date.clone()),
        ("points".to_string(), story.points.to_string()),
        ("comment_count".to_string(), story.comment_count.to_string()),
    ])
}

fn story_from_restore_data(data: &HashMap<String, String>) -> Story {
    let get = |k: &str| data.get(k).cloned().unwrap_or_default();
    Story {
        title: get("title"),
        link: get("link"),
        comments: get("comments"),
        creator: get("creator"),
        pub_date: get("pub_date"),
        points: get("points").parse().unwrap_or(0),
        comment_count: get("comment_count").parse().unwrap_or(0),
    }
}

/// Builds the subtitle `by <creator> · N comments`.
fn story_subtitle(creator: &str, comment_count: i64, by: &str, comments: &str) -> String {
    let mut parts = Vec::new();
    if !creator.is_empty() {
        parts.push(format!("{by} {creator}"));
    }
    parts.push(format!("{comment_count} {comments}"));
    parts.join(" · ")
}

/// Builds the result for one story; `score` is computed by the caller.
fn build_story_result(api: &WoxApi, ctx: &Context, story: &Story, score: i64) -> QueryResult {
    let title = if story.title.is_empty() {
        "Untitled"
    } else {
        story.title.as_str()
    };
    let article_url = if story.link.is_empty() {
        story.comments.as_str()
    } else {
        story.link.as_str()
    };
    let comments_url = if story.comments.is_empty() {
        story.link.as_str()
    } else {
        story.comments.as_str()
    };

    let subtitle = story_subtitle(
        &story.creator,
        story.comment_count,
        &translate_or(ctx, api, "label.by", "by"),
        &translate_or(ctx, api, "label.comments", "comments"),
    );

    let mut tails = vec![QueryResultTail::text(story.points.to_string())];
    if let Some(ts) = parse_pubdate(&story.pub_date) {
        let fallback = |key: &str| {
            let en = match key {
                "rel.just_now" => "just now",
                "rel.minutes_ago" => "m ago",
                "rel.hours_ago" => "h ago",
                "rel.days_ago" => "d ago",
                "rel.minutes_later" => "m later",
                "rel.hours_later" => "h later",
                "rel.days_later" => "d later",
                _ => key,
            };
            translate_or(ctx, api, key, en)
        };
        tails.push(QueryResultTail::text(relative_text(
            now_secs() - ts,
            &fallback,
        )));
    }

    let mut actions = Vec::new();
    if !article_url.is_empty() {
        actions.push(open_url_action(
            api,
            ctx,
            "i18n:action.open",
            article_url,
            OPEN_ICON_SVG,
            true,
        ));
    }
    if !comments_url.is_empty() {
        actions.push(open_url_action(
            api,
            ctx,
            "i18n:action.comments",
            comments_url,
            COMMENT_ICON_SVG,
            actions.is_empty(),
        ));
    }
    actions.push(copy_action(api, ctx, "i18n:action.copy_title", title));
    actions.push(copy_action(api, ctx, "i18n:action.copy_url", article_url));
    if !comments_url.is_empty() {
        actions.push(copy_action(
            api,
            ctx,
            "i18n:action.copy_comments",
            comments_url,
        ));
    }

    let mut result = QueryResult::new(title)
        .with_subtitle(subtitle)
        .with_icon(plugin_icon())
        .with_score(score)
        .with_tails(tails)
        .with_actions(actions)
        .with_restore(QueryResultRestore::new().with_data(story_to_restore_data(story)));
    let identity = if !comments_url.is_empty() {
        comments_url
    } else {
        article_url
    };
    if !identity.is_empty() {
        result = result.with_identity_key(format!("hackernews:{identity}"));
    }
    result
}

fn story_results(
    api: &WoxApi,
    ctx: &Context,
    trigger: &str,
    topic: &str,
    keyword: &str,
    count: i64,
) -> Vec<QueryResult> {
    let items = match fetch_feed(ctx, api, topic, count) {
        Ok(items) => items,
        Err(err) => {
            return vec![warn_result("i18n:error.fetch", err, 100).with_actions(vec![
                open_url_action(
                    api,
                    ctx,
                    "i18n:action.open_hn",
                    HN_HOME,
                    OPEN_ICON_SVG,
                    true,
                ),
            ])];
        }
    };

    let needle = keyword.to_lowercase();
    let searching = !needle.is_empty();
    let mut results = Vec::new();
    if !searching {
        results.push(topic_header(api, ctx, trigger, topic, items.len()));
    }
    let mut matched = 0;
    for (rank, story) in items.iter().enumerate() {
        let boost = match_score(&needle, &story.title, &story.creator);
        if searching && boost <= 0 {
            continue;
        }
        matched += 1;
        let score = if searching {
            200 + boost + story.points / 10
        } else {
            300 - rank as i64
        };
        results.push(build_story_result(api, ctx, story, score));
    }

    if searching && matched == 0 {
        return vec![
            warn_result("i18n:error.none", keyword, 10).with_actions(vec![change_query_action(
                api,
                ctx,
                format!("{trigger} {topic} "),
            )]),
        ];
    }
    if items.is_empty() {
        results.push(warn_result(
            "i18n:error.empty",
            format!("i18n:topic.{topic}"),
            10,
        ));
    }
    results
}

#[derive(Default)]
pub struct HackerNewsPlugin;

impl WoxPlugin for HackerNewsPlugin {
    fn init(&mut self, _ctx: &Context, _api: &WoxApi, _params: InitParams) -> PluginResult<()> {
        Ok(())
    }

    fn query(&mut self, ctx: &Context, api: &WoxApi, query: Query) -> PluginResult<QueryResponse> {
        let default_topic = resolve_default_topic(&api.get_setting(ctx, "default_topic"));
        let count = resolve_story_count(&api.get_setting(ctx, "story_count"));
        let (topic, keyword, show_topics) =
            normalize_query(&query.command, &query.search, &default_topic);
        let trigger = if query.trigger_keyword.is_empty() {
            "hn"
        } else {
            query.trigger_keyword.as_str()
        };

        let results = if show_topics {
            let needle = if keyword.is_empty() {
                topic.as_str()
            } else {
                keyword.as_str()
            };
            topic_results(api, ctx, trigger, needle)
        } else {
            story_results(api, ctx, trigger, &topic, &keyword, count)
        };
        Ok(QueryResponse::from_results(results))
    }

    fn restore_query_result(
        &mut self,
        ctx: &Context,
        api: &WoxApi,
        request: RestoreQueryResultRequest,
    ) -> PluginResult<Option<QueryResult>> {
        let story = story_from_restore_data(&request.data);
        if story.title.is_empty() {
            return Ok(None);
        }
        // Restored rows keep the saved rank-independent score; Wox orders them by its own history.
        let result = build_story_result(api, ctx, &story, 100);
        // Reuse the original identity key when Wox provides one.
        Ok(Some(if request.identity_key.is_empty() {
            result
        } else {
            result.with_identity_key(request.identity_key)
        }))
    }

    fn get_widget_snapshots(
        &mut self,
        ctx: &Context,
        api: &WoxApi,
        option: GetWidgetSnapshotsOption,
    ) -> PluginResult<GetWidgetSnapshotsResult> {
        widget::snapshots(ctx, api, option)
    }

    fn run_widget_action(
        &mut self,
        ctx: &Context,
        api: &WoxApi,
        option: RunWidgetActionOption,
    ) -> PluginResult<RunWidgetActionResult> {
        widget::widget_action(ctx, api, option)
    }
}

export_wox_plugin!(HackerNewsPlugin);

#[cfg(test)]
mod tests {
    use super::*;

    fn tr(key: &str) -> String {
        match key {
            "rel.just_now" => "just now",
            "rel.minutes_ago" => "m ago",
            "rel.hours_ago" => "h ago",
            "rel.days_ago" => "d ago",
            "rel.minutes_later" => "m later",
            "rel.hours_later" => "h later",
            "rel.days_later" => "d later",
            _ => key,
        }
        .to_string()
    }

    #[test]
    fn parses_rfc2822_and_iso_dates() {
        assert_eq!(parse_pubdate("Thu, 01 Jan 1970 00:00:10 +0000"), Some(10));
        assert_eq!(
            parse_pubdate("Tue, 09 Dec 2025 13:41:37 GMT"),
            Some(1765287697)
        );
        assert_eq!(
            parse_pubdate("Tue, 09 Dec 2025 21:41:37 +0800"),
            Some(1765287697)
        );
        assert_eq!(parse_pubdate("2025-12-09T13:41:37.000Z"), Some(1765287697));
        assert_eq!(parse_pubdate("2025-12-09T21:41:37+08:00"), Some(1765287697));
        assert_eq!(parse_pubdate("garbage"), None);
        assert_eq!(parse_pubdate(""), None);
    }

    #[test]
    fn formats_relative_time() {
        assert_eq!(relative_text(10, &tr), "just now");
        assert_eq!(relative_text(-10, &tr), "just now");
        assert_eq!(relative_text(300, &tr), "5 m ago");
        assert_eq!(relative_text(7200, &tr), "2 h ago");
        assert_eq!(relative_text(86400 * 3, &tr), "3 d ago");
        assert_eq!(relative_text(-7200, &tr), "2 h later");
    }

    #[test]
    fn parses_rss_items() {
        let xml = r#"<?xml version="1.0"?><rss xmlns:dc="http://purl.org/dc/elements/1.1/"><channel><title>HN</title>
<item><title><![CDATA[Show HN: A & B]]></title><link>https://example.com/a</link>
<comments>https://news.ycombinator.com/item?id=1</comments><dc:creator>alice</dc:creator>
<pubDate>Tue, 09 Dec 2025 13:41:37 +0000</pubDate>
<description><![CDATA[<p>Article URL: x</p><p>Points: 123</p><p># Comments: 45</p>]]></description></item>
<item><title>Only &amp; title</title><link></link><comments>https://news.ycombinator.com/item?id=2</comments></item>
<item><title></title></item></channel></rss>"#;
        let items = parse_rss(xml);
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].title, "Show HN: A & B");
        assert_eq!(items[0].creator, "alice");
        assert_eq!(items[0].points, 123);
        assert_eq!(items[0].comment_count, 45);
        assert_eq!(items[1].title, "Only & title");
        assert_eq!(items[1].link, "https://news.ycombinator.com/item?id=2");
        assert_eq!(items[1].points, 0);
    }

    #[test]
    fn parses_algolia_hits() {
        let body = r#"{"hits":[{"objectID":"42","title":"T","url":"https://x.io","author":"bob","points":7,"num_comments":3,"created_at":"2025-12-09T13:41:37.000Z"},
{"objectID":"43","title":null,"comment_text":"hello comment"},{"objectID":"44"}]}"#;
        let items = parse_algolia(body).unwrap();
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].comments, "https://news.ycombinator.com/item?id=42");
        assert_eq!(items[0].link, "https://x.io");
        assert_eq!(items[0].points, 7);
        assert_eq!(items[1].title, "hello comment");
        assert_eq!(items[1].link, items[1].comments);
        assert!(parse_algolia("not json").is_err());
    }

    #[test]
    fn scores_matches() {
        assert_eq!(match_score("", "x", ""), 0);
        assert_eq!(match_score("rust", "Rust lang", "bob"), 50);
        assert_eq!(match_score("lang", "Rust lang", "bob"), 40);
        assert_eq!(match_score("rus", "My rustacean", ""), 30);
        assert_eq!(match_score("go rust", "rust and go", ""), 20);
        assert_eq!(match_score("zzz", "Rust lang", ""), 0);
        assert_eq!(match_score("bob", "Rust", "bob"), 40);
    }

    #[test]
    fn normalizes_queries() {
        assert_eq!(
            normalize_query("", "", "best"),
            ("best".into(), "".into(), false)
        );
        assert_eq!(
            normalize_query("ask", "rust", "best"),
            ("ask".into(), "rust".into(), false)
        );
        assert_eq!(
            normalize_query("", "show rust lang", "best"),
            ("show".into(), "rust lang".into(), false)
        );
        assert_eq!(
            normalize_query("", "topics ne", "best"),
            ("".into(), "ne".into(), true)
        );
        assert_eq!(
            normalize_query("", "rust lang", "best"),
            ("best".into(), "rust lang".into(), false)
        );
        assert_eq!(normalize_query("topics", "", "best").2, true);
    }

    #[test]
    fn resolves_settings() {
        assert_eq!(resolve_default_topic(" Ask "), "ask");
        assert_eq!(resolve_default_topic("nope"), "frontpage");
        assert_eq!(resolve_story_count("100"), 60);
        assert_eq!(resolve_story_count("0"), 1);
        assert_eq!(resolve_story_count("abc"), 30);
        assert_eq!(
            topic_page("whoishiring"),
            "https://news.ycombinator.com/submitted?id=whoishiring"
        );
        assert_eq!(topic_page("ask"), "https://news.ycombinator.com/ask");
        assert_eq!(topic_page("pool"), "https://news.ycombinator.com");
    }

    #[test]
    fn restore_data_round_trips() {
        let story = Story {
            title: "T".into(),
            link: "https://a".into(),
            comments: "https://c".into(),
            creator: "me".into(),
            pub_date: "2025-12-09T13:41:37Z".into(),
            points: 9,
            comment_count: 2,
        };
        assert_eq!(
            story_from_restore_data(&story_to_restore_data(&story)),
            story
        );
        assert_eq!(
            story_subtitle("me", 2, "by", "comments"),
            "by me · 2 comments"
        );
        assert_eq!(story_subtitle("", 0, "by", "comments"), "0 comments");
    }
}
