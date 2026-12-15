use std::sync::LazyLock;

use regex::{Regex, RegexBuilder};
use reqwest::header::HeaderMap;

enum Source {
    Header(&'static str),
    Body,
}

struct Rule {
    tech: &'static str,
    source: Source,
    pattern: &'static str,
}

const fn header(tech: &'static str, name: &'static str, pattern: &'static str) -> Rule {
    Rule {
        tech,
        source: Source::Header(name),
        pattern,
    }
}

const fn body(tech: &'static str, pattern: &'static str) -> Rule {
    Rule {
        tech,
        source: Source::Body,
        pattern,
    }
}

// Patterns are matched case-insensitively. The order here is the order in
// which detected technologies are reported.
const RULES: &[Rule] = &[
    // Web servers and proxies
    header("nginx", "server", r"^nginx"),
    header("OpenResty", "server", r"^openresty"),
    header("Apache", "server", r"^apache(?:/|\s|$)"),
    header("Apache Tomcat", "server", r"apache-coyote|tomcat"),
    header("IIS", "server", r"microsoft-iis"),
    header("LiteSpeed", "server", r"litespeed"),
    header("Caddy", "server", r"^caddy"),
    header("Jetty", "server", r"jetty"),
    header("Kestrel", "server", r"kestrel"),
    header("gunicorn", "server", r"gunicorn"),
    header("uvicorn", "server", r"uvicorn"),
    header("Werkzeug", "server", r"werkzeug"),
    header("Cloudflare", "server", r"cloudflare"),
    header("Amazon S3", "server", r"amazons3"),
    header("Amazon CloudFront", "via", r"cloudfront"),
    header("Varnish", "via", r"varnish"),
    // Languages and frameworks
    header("PHP", "x-powered-by", r"php"),
    header("PHP", "server", r"php/"),
    header("PHP", "set-cookie", r"^phpsessid="),
    header("ASP.NET", "x-powered-by", r"asp\.net"),
    header("ASP.NET", "x-aspnet-version", r"."),
    header("ASP.NET", "set-cookie", r"^asp\.net_sessionid="),
    header("Java", "set-cookie", r"^jsessionid="),
    header("Express", "x-powered-by", r"express"),
    header("Next.js", "x-powered-by", r"next\.js"),
    body("Next.js", r#"id="__NEXT_DATA__"|/_next/static/"#),
    body("Nuxt.js", r"window\.__NUXT__|/_nuxt/"),
    header("Laravel", "set-cookie", r"^laravel_session="),
    header("Django", "set-cookie", r"^csrftoken="),
    header("Ruby on Rails", "x-runtime", r"^[\d.]+$"),
    header("Phusion Passenger", "x-powered-by", r"phusion passenger"),
    // CMS and e-commerce
    body("WordPress", r"/wp-content/|/wp-includes/"),
    body(
        "WordPress",
        r#"<meta[^>]+name=["']generator["'][^>]+content=["']WordPress"#,
    ),
    header("WordPress", "link", r"wp-json"),
    body(
        "Drupal",
        r#"<meta[^>]+name=["']generator["'][^>]+content=["']Drupal"#,
    ),
    header("Drupal", "x-generator", r"drupal"),
    body(
        "Joomla",
        r#"<meta[^>]+name=["']generator["'][^>]+content=["']Joomla"#,
    ),
    body(
        "Movable Type",
        r#"<meta[^>]+name=["']generator["'][^>]+content=["']Movable Type"#,
    ),
    body("EC-CUBE", r"ec-cube|eccube"),
    header("Shopify", "x-shopid", r"."),
    // Front-end libraries
    body(
        "React",
        r"data-reactroot|react(?:-dom)?(?:\.production)?(?:\.min)?\.js",
    ),
    body(
        "Vue.js",
        r"data-v-app|vue(?:\.runtime)?(?:\.global)?(?:\.prod)?(?:\.min)?\.js",
    ),
    body("Angular", r#"ng-version=""#),
    body("jQuery", r"jquery[\w.\-]*\.js"),
    body("Bootstrap", r"bootstrap[\w.\-]*\.(?:css|js)"),
];

static COMPILED: LazyLock<Vec<(&'static Rule, Regex)>> = LazyLock::new(|| {
    RULES
        .iter()
        .map(|rule| {
            let regex = RegexBuilder::new(rule.pattern)
                .case_insensitive(true)
                .build()
                .expect("every rule pattern is a valid constant regex");
            (rule, regex)
        })
        .collect()
});

/// Returns the technologies whose rules match the response, without duplicates.
pub fn detect(headers: &HeaderMap, body: &str) -> Vec<String> {
    let mut detected: Vec<String> = Vec::new();
    for (rule, regex) in COMPILED.iter() {
        if detected.iter().any(|tech| tech == rule.tech) {
            continue;
        }
        let matched = match rule.source {
            Source::Header(name) => headers
                .get_all(name)
                .iter()
                .filter_map(|value| value.to_str().ok())
                .any(|value| regex.is_match(value)),
            Source::Body => regex.is_match(body),
        };
        if matched {
            detected.push(rule.tech.to_string());
        }
    }
    detected
}

#[cfg(test)]
mod tests {
    use reqwest::header::{HeaderName, HeaderValue};

    use super::*;

    fn headers(pairs: &[(&'static str, &'static str)]) -> HeaderMap {
        let mut map = HeaderMap::new();
        for (name, value) in pairs {
            map.append(
                HeaderName::from_static(name),
                HeaderValue::from_static(value),
            );
        }
        map
    }

    #[test]
    fn all_rule_patterns_compile() {
        assert_eq!(COMPILED.len(), RULES.len());
    }

    #[test]
    fn detects_from_headers() {
        let headers = headers(&[
            ("server", "nginx/1.25.3"),
            ("x-powered-by", "PHP/8.2.1"),
            ("set-cookie", "theme=dark"),
            ("set-cookie", "laravel_session=abc; path=/"),
        ]);
        assert_eq!(detect(&headers, ""), ["nginx", "PHP", "Laravel"]);
    }

    #[test]
    fn detects_from_body() {
        let body = r#"<meta name="generator" content="WordPress 6.5">
            <link rel="stylesheet" href="/wp-content/themes/x/bootstrap.min.css">
            <script src="/wp-includes/js/jquery/jquery.min.js?ver=3.7.1"></script>"#;
        assert_eq!(
            detect(&HeaderMap::new(), body),
            ["WordPress", "jQuery", "Bootstrap"]
        );
    }

    #[test]
    fn reports_each_technology_once() {
        let headers = headers(&[
            ("x-powered-by", "PHP/8.2.1"),
            ("set-cookie", "PHPSESSID=abc"),
        ]);
        assert_eq!(detect(&headers, ""), ["PHP"]);
    }

    #[test]
    fn tomcat_connector_is_not_reported_as_apache_httpd() {
        let headers = headers(&[("server", "Apache-Coyote/1.1")]);
        assert_eq!(detect(&headers, ""), ["Apache Tomcat"]);
    }

    #[test]
    fn returns_empty_when_nothing_matches() {
        assert!(detect(&HeaderMap::new(), "<html></html>").is_empty());
    }
}
