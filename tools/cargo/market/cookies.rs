use anyhow::Result;
use std::collections::BTreeMap;
use std::time::{SystemTime, UNIX_EPOCH};
use ureq::http::HeaderMap;

fn timestamp(time: SystemTime) -> u64 {
    time.duration_since(UNIX_EPOCH).unwrap_or_default().as_secs()
}

pub(super) fn purge(cookies: &mut BTreeMap<String, String>, expires: &mut BTreeMap<String, u64>) {
    let now = timestamp(SystemTime::now());
    cookies.retain(|key, _| expires.get(key).is_none_or(|deadline| *deadline > now));
    expires.retain(|key, _| cookies.contains_key(key));
}

fn deadline<'a>(attributes: impl Iterator<Item = &'a str>, now: u64) -> Option<u64> {
    let mut max_age = None;
    let mut expires = None;
    for attribute in attributes {
        let Some((name, value)) = attribute.split_once('=') else {
            continue;
        };
        if name.trim().eq_ignore_ascii_case("max-age") {
            if let Ok(seconds) = value.trim().parse::<i64>() {
                max_age = Some(now.saturating_add_signed(seconds));
            }
        } else if name.trim().eq_ignore_ascii_case("expires") {
            if let Ok(date) = httpdate::parse_http_date(value.trim()) {
                expires = Some(timestamp(date));
            }
        }
    }
    max_age.or(expires)
}

pub(super) fn update(
    cookies: &mut BTreeMap<String, String>,
    expires: &mut BTreeMap<String, u64>,
    headers: &HeaderMap,
) -> Result<bool> {
    let now = timestamp(SystemTime::now());
    let mut changed = false;
    for header in headers.get_all("set-cookie") {
        let mut parts = header.to_str()?.split(';');
        let Some((key, value)) = parts.next().and_then(|pair| pair.split_once('=')) else {
            continue;
        };
        let (key, value) = (key.trim(), value.trim());
        if key.is_empty() {
            continue;
        }
        let expiry = deadline(parts, now);
        // The market may encrypt the empty value of a removal cookie.
        if value.is_empty() || expiry.is_some_and(|time| time <= now) {
            changed |= cookies.remove(key).is_some();
            changed |= expires.remove(key).is_some();
            continue;
        }
        if cookies.get(key).is_none_or(|saved| saved != value) {
            cookies.insert(key.into(), value.into());
            changed = true;
        }
        changed |= match expiry {
            Some(time) => expires.insert(key.into(), time) != Some(time),
            None => expires.remove(key).is_some(),
        };
    }
    Ok(changed)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn response(values: &[&str]) -> HeaderMap {
        let mut headers = HeaderMap::new();
        for value in values {
            headers.append("set-cookie", value.parse().unwrap());
        }
        headers
    }

    #[test]
    fn restore_keeps_the_remember_cookie_and_replaces_short_lived_tokens() -> Result<()> {
        let mut cookies = BTreeMap::from([("legacy".into(), "old".into())]);
        let mut expires = BTreeMap::new();
        let login = response(&[
            "remember_web=opaque==; MAX-AGE=34560000; Expires=Thu, 01 Jan 1970 00:00:00 GMT",
            "session=old; Max-Age=7200",
            "XSRF-TOKEN=old%3D; Max-Age=7200",
        ]);
        assert!(update(&mut cookies, &mut expires, &login)?);
        let remembered_until = expires["remember_web"];
        expires.insert("session".into(), 1);
        expires.insert("XSRF-TOKEN".into(), 1);
        purge(&mut cookies, &mut expires);
        assert_eq!(cookies.len(), 2);
        assert_eq!(cookies["legacy"], "old");
        assert_eq!(cookies["remember_web"], "opaque==");
        let restored = response(&["session=new; Path=/", "XSRF-TOKEN=new%3D; Path=/"]);
        assert!(update(&mut cookies, &mut expires, &restored)?);
        assert_eq!(cookies["session"], "new");
        assert_eq!(cookies["XSRF-TOKEN"], "new%3D");
        assert_eq!(expires, BTreeMap::from([("remember_web".into(), remembered_until)]));
        assert!(!update(&mut cookies, &mut expires, &restored)?);
        Ok(())
    }

    #[test]
    fn a_changed_lifetime_is_saved_even_if_the_value_did_not_change() -> Result<()> {
        let mut cookies = BTreeMap::new();
        let mut expires = BTreeMap::new();
        assert!(update(&mut cookies, &mut expires, &response(&["id=a"]))?);
        let dated = response(&["id=a; Expires=Fri, 01 Jan 2100 00:00:00 GMT"]);
        assert!(update(&mut cookies, &mut expires, &dated)?);
        assert_eq!(expires["id"], 4_102_444_800);
        assert!(update(&mut cookies, &mut expires, &response(&["id=a"]))?);
        assert!(expires.is_empty());
        Ok(())
    }

    #[test]
    fn nonempty_removal_cookies_are_discarded() -> Result<()> {
        for removal in [
            "id=encrypted; Max-Age=0; Expires=Fri, 01 Jan 2100 00:00:00 GMT",
            "id=encrypted; max-age=-1",
            "id=encrypted; expires=Thu, 01 Jan 1970 00:00:00 GMT",
            "id=; Path=/",
        ] {
            let mut cookies = BTreeMap::from([("id".into(), "old".into())]);
            let mut expires = BTreeMap::from([("id".into(), 4_102_444_800)]);
            assert!(update(&mut cookies, &mut expires, &response(&[removal]))?);
            assert!(cookies.is_empty());
            assert!(expires.is_empty());
        }
        Ok(())
    }
}
