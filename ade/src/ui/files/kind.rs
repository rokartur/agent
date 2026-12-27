//! Which viewer a file gets, by its name (`file-preview-kind.ts`).

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    Markdown,
    Html,
    Pdf,
    Image,
    Video,
    Audio,
    Font,
    Table,
    Notebook,
    Mermaid,
    Archive,
    Sqlite,
    Text,
}

/// Rendered Markdown and media are read whole.
pub const FULL_MAX: u64 = 64 << 20;
/// The most the plain viewer opens.
pub const LARGE_TEXT_MAX: u64 = 256 << 20;

pub fn extension(path: &str) -> String {
    let name = path.rsplit(['/', '\\']).next().unwrap_or_default();
    name.rsplit_once('.').map(|(_, extension)| extension.to_lowercase()).unwrap_or_default()
}

pub fn kind(path: &str) -> Kind {
    match extension(path).as_str() {
        "md" | "mdx" | "markdown" | "mdown" | "mkd" => Kind::Markdown,
        "html" | "htm" | "xhtml" => Kind::Html,
        "pdf" => Kind::Pdf,
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp" | "ico" | "svg" | "avif" | "apng" => Kind::Image,
        "mp4" | "m4v" | "webm" | "mov" | "ogv" => Kind::Video,
        "mp3" | "wav" | "ogg" | "oga" | "m4a" | "aac" | "flac" | "opus" | "weba" => Kind::Audio,
        "ttf" | "otf" | "woff" | "woff2" => Kind::Font,
        "csv" | "tsv" => Kind::Table,
        "sqlite" | "sqlite3" | "db" => Kind::Sqlite,
        "ipynb" => Kind::Notebook,
        "mmd" | "mermaid" => Kind::Mermaid,
        "zip" | "jar" | "dmg" | "docx" | "xlsx" | "pptx" | "odt" | "ods" | "odp" | "epub" | "apk" | "ipa" | "vsix" | "whl" => Kind::Archive,
        _ => Kind::Text,
    }
}

pub fn delimiter(path: &str) -> Option<u8> {
    match extension(path).as_str() {
        "csv" => Some(b','),
        "tsv" => Some(b'\t'),
        _ => None,
    }
}

impl Kind {
    /// It has a rendered and a source view, and the key under which the choice between them is kept.
    pub fn rendered(self) -> Option<&'static str> {
        match self {
            Kind::Markdown => Some("ade.files.renderMarkdown"),
            Kind::Html => Some("ade.files.renderHtml"),
            Kind::Table => Some("ade.files.renderTable"),
            Kind::Mermaid => Some("ade.files.renderMermaid"),
            _ => None,
        }
    }
}

/// Whether `path` of `size` bytes may show rendered.
pub fn renderable(path: &str, size: u64) -> bool {
    kind(path).rendered().is_some() && size <= FULL_MAX
}

pub fn mime(path: &str) -> &'static str {
    match extension(path).as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "bmp" => "image/bmp",
        "ico" => "image/x-icon",
        "svg" => "image/svg+xml",
        "avif" => "image/avif",
        "apng" => "image/apng",
        "mp4" | "m4v" => "video/mp4",
        "webm" => "video/webm",
        "mov" => "video/quicktime",
        "ogv" => "video/ogg",
        "mkv" => "video/x-matroska",
        "mp3" => "audio/mpeg",
        "wav" => "audio/wav",
        "ogg" | "oga" | "opus" => "audio/ogg",
        "m4a" => "audio/mp4",
        "aac" => "audio/aac",
        "flac" => "audio/flac",
        "weba" => "audio/webm",
        _ => "application/octet-stream",
    }
}

/// The header of a Markdown file as a block of code, so that it does not show as a rule and a heading. The lines keep
/// their numbers.
pub fn mask_frontmatter(text: &str) -> String {
    let masked = || {
        let body = text.strip_prefix("---\n").or_else(|| text.strip_prefix("---\r\n"))?;
        let mut at = 0;
        loop {
            let end = at + body[at..].find('\n')?;
            let rest = &body[end + 1..];
            if let Some(rest) = rest.strip_prefix("---") {
                let header = body[..end].strip_suffix('\r').unwrap_or(&body[..end]);
                let rest = rest.strip_prefix("\r\n").or_else(|| rest.strip_prefix('\n')).unwrap_or(rest);
                return Some(format!("```yaml\n{header}\n```\n{rest}"));
            }
            at = end + 1;
        }
    };
    masked().unwrap_or_else(|| text.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_path_picks_its_viewer_by_extension() {
        for (path, expected) in [
            ("README.md", Kind::Markdown),
            ("docs/guide.MDX", Kind::Markdown),
            ("page.htm", Kind::Html),
            ("paper.pdf", Kind::Pdf),
            ("icon.svg", Kind::Image),
            ("photo.JPEG", Kind::Image),
            ("clip.webm", Kind::Video),
            ("voice.wav", Kind::Audio),
            ("font.woff2", Kind::Font),
            ("data.tsv", Kind::Table),
            ("analysis.ipynb", Kind::Notebook),
            ("flow.mmd", Kind::Mermaid),
            ("orders.SQLITE3", Kind::Sqlite),
            ("Disk Image.DMG", Kind::Archive),
            ("report.docx", Kind::Archive),
            ("src/main.rs", Kind::Text),
            ("a.md/Makefile", Kind::Text),
        ] {
            assert_eq!(kind(path), expected, "{path}");
        }
        assert_eq!((delimiter("a.csv"), delimiter("a.TSV"), delimiter("a.txt")), (Some(b','), Some(b'\t'), None));
    }

    #[test]
    fn past_64_mib_a_file_stays_plain() {
        assert!(renderable("a.md", 1024) && renderable("a.Mermaid", 1024));
        assert!(!renderable("a.md", 65 << 20) && !renderable("a.pdf", 1) && !renderable("a.rs", 1));
    }

    #[test]
    fn a_header_shows_as_code() {
        assert_eq!(mask_frontmatter("---\ntitle: x\n---\n# Body"), "```yaml\ntitle: x\n```\n# Body");
        assert_eq!(mask_frontmatter("# No front matter\n---\n"), "# No front matter\n---\n");
        assert_eq!(mask_frontmatter("---\nopen"), "---\nopen");
    }
}
