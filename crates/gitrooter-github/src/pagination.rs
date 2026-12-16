use reqwest::header::{HeaderMap, LINK};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct PageLinks {
    pub next: Option<u32>,
    pub last: Option<u32>,
}

pub(crate) fn page_links(headers: &HeaderMap) -> PageLinks {
    headers
        .get_all(LINK)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .fold(PageLinks::default(), |links, value| {
            let parsed = parse_links(value);
            PageLinks {
                next: parsed.next.or(links.next),
                last: parsed.last.or(links.last),
            }
        })
}

fn parse_links(value: &str) -> PageLinks {
    let mut links = PageLinks::default();
    let mut rest = value;
    while let Some(start) = rest.find('<') {
        let after = &rest[start + 1..];
        let Some(end) = after.find('>') else {
            break;
        };
        let url = &after[..end];
        let tail = &after[end + 1..];
        let params_end = tail.find('<').unwrap_or(tail.len());
        for rel in relations(&tail[..params_end]) {
            match rel {
                "next" => links.next = page_number(url),
                "last" => links.last = page_number(url),
                _ => {}
            }
        }
        rest = &tail[params_end..];
    }
    links
}

fn relations(params: &str) -> impl Iterator<Item = &str> {
    params
        .split(';')
        .filter_map(|param| {
            let (name, value) = param.split_once('=')?;
            (name.trim() == "rel").then_some(value)
        })
        .flat_map(|value| {
            value
                .trim()
                .trim_end_matches(',')
                .trim()
                .trim_matches('"')
                .split_whitespace()
        })
}

fn page_number(url: &str) -> Option<u32> {
    let (_, query) = url.split_once('?')?;
    query
        .split('&')
        .filter_map(|pair| pair.split_once('='))
        .find(|(name, _)| *name == "page")
        .and_then(|(_, value)| value.parse().ok())
}

#[cfg(test)]
mod tests {
    use reqwest::header::HeaderValue;

    use super::*;

    fn links(value: &'static str) -> PageLinks {
        let mut headers = HeaderMap::new();
        headers.insert(LINK, HeaderValue::from_static(value));
        page_links(&headers)
    }

    #[test]
    fn reads_next_and_last_pages() {
        let links = links(
            r#"<https://api.github.com/user/repos?per_page=100&page=2>; rel="next", <https://api.github.com/user/repos?per_page=100&page=5>; rel="last""#,
        );
        assert_eq!(
            links,
            PageLinks {
                next: Some(2),
                last: Some(5)
            }
        );
    }

    #[test]
    fn handles_commas_inside_urls() {
        let links = links(
            r#"<https://api.github.com/user/repos?affiliation=owner,collaborator&page=3>; rel="next", <https://api.github.com/user/repos?affiliation=owner,collaborator&page=4>; rel="last""#,
        );
        assert_eq!(links.next, Some(3));
        assert_eq!(links.last, Some(4));
    }

    #[test]
    fn last_page_has_no_next_link() {
        let links = links(
            r#"<https://api.github.com/user/repos?page=1>; rel="first", <https://api.github.com/user/repos?page=2>; rel="prev""#,
        );
        assert_eq!(links, PageLinks::default());
    }

    #[test]
    fn missing_header_has_no_links() {
        assert_eq!(page_links(&HeaderMap::new()), PageLinks::default());
    }
}
