//! HTTP-клиент и загрузка файлов с прогрессом.

use sha2::Digest;
use std::fs::File;
use std::io::{BufWriter, Read, Write};
use std::path::Path;
use std::time::Duration;

pub const USER_AGENT: &str = concat!(
    "RadApp/",
    env!("CARGO_PKG_VERSION"),
    " (+https://github.com/Buqet/RadApp)"
);

pub fn http_client() -> reqwest::blocking::Client {
    reqwest::blocking::ClientBuilder::new()
        .user_agent(USER_AGENT)
        .connect_timeout(Duration::from_secs(20))
        .build()
        .expect("не удалось создать HTTP-клиент")
}

/// GET-запрос, возвращающий текст ответа.
pub fn fetch_text(client: &reqwest::blocking::Client, url: &str) -> Result<String, String> {
    let resp = client.get(url).send().map_err(|e| format!("сеть: {e}"))?;
    let status = resp.status();
    if !status.is_success() {
        return Err(format!("сервер вернул {status}"));
    }
    resp.text()
        .map_err(|e| format!("не удалось прочитать ответ: {e}"))
}

struct CountingWriter<W: Write, F: FnMut(u64, Option<u64>)> {
    inner: W,
    total: Option<u64>,
    downloaded: u64,
    last_report: u64,
    progress: F,
}

impl<W: Write, F: FnMut(u64, Option<u64>)> Write for CountingWriter<W, F> {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        let n = self.inner.write(buf)?;
        self.downloaded += n as u64;
        // События прогресса — не чаще, чем каждые 128 КБ.
        if self.downloaded.saturating_sub(self.last_report) >= 128 * 1024 {
            self.last_report = self.downloaded;
            (self.progress)(self.downloaded, self.total);
        }
        Ok(n)
    }

    fn flush(&mut self) -> std::io::Result<()> {
        self.inner.flush()
    }
}

/// Скачать файл по `url` в `dest`.
/// `progress` получает число скачанных байт и общий размер (если сервер его сообщил).
pub fn download_to_file<F: FnMut(u64, Option<u64>)>(
    client: &reqwest::blocking::Client,
    url: &str,
    dest: &Path,
    mut progress: F,
) -> Result<u64, String> {
    let mut resp = client.get(url).send().map_err(|e| format!("сеть: {e}"))?;
    let status = resp.status();
    if !status.is_success() {
        return Err(format!("сервер вернул {status}"));
    }
    let total: Option<u64> = resp
        .headers()
        .get(reqwest::header::CONTENT_LENGTH)
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.parse().ok());

    if let Some(parent) = dest.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent)
                .map_err(|e| format!("не удалось создать папку {}: {e}", parent.display()))?;
        }
    }
    let file = File::create(dest)
        .map_err(|e| format!("не удалось создать файл {}: {e}", dest.display()))?;

    let mut writer = CountingWriter {
        inner: BufWriter::new(file),
        total,
        downloaded: 0,
        last_report: 0,
        progress: &mut progress,
    };
    let copied =
        std::io::copy(&mut resp, &mut writer).map_err(|e| format!("загрузка прервана: {e}"))?;
    writer
        .flush()
        .map_err(|e| format!("не удалось записать файл: {e}"))?;
    (writer.progress)(writer.downloaded, total);
    Ok(copied)
}

/// SHA-256 файла в виде hex-строки.
pub fn sha256_file(path: &Path) -> Result<String, String> {
    let mut file =
        File::open(path).map_err(|e| format!("не удалось открыть {}: {e}", path.display()))?;
    let mut hasher = sha2::Sha256::new();
    let mut buf = vec![0u8; 64 * 1024];
    loop {
        let n = file
            .read(&mut buf)
            .map_err(|e| format!("не удалось прочитать {}: {e}", path.display()))?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    let digest = hasher.finalize();
    Ok(digest.iter().map(|b| format!("{b:02x}")).collect())
}
