//! Building blocks of the dashboard: bilingual text, form fields and integration tiles.

use super::icons;
use crate::oauth::escape_html_attr;

/// English and Indonesian copy. Trusted constants, never user input.
pub(crate) type Copy2 = (&'static str, &'static str);

pub(crate) fn text(tag: &str, attrs: &str, (en, id): Copy2) -> String {
    format!(r#"<{tag} {attrs} data-i18n-en="{en}" data-i18n-id="{id}">{en}</{tag}>"#)
}

/// A visible setting.
pub(crate) fn field(
    id: &str,
    name: &str,
    kind: &str,
    label: Copy2,
    value: &str,
    placeholder: &str,
) -> String {
    format!(
        r#"<div class="field">{}<input id="{id}" name="{name}" class="input" type="{kind}" autocomplete="off" data-lpignore="true" data-1p-ignore="true" value="{}" placeholder="{placeholder}" /></div>"#,
        text("label", &format!(r#"for="{id}""#), label),
        escape_html_attr(value),
    )
}

/// A secret: the saved value is only hinted at by its mask, and an empty field keeps it.
pub(crate) fn secret(
    id: &str,
    name: &str,
    label: Copy2,
    masked: &str,
    placeholder: &str,
) -> String {
    let (hint, shown, required) = if masked.is_empty() {
        (String::new(), placeholder.to_string(), " required")
    } else {
        let keep = (
            "Saved. Leave blank to keep it.",
            "Tersimpan. Kosongkan jika tidak diubah.",
        );
        (text("small", "", keep), escape_html_attr(masked), "")
    };
    format!(
        r#"<div class="field">{}<input id="{id}" name="{name}" class="input" type="password" autocomplete="new-password" data-lpignore="true" data-1p-ignore="true" placeholder="{shown}"{required} />{hint}</div>"#,
        text("label", &format!(r#"for="{id}""#), label),
    )
}

/// One form. Save comes first, so Enter never disconnects anything.
pub(crate) fn form(
    action: &str,
    fields: &str,
    test: Option<&str>,
    disconnect: Option<&str>,
) -> String {
    let mut buttons = text(
        "button",
        r#"type="submit" class="btn btn-primary""#,
        ("Save", "Simpan"),
    );
    if let Some(url) = test {
        buttons.push_str(&text(
            "button",
            &format!(r#"type="submit" class="btn" formaction="{url}" formnovalidate"#),
            ("Test connection", "Tes koneksi"),
        ));
    }
    if let Some(url) = disconnect {
        buttons.push_str(&text(
            "button",
            &format!(
                r#"type="submit" class="btn btn-text" formaction="{url}" formnovalidate data-confirm-en="Disconnect this integration? Its saved key will be deleted." data-confirm-id="Putuskan integrasi ini? Key yang tersimpan akan dihapus.""#
            ),
            ("Disconnect", "Putuskan"),
        ));
    }
    format!(
        r#"<form class="fields" method="POST" action="{action}" autocomplete="off">{fields}<div class="actions">{buttons}</div></form>"#
    )
}

/// Offers the one-click connection, with the manual form folded away.
pub(crate) fn connect_first(service: &str, label: Copy2, note: Copy2, manual: &str) -> String {
    format!(
        r#"<div class="connect">{}{}</div><details class="fold">{}{manual}</details>"#,
        text(
            "a",
            &format!(r#"class="btn btn-primary wide" href="/dashboard/connect/{service}""#),
            label
        ),
        text("p", "", note),
        text("summary", "", ("Enter a key yourself", "Isi key sendiri")),
    )
}

/// Opens the page of the service where its key is made.
pub(crate) fn get_key(url: &str, label: Copy2) -> String {
    text(
        "a",
        &format!(r#"class="btn get-key" href="{url}" target="_blank" rel="noopener noreferrer""#),
        label,
    )
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Status {
    Off,
    On,
    /// Saved, but needs the user before it works fully.
    Attention(Copy2),
}

impl Status {
    pub(crate) fn from_connected(connected: bool) -> Self {
        if connected { Self::On } else { Self::Off }
    }
}

/// One service: a tile in the grid and the dialog it opens.
pub(crate) struct Tile {
    pub key: &'static str,
    pub icon: &'static str,
    pub title: Copy2,
    pub about: Copy2,
    pub intro: Copy2,
    pub status: Status,
    pub body: String,
}

impl Tile {
    pub(crate) fn render(&self, index: usize) -> String {
        let key = self.key;
        let (class, state) = match self.status {
            Status::Off => ("", ("Not connected", "Belum terhubung")),
            Status::On => (" is-on", ("Connected", "Terhubung")),
            Status::Attention(copy) => (" is-warn", copy),
        };
        format!(
            r#"<button type="button" class="tile box rise{class}" style="--i:{index}" data-open="integration-{key}" aria-haspopup="dialog"><span class="logo">{icon}</span>{title}{about}{state}</button>
<dialog id="integration-{key}" class="box" aria-labelledby="title-{key}"><div class="dlg"><div class="dlg-head{class}"><span class="logo">{icon}</span>{heading}<button type="button" class="icon-btn" data-close aria-label="Close">{close}</button></div>{intro}{body}</div></dialog>"#,
            icon = self.icon,
            title = text("strong", "", self.title),
            about = text("span", r#"class="about""#, self.about),
            state = text("span", r#"class="state""#, state),
            heading = text("h2", &format!(r#"id="title-{key}""#), self.title),
            close = icons::CLOSE,
            intro = text("p", r#"class="dlg-intro""#, self.intro),
            body = self.body,
        )
    }
}
