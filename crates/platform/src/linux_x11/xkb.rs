//! X11 keyboard layout queries and switching via the XKB extension (`x11rb::protocol::xkb`).

use bridge_protocol::BoundedString;
use bridge_protocol::input::LayoutTag;
use x11rb::connection::Connection;
use x11rb::protocol::xkb::{self, ConnectionExt as _};
use x11rb::protocol::xproto::{ConnectionExt as _, ModMask};
use x11rb::rust_connection::RustConnection;

use crate::PlatformError;

fn ensure_xkb(conn: &RustConnection) -> Option<()> {
    let reply = conn.xkb_use_extension(1, 0).ok()?.reply().ok()?;
    reply.supported.then_some(())
}

/// Extracts a primary BCP-47 language tag from an XKB group name such as `"English (US)"`
/// or `"Russian (phonetic)"`.
pub(crate) fn xkb_group_to_bcp47(name: &str) -> String {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    let head = trimmed
        .split(['(', ',', '/', '-'])
        .next()
        .unwrap_or(trimmed)
        .trim()
        .to_ascii_lowercase();
    let code = match head.as_str() {
        "english" | "us" | "uk english" => "en",
        "russian" | "ru" => "ru",
        "ukrainian" | "uk" | "ua" => "uk",
        "german" | "de" => "de",
        "french" | "fr" => "fr",
        "spanish" | "es" => "es",
        "italian" | "it" => "it",
        "portuguese" | "pt" => "pt",
        "polish" | "pl" => "pl",
        "czech" | "cs" | "cz" => "cs",
        "turkish" | "tr" => "tr",
        "japanese" | "ja" | "jp" => "ja",
        "chinese" | "zh" | "cn" => "zh",
        "korean" | "ko" | "kr" => "ko",
        "dutch" | "nl" => "nl",
        "swedish" | "sv" | "se" => "sv",
        "norwegian" | "no" | "nb" => "nb",
        "danish" | "da" | "dk" => "da",
        "finnish" | "fi" => "fi",
        "hebrew" | "he" | "il" => "he",
        "arabic" | "ar" => "ar",
        _ => {
            if let Some(first) = head.split_whitespace().next()
                && first.len() == 2
                && first.chars().all(|c| c.is_ascii_alphabetic())
            {
                return first.to_owned();
            }
            return head;
        }
    };
    code.to_owned()
}

fn lang_primary(tag: &str) -> String {
    tag.trim()
        .split(['-', '_'])
        .next()
        .unwrap_or("")
        .to_ascii_lowercase()
}

/// Finds the 0-based XKB group index matching `tag` by exact id/name or primary language.
pub(crate) fn match_xkb_group(groups: &[String], tag: &LayoutTag) -> Option<u8> {
    let want_id = tag.id.as_str();
    if !want_id.is_empty()
        && let Some(idx) = groups.iter().position(|g| g.eq_ignore_ascii_case(want_id))
    {
        return u8::try_from(idx).ok();
    }
    let want_lang = lang_primary(tag.lang.as_str());
    if want_lang.is_empty() {
        return None;
    }
    groups
        .iter()
        .position(|g| xkb_group_to_bcp47(g) == want_lang)
        .and_then(|idx| u8::try_from(idx).ok())
}

fn group_names(conn: &RustConnection) -> Option<Vec<String>> {
    ensure_xkb(conn)?;
    let reply = conn
        .xkb_get_names(xkb::ID::USE_CORE_KBD.into(), xkb::NameDetail::GROUP_NAMES)
        .ok()?
        .reply()
        .ok()?;
    let atoms = reply.value_list.groups?;
    let mut out = Vec::new();
    for atom in atoms {
        if atom == 0 {
            continue;
        }
        let name = conn
            .get_atom_name(atom)
            .ok()
            .and_then(|c| c.reply().ok())
            .map(|r| String::from_utf8_lossy(&r.name).into_owned())
            .unwrap_or_default();
        if !name.is_empty() {
            out.push(name);
        }
    }
    Some(out)
}

pub(crate) fn current_layout(conn: &RustConnection) -> Option<LayoutTag> {
    let groups = group_names(conn)?;
    let state = conn
        .xkb_get_state(xkb::ID::USE_CORE_KBD.into())
        .ok()?
        .reply()
        .ok()?;
    let idx = usize::from(u8::from(state.locked_group));
    let name = groups.get(idx).or_else(|| groups.first())?;
    Some(LayoutTag {
        lang: BoundedString::truncating(&xkb_group_to_bcp47(name)),
        id: BoundedString::truncating(name),
    })
}

pub(crate) fn select_layout(conn: &RustConnection, tag: &LayoutTag) -> Result<(), PlatformError> {
    let groups = group_names(conn).ok_or_else(|| {
        PlatformError::Unsupported("XKB extension or group names unavailable on X11".into())
    })?;
    let idx = match_xkb_group(&groups, tag).ok_or_else(|| {
        PlatformError::Unsupported(format!(
            "X11 layout {} ({}) not configured in XKB groups",
            tag.id, tag.lang
        ))
    })?;
    conn.xkb_latch_lock_state(
        xkb::ID::USE_CORE_KBD.into(),
        ModMask::from(0u8),
        ModMask::from(0u8),
        true,
        xkb::Group::from(idx),
        ModMask::from(0u8),
        false,
        0,
    )
    .map_err(|e| PlatformError::Os(e.to_string()))?;
    conn.flush().map_err(|e| PlatformError::Os(e.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_xkb_group_names_and_matches_layout_tags() {
        assert_eq!(xkb_group_to_bcp47("English (US)"), "en");
        assert_eq!(xkb_group_to_bcp47("Russian (phonetic)"), "ru");
        assert_eq!(xkb_group_to_bcp47("German"), "de");

        let groups = vec!["English (US)".to_owned(), "Russian".to_owned()];
        let ru_win = LayoutTag {
            lang: BoundedString::truncating("ru-RU"),
            id: BoundedString::truncating("00000419"),
        };
        assert_eq!(match_xkb_group(&groups, &ru_win), Some(1));

        let exact = LayoutTag {
            lang: BoundedString::truncating("en-GB"),
            id: BoundedString::truncating("English (US)"),
        };
        assert_eq!(match_xkb_group(&groups, &exact), Some(0));

        let missing = LayoutTag {
            lang: BoundedString::truncating("ja-JP"),
            id: BoundedString::truncating("com.apple.keylayout.Kotoeri"),
        };
        assert_eq!(match_xkb_group(&groups, &missing), None);
    }
}
