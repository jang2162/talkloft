//! 시험 공용: 받은 요청의 multipart 칸 읽기(원격 STT 시험들).

use wiremock::Request;

/// multipart 본문의 한 칸.
#[derive(Debug)]
pub struct Field {
    pub name: String,
    pub file_name: Option<String>,
    pub content_type: Option<String>,
    pub body: Vec<u8>,
}

/// 받은 요청의 multipart 칸들. 시험용으로 RFC 7578 의 단순한 꼴만 읽는다.
pub fn fields(request: &Request) -> Vec<Field> {
    let content_type = request
        .headers
        .get("content-type")
        .unwrap()
        .to_str()
        .unwrap()
        .to_owned();
    let boundary = content_type
        .split("boundary=")
        .nth(1)
        .expect("multipart boundary")
        .trim_matches('"');
    let delimiter = format!("--{boundary}");
    let body = &request.body;
    let mut out = Vec::new();
    let positions: Vec<usize> = find_all(body, delimiter.as_bytes());
    for pair in positions.windows(2) {
        let part = &body[pair[0] + delimiter.len()..pair[1]];
        let part = part.strip_prefix(b"\r\n").unwrap_or(part);
        let part = part.strip_suffix(b"\r\n").unwrap_or(part);
        let split = find_all(part, b"\r\n\r\n")[0];
        let head = String::from_utf8_lossy(&part[..split]).into_owned();
        let mut name = String::new();
        let mut file_name = None;
        let mut content_type = None;
        for line in head.lines() {
            let lower = line.to_ascii_lowercase();
            if lower.starts_with("content-disposition") {
                name = attribute(line, "name").unwrap();
                file_name = attribute(line, "filename");
            } else if lower.starts_with("content-type") {
                content_type = Some(line.split(':').nth(1).unwrap().trim().to_owned());
            }
        }
        out.push(Field {
            name,
            file_name,
            content_type,
            body: part[split + 4..].to_vec(),
        });
    }
    out
}

pub fn find_all(haystack: &[u8], needle: &[u8]) -> Vec<usize> {
    (0..=haystack.len().saturating_sub(needle.len()))
        .filter(|&i| &haystack[i..i + needle.len()] == needle)
        .collect()
}

pub fn attribute(line: &str, key: &str) -> Option<String> {
    let marker = format!(" {key}=\"");
    let start = line.find(&marker)? + marker.len();
    let end = line[start..].find('"')? + start;
    Some(line[start..end].to_owned())
}

pub fn field<'a>(fields: &'a [Field], name: &str) -> Option<&'a Field> {
    fields.iter().find(|f| f.name == name)
}

pub fn text_field(fields: &[Field], name: &str) -> Option<String> {
    field(fields, name).map(|f| String::from_utf8(f.body.clone()).unwrap())
}
