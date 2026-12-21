//! OpenSubtitles file matching and Stremio fallback. The media client has no
//! Hub credentials. Only a validated IMDb identifier is sent to the add-on.
use couchmates_core::api::SubtitleSearchRequest;
use reqwest::{
    Client, StatusCode,
    header::{CONTENT_RANGE, RANGE},
};
use std::time::Duration;

const BLOCK: usize = 65536;

async fn read_block(client: &Client, url: &str, start: u64) -> Option<(Vec<u8>, u64)> {
    let end = start.checked_add((BLOCK - 1) as u64)?;
    let mut response = client.get(url).header(RANGE, format!("bytes={start}-{end}")).send().await.ok()?;
    // Never consume a full-file response if the source ignores ranges.
    if response.status() != StatusCode::PARTIAL_CONTENT {
        return None;
    }
    let total = response
        .headers()
        .get(CONTENT_RANGE)?
        .to_str()
        .ok()?
        .strip_prefix(&format!("bytes {start}-{end}/"))?
        .parse::<u64>()
        .ok()?;
    if total <= end || response.content_length().is_some_and(|len| len != BLOCK as u64) {
        return None;
    }
    let mut data = Vec::with_capacity(BLOCK);
    while let Some(chunk) = response.chunk().await.ok()? {
        if chunk.len() > BLOCK - data.len() {
            return None;
        }
        data.extend_from_slice(&chunk);
    }
    (data.len() == BLOCK).then_some((data, total))
}

fn fingerprint(size: u64, head: &[u8], tail: &[u8]) -> String {
    let sum = head
        .chunks_exact(8)
        .chain(tail.chunks_exact(8))
        .fold(size, |n, b| n.wrapping_add(u64::from_le_bytes(b.try_into().unwrap())));
    format!("{sum:016x}")
}

pub(super) async fn file_match(url: &str) -> Option<String> {
    let client = Client::new();
    tokio::time::timeout(Duration::from_secs(4), async {
        let (head, total) = read_block(&client, url, 0).await?;
        if total < 2 * BLOCK as u64 {
            return None;
        }
        let (tail, reported) = read_block(&client, url, total - BLOCK as u64).await?;
        (reported == total).then(|| fingerprint(total, &head, &tail))
    })
    .await
    .ok()
    .flatten()
}

fn path(request: &SubtitleSearchRequest) -> Option<String> {
    let id = request.imdb.as_deref()?;
    let digits = id.strip_prefix("tt")?;
    if digits.is_empty() || digits.len() > 20 || !digits.bytes().all(|c| c.is_ascii_digit()) {
        return None;
    }
    match (request.season, request.episode) {
        (None, None) => Some(format!("movie/{id}.json")),
        (Some(s), Some(e)) => Some(format!("series/{id}:{s}:{e}.json")),
        _ => None,
    }
}

fn language(code: &str) -> String {
    let lower = code.trim().split(['-', '_']).next().unwrap_or("").to_ascii_lowercase();
    match lower.as_str() {
        "eng" => "en",
        "mal" => "ml",
        "hin" => "hi",
        "tam" => "ta",
        "tel" => "te",
        "kan" => "kn",
        "ben" => "bn",
        "mar" => "mr",
        "urd" => "ur",
        "spa" => "es",
        "fre" => "fr",
        "fra" => "fr",
        "ger" => "de",
        "deu" => "de",
        "ita" => "it",
        "por" => "pt",
        "rus" => "ru",
        "jpn" => "ja",
        "kor" => "ko",
        "chi" => "zh",
        "zho" => "zh",
        "ara" => "ar",
        "tur" => "tr",
        "dut" => "nl",
        "nld" => "nl",
        "pol" => "pl",
        "swe" => "sv",
        "nor" => "no",
        "dan" => "da",
        "fin" => "fi",
        "ind" => "id",
        "tha" => "th",
        "vie" => "vi",
        "heb" => "he",
        "gre" => "el",
        "ell" => "el",
        "ukr" => "uk",
        "per" => "fa",
        "fas" => "fa",
        "may" => "ms",
        "msa" => "ms",
        "fil" => "tl",
        "tgl" => "tl",
        "pob" => "pt",
        "hrv" => "hr",
        "ron" => "ro",
        "rum" => "ro",
        "cze" => "cs",
        "ces" => "cs",
        "hun" => "hu",
        "bul" => "bg",
        "slv" => "sl",
        "slo" => "sk",
        "slk" => "sk",
        "est" => "et",
        "lit" => "lt",
        "lav" => "lv",
        "mac" => "mk",
        "mkd" => "mk",
        "srp" => "sr",
        "scc" => "sr",
        "sin" => "si",
        "nep" => "ne",
        "pan" => "pa",
        "guj" => "gu",
        _ => return lower,
    }
    .to_owned()
}

pub(super) struct Track {
    pub url: String,
    pub label: String,
}

fn parse(data: &serde_json::Value, languages: &[String]) -> Vec<Track> {
    let wanted: Vec<_> = languages.iter().map(|s| language(s)).collect();
    data["subtitles"]
        .as_array()
        .into_iter()
        .flatten()
        .enumerate()
        .filter_map(|(i, row)| {
            let url = row["url"].as_str()?;
            if !crate::catalog::http_url(url) {
                return None;
            }
            let lang = language(row["lang"].as_str().unwrap_or("und"));
            if !wanted.is_empty() && !wanted.contains(&lang) {
                return None;
            }
            let file = row["subtitleFileName"]
                .as_str()
                .filter(|v| !v.is_empty())
                .map(str::to_owned)
                .unwrap_or_else(|| format!("Subtitle {}", i + 1));
            Some(Track { url: url.into(), label: format!("{}   {file}", lang.to_uppercase()) })
        })
        .take(1000)
        .collect()
}

pub(super) async fn fallback(request: &SubtitleSearchRequest) -> Result<Vec<Track>, String> {
    let path =
        path(request).ok_or("Search by name needs an OpenSubtitles key on your Hub. Try the current title instead.")?;
    let client = Client::builder()
        .timeout(Duration::from_secs(12))
        .build()
        .map_err(|_| "Could not initialize subtitle search.")?;
    let data = crate::catalog::get(client, format!("https://opensubtitles-v3.strem.io/subtitles/{path}"), true)
        .await
        .map_err(|_| "Could not load the free subtitle list. Try again later.")?;
    Ok(parse(&data, &request.languages))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn matches_flutter_reference_fixture() {
        let pattern = |mul: usize, add: usize| (0..BLOCK).map(|i| (i * mul + add) as u8).collect::<Vec<_>>();
        assert_eq!(fingerprint(5000000123, &pattern(7, 3), &pattern(13, 250)), "c040bf40ea45927b");
    }
    #[test]
    fn validates_titles_and_filters_languages() {
        let mut request = SubtitleSearchRequest {
            imdb: Some("tt123".into()),
            season: Some(2),
            episode: Some(4),
            languages: vec!["pt-BR".into()],
            query: None,
            hash: None,
        };
        assert_eq!(path(&request).as_deref(), Some("series/tt123:2:4.json"));
        request.imdb = Some("tt123/secret".into());
        assert!(path(&request).is_none());
        let data = serde_json::json!({"subtitles":[{"lang":"eng","url":"https://example.org/test"},{"lang":"pob","url":"https://example.org/pt"},{"lang":"pob","url":"file:///etc/passwd"}]});
        let items = parse(&data, &request.languages);
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].url, "https://example.org/pt");
    }
    #[tokio::test]
    async fn range_reads_match_reference_and_never_send_hub_credentials() {
        use std::io::{BufRead, BufReader, Write};
        let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", server.local_addr().unwrap());
        let task = std::thread::spawn(move || {
            for (start, mul, add) in [(0u64, 7, 3), (5000000123 - BLOCK as u64, 13, 250)] {
                let (mut socket, _) = server.accept().unwrap();
                let range = format!("{start}-{}", start + BLOCK as u64 - 1);
                let headers = BufReader::new(&socket)
                    .lines()
                    .map_while(Result::ok)
                    .take_while(|s| !s.is_empty())
                    .collect::<Vec<_>>();
                assert!(headers.iter().any(|s| s.eq_ignore_ascii_case(&format!("Range: bytes={range}"))));
                assert!(!headers.iter().any(|s| s.to_ascii_lowercase().starts_with("authorization:")));
                write!(socket,"HTTP/1.1 206 Partial Content\r\nConnection: close\r\nContent-Length: {BLOCK}\r\nContent-Range: bytes {range}/5000000123\r\n\r\n").unwrap();
                let data = (0..BLOCK).map(|i| (i * mul + add) as u8).collect::<Vec<_>>();
                socket.write_all(&data).unwrap();
            }
        });
        assert_eq!(file_match(&url).await.as_deref(), Some("c040bf40ea45927b"));
        task.join().unwrap();
    }

    #[tokio::test]
    async fn ignored_range_aborts_without_a_second_read() {
        use std::io::{BufRead, BufReader, Write};
        let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", server.local_addr().unwrap());
        let task = std::thread::spawn(move || {
            let (mut socket, _) = server.accept().unwrap();
            let headers =
                BufReader::new(&socket).lines().map_while(Result::ok).take_while(|s| !s.is_empty()).collect::<Vec<_>>();
            assert!(headers.iter().any(|s| s.eq_ignore_ascii_case("Range: bytes=0-65535")));
            socket.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 90000000\r\n\r\n").unwrap();
        });
        assert!(file_match(&url).await.is_none());
        task.join().unwrap();
    }
}
