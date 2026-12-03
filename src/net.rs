//! HTTP-клиент и загрузка файлов с прогрессом.

use sha2::Digest;
use std::fs::{self, File, OpenOptions};
use std::io::{BufWriter, Read, Write};
use std::path::{Path, PathBuf};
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
        .redirect(reqwest::redirect::Policy::custom(|attempt| {
            if attempt.url().scheme() == "https" && attempt.previous().len() < 10 {
                attempt.follow()
            } else {
                attempt.stop()
            }
        }))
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

/// Загрузить небольшую HTTPS-обложку с жёстким лимитом размера.
pub fn fetch_cover(
    client: &reqwest::blocking::Client,
    url: &str,
    max_bytes: u64,
) -> Result<Vec<u8>, String> {
    let parsed = reqwest::Url::parse(url).map_err(|e| format!("некорректный URL обложки: {e}"))?;
    if parsed.scheme() != "https"
        || parsed.host_str().is_none()
        || !parsed.username().is_empty()
        || parsed.password().is_some()
    {
        return Err("обложка должна иметь HTTPS URL без учётных данных".into());
    }
    let response = client
        .get(parsed)
        .send()
        .map_err(|e| format!("сеть: {e}"))?;
    if !response.status().is_success() {
        return Err(format!("сервер вернул {}", response.status()));
    }
    if response.url().scheme() != "https" {
        return Err("сервер перенаправил обложку на адрес без HTTPS".into());
    }
    if response
        .content_length()
        .is_some_and(|length| length > max_bytes)
    {
        return Err(format!("обложка превышает лимит {max_bytes} байт"));
    }

    let mut bytes = Vec::new();
    response
        .take(max_bytes.saturating_add(1))
        .read_to_end(&mut bytes)
        .map_err(|e| format!("не удалось прочитать обложку: {e}"))?;
    if bytes.len() as u64 > max_bytes {
        return Err(format!("обложка превышает лимит {max_bytes} байт"));
    }
    if bytes.is_empty() {
        return Err("получен пустой файл обложки".into());
    }
    Ok(bytes)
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

/// HTTPS-only загрузка с жёстким лимитом размера. Данные пишутся во временный файл
/// и становятся кэшем только после полного успешного ответа.
pub fn download_to_file_limited<F: FnMut(u64, Option<u64>)>(
    client: &reqwest::blocking::Client,
    url: &str,
    dest: &Path,
    max_bytes: u64,
    mut progress: F,
) -> Result<u64, String> {
    let url = reqwest::Url::parse(url).map_err(|e| format!("некорректный URL: {e}"))?;
    if url.scheme() != "https"
        || url.host_str().is_none()
        || !url.username().is_empty()
        || url.password().is_some()
    {
        return Err("разрешены только HTTPS URL без учётных данных".into());
    }
    if max_bytes == 0 {
        return Err("лимит загрузки должен быть больше нуля".into());
    }

    let mut response = client.get(url).send().map_err(|e| format!("сеть: {e}"))?;
    let status = response.status();
    if !status.is_success() {
        return Err(format!("сервер вернул {status}"));
    }
    if response.url().scheme() != "https" {
        return Err("сервер перенаправил загрузку на адрес без HTTPS".into());
    }
    let total = response.content_length();
    if total.is_some_and(|size| size > max_bytes) {
        return Err(format!("размер загрузки превышает лимит {max_bytes} байт"));
    }
    if let Some(parent) = dest.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent)
                .map_err(|e| format!("не удалось создать папку {}: {e}", parent.display()))?;
        }
    }
    let mut part_name = dest.as_os_str().to_os_string();
    part_name.push(".part");
    let part = PathBuf::from(part_name);
    let _ = fs::remove_file(&part);

    let result = (|| -> Result<u64, String> {
        let file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&part)
            .map_err(|e| format!("не удалось создать временный файл {}: {e}", part.display()))?;
        let mut writer = BufWriter::new(file);
        let mut downloaded = 0u64;
        let mut last_report = 0u64;
        let mut buffer = [0u8; 64 * 1024];
        loop {
            let read = response
                .read(&mut buffer)
                .map_err(|e| format!("загрузка прервана: {e}"))?;
            if read == 0 {
                break;
            }
            downloaded = downloaded
                .checked_add(read as u64)
                .ok_or_else(|| "размер загрузки переполнен".to_owned())?;
            if downloaded > max_bytes {
                return Err(format!("загрузка превысила лимит {max_bytes} байт"));
            }
            writer
                .write_all(&buffer[..read])
                .map_err(|e| format!("не удалось записать файл: {e}"))?;
            if downloaded.saturating_sub(last_report) >= 128 * 1024 {
                last_report = downloaded;
                progress(downloaded, total);
            }
        }
        writer
            .flush()
            .map_err(|e| format!("не удалось записать файл: {e}"))?;
        drop(writer);
        if dest.exists() {
            fs::remove_file(dest)
                .map_err(|e| format!("не удалось заменить кэш {}: {e}", dest.display()))?;
        }
        fs::rename(&part, dest)
            .map_err(|e| format!("не удалось сохранить {}: {e}", dest.display()))?;
        progress(downloaded, total);
        Ok(downloaded)
    })();
    if result.is_err() {
        let _ = fs::remove_file(&part);
    }
    result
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
