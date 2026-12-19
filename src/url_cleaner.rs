use url::Url;

const TRACKING_PREFIXES: &[&str] = &[
    "utm_",
    "ga_",
    "hsa_",
    "mc_",
    "oly_",
    "pk_",
    "mtm_",
    "piwik_",
    "vero_",
    "pf_rd_",
    "pd_rd_",
];

const TRACKING_EXACT_KEYS: &[&str] = &[
    "fbclid",
    "gclid",
    "gbraid",
    "wbraid",
    "dclid",
    "msclkid",
    "yclid",
    "ttclid",
    "twclid",
    "li_fat_id",
    "igshid",
    "igsh",
    "s_kwcid",
    "_hsenc",
    "_hsmi",
    "mkt_tok",
    "ref_src",
    "ref_url",
    "scid",
    "irclickid",
    "wickedid",
    "_openstat",
    "rb_clickid",
    "guccounter",
    "guce_referrer",
    "guce_referrer_sig",
    "icid",
];

const HOST_SCOPED_TRACKING_PARAMS: &[(&[&str], &[&str])] = &[
    (&["youtube.com", "youtu.be"], &["feature", "si", "pp"]),
    (&["spotify.com"], &["si"]),
    (
        &["amazon.com", "amazon.co.uk", "amazon.de", "amazon.co.jp", "amazon.ca"],
        &["dib", "dib_tag"],
    ),
    (&["aliexpress.com", "taobao.com", "tmall.com", "alibaba.com"], &["spm", "scm"]),
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CleanUrlResult {
    pub cleaned: String,
    pub removed_count: usize,
}

fn host_matches_domain(host: &str, domain: &str) -> bool {
    let lower = host.to_ascii_lowercase();
    lower == domain || lower.ends_with(&format!(".{}", domain))
}

fn is_tracking_param(key: &str, host: &str) -> bool {
    let lower = key.to_ascii_lowercase();
    if TRACKING_PREFIXES
        .iter()
        .any(|prefix| lower.starts_with(prefix))
    {
        return true;
    }
    if TRACKING_EXACT_KEYS.contains(&lower.as_str()) {
        return true;
    }
    HOST_SCOPED_TRACKING_PARAMS.iter().any(|(domains, params)| {
        params.contains(&lower.as_str())
            && domains.iter().any(|d| host_matches_domain(host, d))
    })
}

/// Strips known tracking query parameters from `http://` and `https://` URLs
/// while preserving functional parameters and URL fragments.
pub fn clean_tracking_url(raw: &str) -> CleanUrlResult {
    let Ok(mut parsed) = Url::parse(raw) else {
        return CleanUrlResult {
            cleaned: raw.to_string(),
            removed_count: 0,
        };
    };

    if !matches!(parsed.scheme(), "http" | "https") || parsed.query().is_none() {
        return CleanUrlResult {
            cleaned: raw.to_string(),
            removed_count: 0,
        };
    }

    let host = parsed.host_str().unwrap_or("").to_string();
    let mut kept: Vec<(String, String)> = Vec::new();
    let mut removed_count = 0usize;

    for (key, value) in parsed.query_pairs() {
        if is_tracking_param(&key, &host) {
            removed_count += 1;
        } else {
            kept.push((key.into_owned(), value.into_owned()));
        }
    }

    if removed_count == 0 {
        return CleanUrlResult {
            cleaned: raw.to_string(),
            removed_count: 0,
        };
    }

    if kept.is_empty() {
        parsed.set_query(None);
    } else {
        let mut serializer = parsed.query_pairs_mut();
        serializer.clear();
        serializer.extend_pairs(kept.iter().map(|(k, v)| (k.as_str(), v.as_str())));
    }

    CleanUrlResult {
        cleaned: parsed.into(),
        removed_count,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn youtube_links_strip_tracking_and_keep_functional_params() {
        let res = clean_tracking_url(
            "https://www.youtube.com/watch?v=dQw4w9WgXcQ&t=42s&si=abc123&pp=ygUIZmVyb3g%3D&feature=youtu.be#comments",
        );
        assert_eq!(res.removed_count, 3);
        assert_eq!(
            res.cleaned,
            "https://www.youtube.com/watch?v=dQw4w9WgXcQ&t=42s#comments"
        );

        let short = clean_tracking_url(
            "https://youtu.be/dQw4w9WgXcQ?si=sharetoken&feature=shared&t=15",
        );
        assert_eq!(short.removed_count, 2);
        assert_eq!(short.cleaned, "https://youtu.be/dQw4w9WgXcQ?t=15");

        let playlist = clean_tracking_url(
            "https://m.youtube.com/watch?v=abc&list=PL123&index=2&SI=UPPER",
        );
        assert_eq!(playlist.removed_count, 1);
        assert_eq!(
            playlist.cleaned,
            "https://m.youtube.com/watch?v=abc&list=PL123&index=2"
        );
    }

    #[test]
    fn feature_param_preserved_on_non_youtube_hosts() {
        let res = clean_tracking_url("https://example.com/docs?feature=dark-mode&pp=50&si=10&utm_source=x");
        assert_eq!(res.removed_count, 1);
        assert_eq!(res.cleaned, "https://example.com/docs?feature=dark-mode&pp=50&si=10");
    }

    #[test]
    fn facebook_and_google_tracking_stripped_without_trailing_question_mark() {
        let fb = clean_tracking_url("https://news.example.com/article?fbclid=IwAR123456");
        assert_eq!(fb.removed_count, 1);
        assert_eq!(fb.cleaned, "https://news.example.com/article");

        let google = clean_tracking_url(
            "https://shop.example.com/item?id=99&page=2&gclid=EAIaIQob&UTM_MEDIUM=cpc&utm_campaign=spring&gbraid=gb1&wbraid=wb1#reviews",
        );
        assert_eq!(google.removed_count, 5);
        assert_eq!(
            google.cleaned,
            "https://shop.example.com/item?id=99&page=2#reviews"
        );
    }

    #[test]
    fn clean_urls_return_zero_removed_unchanged() {
        let raw = "https://example.com/search?q=ferox+browser&page=3#top";
        let res = clean_tracking_url(raw);
        assert_eq!(res.removed_count, 0);
        assert_eq!(res.cleaned, raw);

        let no_query = "https://example.com/about";
        let res2 = clean_tracking_url(no_query);
        assert_eq!(res2.removed_count, 0);
        assert_eq!(res2.cleaned, no_query);
    }

    #[test]
    fn non_http_and_invalid_urls_pass_through_unchanged() {
        for raw in [
            "ferox://newtab?utm_source=test&fbclid=123",
            "about:blank?gclid=123",
            "chrome://settings?si=abc",
            "not a valid url ?fbclid=1",
        ] {
            let res = clean_tracking_url(raw);
            assert_eq!(res.removed_count, 0, "input: {raw}");
            assert_eq!(res.cleaned, raw, "input: {raw}");
        }
    }
}
