//! The browser's own pages: new tab, history, about and the crash page.

use crate::{
    nav,
    store::{self, Store},
    update::VERSION,
    view,
};

const STYLE: &str = r#"
:root{color-scheme:light dark;--bg:#fff;--fg:#1f1f1f;--dim:#5f6368;--box:#f1f3f4;--hover:#e8eaed}
@media(prefers-color-scheme:dark){:root{--bg:#202124;--fg:#e8eaed;--dim:#9aa0a6;--box:#303134;--hover:#3c4043}}
*{box-sizing:border-box}
body{margin:0;background:var(--bg);color:var(--fg);font:14px "Segoe UI",sans-serif}
a{color:inherit;text-decoration:none}
img{width:24px;height:24px}
"#;

pub fn render(url: &str, store: &Store, blocked: u64) -> Option<String> {
    match url.strip_prefix(nav::INTERNAL)?.split(['?', '#']).next()? {
        "newtab" if store.private => Some(incognito()),
        "newtab" => Some(new_tab(store, blocked)),
        "history" => Some(history(store)),
        "about" => Some(about()),
        "crashed" => Some(crashed(url)),
        _ => None,
    }
}

fn new_tab(store: &Store, blocked: u64) -> String {
    let tiles: String = store
        .top_sites(8)
        .into_iter()
        .map(|visit| {
            let host = nav::host(&visit.url).unwrap_or_default();
            let name = host.strip_prefix("www.").unwrap_or(&host).to_string();
            format!(
                r#"<a class="tile" href="{}" title="{}"><span>{}</span><b dir="auto">{}</b></a>"#,
                escape(&visit.url),
                escape(&visit.title),
                icon(&visit.icon, &name),
                escape(&name),
            )
        })
        .collect();
    let stats = if blocked > 0 {
        format!("<p>{} ads and trackers blocked</p>", thousands(blocked))
    } else {
        String::new()
    };
    format!(
        r#"<!doctype html><meta charset="utf-8"><title>New Tab</title><style>{STYLE}
body{{min-height:100vh;display:flex;flex-direction:column;align-items:center;padding:16vh 24px 24px}}
h1{{font-size:44px;font-weight:600;letter-spacing:-1px;margin:0 0 28px}}h1 i{{font-style:normal;color:#f4511e}}
form{{width:min(584px,100%)}}
input{{width:100%;height:48px;border:1px solid transparent;border-radius:24px;padding:0 22px;font:16px "Segoe UI",sans-serif;background:var(--box);color:var(--fg);outline:0}}
input:focus{{border-color:#8ab4f8}}
nav{{display:grid;grid-template-columns:repeat(4,112px);margin-top:32px}}
.tile{{display:flex;flex-direction:column;align-items:center;gap:10px;padding:16px 8px;border-radius:8px}}
.tile:hover{{background:var(--box)}}
.tile span{{width:48px;height:48px;border-radius:50%;background:var(--box);display:grid;place-items:center;font-size:18px}}
.tile:hover span{{background:var(--hover)}}
.tile b{{font-weight:400;font-size:12px;max-width:96px;overflow:hidden;text-overflow:ellipsis;white-space:nowrap}}
p{{color:var(--dim);margin-top:auto;padding-top:32px}}
</style><h1>Rusty<i>chromix</i></h1>
<form action="https://www.google.com/search"><input name="q" dir="auto" placeholder="Search Google" aria-label="Search Google" autocomplete="off"></form>
<nav>{tiles}</nav>{stats}"#
    )
}

fn about() -> String {
    let engine = view::engine_version();
    format!(
        r#"<!doctype html><meta charset="utf-8"><title>About Rustychromix</title><style>{STYLE}
main{{max-width:680px;margin:0 auto;padding:48px 24px;line-height:1.6}}h1{{font-size:28px;font-weight:600;margin:0}}
h2{{font-size:15px;margin:28px 0 4px}}p{{margin:4px 0;color:var(--dim)}}a{{color:#e8622c;text-decoration:underline}}
</style><main><h1>Rustychromix</h1><p>Version {VERSION} · Engine: Microsoft Edge WebView2 {}</p>
<h2>Privacy</h2><p>History, bookmarks and settings stay on this computer. Rustychromix has no account and collects no usage data.
Pages are shown by Microsoft Edge WebView2, whose SmartScreen protection may send addresses to Microsoft to check them. Filter lists are downloaded from their publishers.</p>
<h2>Open source</h2><p>Ad blocking uses <a href="https://github.com/brave/adblock-rust">adblock-rust</a> by Brave (MPL-2.0; its source code is at that address).
Filters come from <a href="https://easylist.to">EasyList</a> and <a href="https://github.com/uBlockOrigin/uAssets">uBlock Origin</a>, scriptlets from <a href="https://github.com/ghostery/adblocker">Ghostery’s export</a>.
All licenses are in <b>THIRD-PARTY-LICENSES.txt</b> in the program folder.</p></main>"#,
        escape(&engine)
    )
}

fn crashed(url: &str) -> String {
    let page = nav::crashed_page(url).unwrap_or_else(nav::new_tab_url);
    format!(
        r#"<!doctype html><meta charset="utf-8"><title>Aw, Snap!</title><style>{STYLE}
main{{max-width:520px;margin:22vh auto 0;padding:0 24px;line-height:1.6}}h1{{font-size:26px;font-weight:500}}p{{color:var(--dim)}}
a{{display:inline-block;margin-top:12px;padding:8px 22px;border-radius:18px;background:#e8622c;color:#fff}}
</style><main><h1>Aw, Snap!</h1><p>This page stopped working twice in a row. Reloading may help, and so may closing other tabs if memory is low.</p>
<a href="{}">Reload</a></main>"#,
        escape(&page)
    )
}

fn incognito() -> String {
    String::from(
        r#"<!doctype html><meta charset="utf-8"><title>New Incognito Tab</title><style>
:root{color-scheme:dark}
body{margin:0;min-height:100vh;display:grid;place-content:center;box-sizing:border-box;padding:24px;background:#202124;color:#e8eaed;font:15px/1.6 "Segoe UI",sans-serif}
main{max-width:600px}h1{font-size:28px;font-weight:500}p,li{color:#9aa0a6}b{color:#e8eaed;font-weight:600}
div{display:grid;grid-template-columns:1fr 1fr;gap:24px}ul{padding-left:20px;margin:6px 0}
</style><main><h1>You’ve gone Incognito</h1>
<p>Other people who use this device won’t see your activity. Downloads and bookmarks are kept.</p>
<div><section><b>Not saved</b><ul><li>Browsing history</li><li>Cookies and site data</li><li>Information entered in forms</li></ul></section>
<section><b>Activity may still be visible to</b><ul><li>Websites you visit</li><li>Your employer or school</li><li>Your internet provider</li></ul></section></div></main>"#,
    )
}

fn history(store: &Store) -> String {
    let mut visits: Vec<_> = store.history.iter().collect();
    visits.sort_by_key(|visit| std::cmp::Reverse(visit.last));
    let now = store::now();
    let mut rows = String::new();
    let mut section = "";
    for visit in visits.into_iter().take(1000) {
        let name = match now.saturating_sub(visit.last) {
            0..3_600 => "Last hour",
            3_600..86_400 => "Last 24 hours",
            86_400..604_800 => "Last 7 days",
            _ => "Older",
        };
        if name != section {
            rows.push_str(&format!("<h2>{name}</h2>"));
            section = name;
        }
        let host = nav::host(&visit.url).unwrap_or_default();
        let title = if visit.title.is_empty() { &visit.url } else { &visit.title };
        rows.push_str(&format!(
            r#"<a class="row" href="{}" title="{0}">{}<b dir="auto">{}</b><i>{}</i></a>"#,
            escape(&visit.url),
            icon(&visit.icon, &host),
            escape(title),
            escape(&host),
        ));
    }
    if rows.is_empty() {
        rows.push_str("<h2>Your browsing history appears here</h2>");
    }
    format!(
        r#"<!doctype html><meta charset="utf-8"><title>History</title><style>{STYLE}
main{{max-width:860px;margin:0 auto;padding:32px 24px}}
h1{{font-size:24px;font-weight:500}}h2{{font-size:13px;font-weight:600;color:var(--dim);margin:24px 12px 8px}}
.row{{display:flex;align-items:center;gap:14px;padding:9px 12px;border-radius:8px}}.row:hover{{background:var(--box)}}
.row img,.row s{{width:16px;height:16px;flex:none;text-align:center;line-height:16px}}
.row b{{font-weight:400;overflow:hidden;text-overflow:ellipsis;white-space:nowrap}}
.row i{{font-style:normal;color:var(--dim);margin-inline-start:auto;flex:none}}
</style><main><h1>History</h1>{rows}</main>"#
    )
}

fn icon(url: &str, name: &str) -> String {
    if url.starts_with("https://") || url.starts_with("data:image/") {
        format!(r#"<img src="{}" alt="" loading="lazy">"#, escape(url))
    } else {
        let name = name.strip_prefix("www.").unwrap_or(name);
        let letter: String = name.chars().next().unwrap_or('?').to_uppercase().collect();
        format!(r#"<s style="text-decoration:none">{}</s>"#, escape(&letter))
    }
}

fn thousands(number: u64) -> String {
    let digits = number.to_string();
    let mut out = String::new();
    for (index, digit) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index).is_multiple_of(3) {
            out.push(',');
        }
        out.push(digit);
    }
    out
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;").replace('\'', "&#39;")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn page_titles_cannot_inject_markup() {
        assert_eq!(escape(r#"<script>"x"</script>"#), "&lt;script&gt;&quot;x&quot;&lt;/script&gt;");
        assert!(!icon(r#"https://a/"onerror="x"#, "a").contains(r#""onerror"#));
    }

    #[test]
    fn numbers_are_grouped() {
        assert_eq!(thousands(7), "7");
        assert_eq!(thousands(1234567), "1,234,567");
    }
}
