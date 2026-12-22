// SPDX-License-Identifier: AGPL-3.0-or-later
//! The `media` reader: the speech in a sound or video file, as text with
//! the time each paragraph starts (decided 2026-12-22 under the maintainer's
//! approval, "any video, any audio").
//!
//! Why: a recording held words that nothing read. corpus-engine calls no
//! model (AGENTS.md rule 2), so it hands a sound or video file to the reader
//! a host registers under [`MEDIA_KIND`], as it hands a PDF to the `pdf`
//! one (`extractors/files.rs`), and this is that reader.
//!
//! How a file is heard:
//!
//! - ffmpeg takes the sound out of it, one channel at 16 kHz, ten minutes
//!   at a time ([`PART_SECONDS`]): a WAV file of ten minutes is about 19 MB,
//!   under the 25 MB a hosted speech service takes, and one server that
//!   holds a whole film's sound at once is not assumed. A word spoken across
//!   the cut between two parts can be lost.
//! - Each part goes to the speech-to-text model under `[transcribe]` in the
//!   models file, OpenAI's `POST /v1/audio/transcriptions` with
//!   `response_format=verbose_json`, which nemo-speech, whisper.cpp's
//!   server (behind a wrapper), speaches and the hosted services answer. A
//!   reply with timed words or segments gives paragraphs that start with
//!   their time; a server that tells who spoke (its `/v1/models` entry says
//!   `speaker_diarization`) is asked to, and a reply with more than one
//!   speaker names them. A reply with text alone is kept whole.
//! - The replies are kept under the data root by the file's sha256 and the
//!   model's name, so reading the folder again (`update`, a second install)
//!   does not hear a file twice, and another model hears it afresh.
//! - What the file says of itself goes first: for a file `add` fetched from
//!   a web address, the page's title, channel, date, address, description
//!   and chapters (yt-dlp's `.about/<name>.info.json` beside it); for any
//!   other, the tags ffprobe finds (title, artist, date), when ffprobe is
//!   there.
//!
//! Nothing is substituted (AGENTS.md rule 4): with no `[transcribe]`, or no
//! ffmpeg, or a server that does not answer, the file is listed as failed
//! with that reason, and the folder's other files are still read.

use std::io::Read as _;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, Mutex};

use corpus_engine::extractors::files::MEDIA_KIND;
use corpus_engine::{CorpusEngine, CustomExtractorFn, Error};
use serde_json::Value;
use sha2::Digest as _;
use sovereign_enrichment_catalog::paths;

/// Seconds of sound sent at a time.
pub const PART_SECONDS: u64 = 600;

/// A paragraph is cut at the first sentence end after this many seconds, at
/// a pause of [`PAUSE`] after [`AFTER_PAUSE`], and always at [`LONGEST`].
const PARAGRAPH: f64 = 45.0;
const PAUSE: f64 = 2.5;
const AFTER_PAUSE: f64 = 15.0;
const LONGEST: f64 = 90.0;

/// How long one part may take to be heard.
const PART_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(30 * 60);

/// The speech-to-text model `[transcribe]` names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hearer {
    pub model: String,
    pub base_url: String,
    /// The key from `api_key_env`, for a hosted service. Never printed.
    pub key: Option<String>,
}

/// The hearer of this run, or why there is none: set by
/// `full_install::resolve_models`, the one place every install, refresh and
/// update reads the models file, before any engine is built. A process runs
/// one command, so one is enough.
static HEARER: Mutex<Option<Result<Hearer, String>>> = Mutex::new(None);

/// Say who hears sound and video for the rest of this run.
pub(crate) fn hear_with(hearer: Result<Hearer, String>) {
    *HEARER.lock().unwrap_or_else(|e| e.into_inner()) = Some(hearer);
}

/// Register the `media` kind on `engine`.
pub fn register(engine: &CorpusEngine) {
    let extractor: CustomExtractorFn =
        Arc::new(|path: &Path| heard(path).map_err(Error::Extraction));
    engine.register_extractor(MEDIA_KIND, extractor);
}

/// The file's speech, with what it says of itself first.
fn heard(path: &Path) -> Result<String, String> {
    let hearer = HEARER
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone()
        .unwrap_or_else(|| Err("this command reads no models file, so no speech model".into()))?;
    let digest = sha256(path)?;
    let kept = paths::data_root()
        .join("heard")
        .join(format!("{digest}-{}.json", slug(&hearer.model)));
    let replies = match std::fs::read(&kept)
        .ok()
        .and_then(|b| serde_json::from_slice::<Kept>(&b).ok())
        .filter(|k| k.model == hearer.model)
    {
        Some(k) => k.parts,
        None => {
            let parts = hear_parts(path, &hearer)?;
            let k = Kept {
                model: hearer.model.clone(),
                part_seconds: PART_SECONDS,
                parts,
            };
            if let Some(dir) = kept.parent() {
                std::fs::create_dir_all(dir)
                    .map_err(|e| format!("creating {}: {e}", dir.display()))?;
            }
            let bytes = serde_json::to_vec(&k).map_err(|e| e.to_string())?;
            std::fs::write(&kept, bytes).map_err(|e| format!("writing {}: {e}", kept.display()))?;
            k.parts
        }
    };
    let pieces = pieces(&replies);
    if pieces.iter().all(|p| p.text.trim().is_empty()) {
        return Ok(String::new());
    }
    let about = About::of(path);
    Ok(render(&about, &hearer.model, &pieces, replies.len()))
}

/// What is kept of a file heard.
#[derive(serde::Serialize, serde::Deserialize)]
struct Kept {
    model: String,
    part_seconds: u64,
    /// Each part's reply, as the server sent it.
    parts: Vec<Value>,
}

fn sha256(path: &Path) -> Result<String, String> {
    let mut file = std::fs::File::open(path).map_err(|e| format!("could not be opened: {e}"))?;
    let mut hasher = sha2::Sha256::new();
    let mut buf = vec![0u8; 1 << 20];
    loop {
        let n = file
            .read(&mut buf)
            .map_err(|e| format!("could not be read: {e}"))?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hasher
        .finalize()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect())
}

fn slug(text: &str) -> String {
    text.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '.' || c == '-' {
                c
            } else {
                '_'
            }
        })
        .collect()
}

/// Each part's reply, in order, until a part holds no sound.
fn hear_parts(path: &Path, hearer: &Hearer) -> Result<Vec<Value>, String> {
    let dir = tempfile::tempdir().map_err(|e| format!("a folder for its sound: {e}"))?;
    let wav = dir.path().join("part.wav");
    let speakers = tells_speakers(hearer);
    let mut out = Vec::new();
    for i in 0.. {
        let status = Command::new("ffmpeg")
            .args(["-nostdin", "-v", "error", "-y", "-ss"])
            .arg((i * PART_SECONDS).to_string())
            .arg("-t")
            .arg(PART_SECONDS.to_string())
            .arg("-i")
            .arg(path)
            .args([
                "-vn",
                "-ac",
                "1",
                "-ar",
                "16000",
                "-c:a",
                "pcm_s16le",
                "-f",
                "wav",
            ])
            .arg(&wav)
            .output();
        let output = match status {
            Ok(o) => o,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                return Err(
                    "ffmpeg is not installed (it takes the sound out of a sound or \
                            video file for the speech model); install it and read the folder \
                            again"
                        .into(),
                );
            }
            Err(e) => return Err(format!("ffmpeg could not be started: {e}")),
        };
        if !output.status.success() {
            let said = String::from_utf8_lossy(&output.stderr);
            let said = said.trim();
            if i == 0 {
                return Err(format!(
                    "ffmpeg found no sound it could read in it ({said})"
                ));
            }
            break;
        }
        // A WAV header is 44 bytes; less than half a second of sound after
        // it is the end of the file.
        let len = std::fs::metadata(&wav).map(|m| m.len()).unwrap_or(0);
        if len < 44 + 16_000 {
            if i == 0 {
                return Err("it holds no sound".into());
            }
            break;
        }
        let bytes = std::fs::read(&wav).map_err(|e| format!("reading its sound: {e}"))?;
        out.push(transcribe(hearer, bytes, speakers)?);
        // The next part is asked for even after one that looks short: ffmpeg
        // cut a ten-minute part of a 31-minute video 0.02 s short, and
        // stopping there left 21 minutes unheard (2026-12-22). A part past
        // the end comes back empty, which ends it.
    }
    Ok(out)
}

/// The URL of a route under the server, whether `base_url` ends in `/v1`
/// or not.
fn route(base: &str, path: &str) -> String {
    let base = base.trim_end_matches('/');
    let base = base.strip_suffix("/v1").unwrap_or(base);
    format!("{base}/v1/{path}")
}

/// Run `fut` to its end on a runtime of its own, on a thread of its own: the
/// reader is called from inside the install's runtime, where blocking on
/// it would panic.
fn run<T: Send + 'static>(
    fut: impl std::future::Future<Output = T> + Send + 'static,
) -> Result<T, String> {
    std::thread::spawn(move || {
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map(|rt| rt.block_on(fut))
            .map_err(|e| format!("a runtime for the speech model: {e}"))
    })
    .join()
    .map_err(|_| "the thread that asked the speech model panicked".to_string())?
}

/// Whether the server says this model tells who spoke.
fn tells_speakers(hearer: &Hearer) -> bool {
    let url = route(&hearer.base_url, "models");
    let (key, model) = (hearer.key.clone(), hearer.model.clone());
    run(async move {
        let mut req = reqwest::Client::new()
            .get(url)
            .timeout(std::time::Duration::from_secs(20));
        if let Some(k) = key {
            req = req.bearer_auth(k);
        }
        let Ok(resp) = req.send().await else {
            return false;
        };
        let Ok(v) = resp.json::<Value>().await else {
            return false;
        };
        v["data"].as_array().is_some_and(|models| {
            models.iter().any(|m| {
                m["id"].as_str() == Some(model.as_str())
                    && m["speaker_diarization"].as_bool() == Some(true)
            })
        })
    })
    .unwrap_or(false)
}

/// One part's reply.
fn transcribe(hearer: &Hearer, wav: Vec<u8>, speakers: bool) -> Result<Value, String> {
    let url = route(&hearer.base_url, "audio/transcriptions");
    let boundary = format!("ceek-{:016x}", rand_u64());
    let mut body = Vec::with_capacity(wav.len() + 1024);
    let mut field = |name: &str, value: &str| {
        body.extend_from_slice(
            format!(
                "--{boundary}\r\nContent-Disposition: form-data; name=\"{name}\"\r\n\r\n{value}\r\n"
            )
            .as_bytes(),
        );
    };
    field("model", &hearer.model);
    field("response_format", "verbose_json");
    field("timestamp_granularities[]", "segment");
    if speakers {
        field("diarization", "true");
    }
    body.extend_from_slice(
        format!(
            "--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; \
             filename=\"part.wav\"\r\nContent-Type: audio/wav\r\n\r\n"
        )
        .as_bytes(),
    );
    body.extend_from_slice(&wav);
    body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
    let key = hearer.key.clone();
    let shown = url.clone();
    let model = hearer.model.clone();
    run(async move {
        let mut req = reqwest::Client::new()
            .post(&url)
            .timeout(PART_TIMEOUT)
            .header(
                "content-type",
                format!("multipart/form-data; boundary={boundary}"),
            )
            .body(body);
        if let Some(k) = key {
            req = req.bearer_auth(k);
        }
        let resp = req
            .send()
            .await
            .map_err(|e| format!("the speech model at {shown} did not answer ({e})"))?;
        let status = resp.status();
        let text = resp
            .text()
            .await
            .map_err(|e| format!("the speech model's answer could not be read ({e})"))?;
        if !status.is_success() {
            let said: String = text.chars().take(300).collect();
            return Err(format!(
                "the speech model `{model}` at {shown} refused it ({status}): {said}"
            ));
        }
        serde_json::from_str::<Value>(&text)
            .map_err(|e| format!("the speech model's answer is not JSON ({e})"))
    })?
}

fn rand_u64() -> u64 {
    use std::hash::{BuildHasher as _, Hasher as _};
    let mut h = std::collections::hash_map::RandomState::new().build_hasher();
    h.write_u128(
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or_default(),
    );
    h.finish()
}

/// A stretch of speech: when it starts, in seconds from the file's start,
/// who said it when the server said, and its words.
#[derive(Debug, Clone, PartialEq)]
struct Piece {
    start: f64,
    end: f64,
    speaker: Option<i64>,
    text: String,
}

/// Each reply's words, or segments, or text, as pieces timed from the
/// start of the file. A part's speakers are numbered by its own reply;
/// they are told apart across parts by the part they are in.
fn pieces(replies: &[Value]) -> Vec<Piece> {
    let mut out = Vec::new();
    for (i, reply) in replies.iter().enumerate() {
        let offset = (i as u64 * PART_SECONDS) as f64;
        let num = |v: &Value, k: &str| v[k].as_f64();
        let speaker = |v: &Value| v["speaker"].as_i64().map(|s| s + 1000 * i as i64);
        if let Some(words) = reply["words"].as_array().filter(|w| !w.is_empty()) {
            for w in words {
                let text = w["word"]
                    .as_str()
                    .or(w["text"].as_str())
                    .unwrap_or_default();
                out.push(Piece {
                    start: offset + num(w, "start").unwrap_or(0.0),
                    end: offset + num(w, "end").unwrap_or(0.0),
                    speaker: speaker(w),
                    text: text.trim().to_string(),
                });
            }
        } else if let Some(segments) = reply["segments"].as_array().filter(|s| !s.is_empty()) {
            for s in segments {
                out.push(Piece {
                    start: offset + num(s, "start").unwrap_or(0.0),
                    end: offset + num(s, "end").unwrap_or(0.0),
                    speaker: speaker(s),
                    text: s["text"].as_str().unwrap_or_default().trim().to_string(),
                });
            }
        } else if let Some(text) = reply["text"].as_str() {
            out.push(Piece {
                start: offset,
                end: offset + num(reply, "duration").unwrap_or(0.0),
                speaker: None,
                text: text.trim().to_string(),
            });
        }
    }
    out.retain(|p| !p.text.is_empty());
    out
}

/// Pieces joined into paragraphs: a new one at a change of speaker, at a
/// sentence's end after [`PARAGRAPH`] seconds, at a pause after
/// [`AFTER_PAUSE`], and at [`LONGEST`].
fn paragraphs(pieces: &[Piece]) -> Vec<Piece> {
    let mut out: Vec<Piece> = Vec::new();
    for p in pieces {
        let next = match out.last() {
            None => true,
            Some(cur) => {
                let long = p.start - cur.start;
                let ended = cur.text.ends_with(['.', '?', '!']);
                p.speaker != cur.speaker
                    || (ended && long >= PARAGRAPH)
                    || (p.start - cur.end >= PAUSE && long >= AFTER_PAUSE)
                    || long >= LONGEST
            }
        };
        if next {
            out.push(p.clone());
        } else if let Some(cur) = out.last_mut() {
            cur.text.push(' ');
            cur.text.push_str(&p.text);
            cur.end = p.end;
        }
    }
    out
}

/// `m:ss`, or `h:mm:ss` from an hour.
fn clock(seconds: f64) -> String {
    let s = seconds.max(0.0) as u64;
    if s >= 3600 {
        format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
    } else {
        format!("{}:{:02}", s / 60, s % 60)
    }
}

/// What a file says of itself.
#[derive(Debug, Default, PartialEq)]
struct About {
    title: Option<String>,
    by: Option<String>,
    date: Option<String>,
    from: Option<String>,
    length: Option<f64>,
    description: Option<String>,
    /// Each chapter's start, in seconds, and title.
    chapters: Vec<(f64, String)>,
}

impl About {
    fn of(path: &Path) -> About {
        Self::fetched(path).unwrap_or_else(|| Self::tagged(path))
    }

    /// yt-dlp's account of the page a file was fetched from, which `add`
    /// keeps beside it as `.about/<name>.info.json`.
    fn fetched(path: &Path) -> Option<About> {
        let stem = path.file_stem()?.to_string_lossy().into_owned();
        let at: PathBuf = path
            .parent()?
            .join(".about")
            .join(format!("{stem}.info.json"));
        let v: Value = serde_json::from_slice(&std::fs::read(at).ok()?).ok()?;
        Some(About::from_info(&v))
    }

    fn from_info(v: &Value) -> About {
        let s = |k: &str| {
            v[k].as_str()
                .map(str::trim)
                .filter(|t| !t.is_empty())
                .map(str::to_string)
        };
        let date = s("upload_date").map(|d| match d.len() {
            8 if d.chars().all(|c| c.is_ascii_digit()) => {
                format!("{}-{}-{}", &d[..4], &d[4..6], &d[6..])
            }
            _ => d,
        });
        let chapters = v["chapters"]
            .as_array()
            .map(|cs| {
                cs.iter()
                    .filter_map(|c| {
                        Some((
                            c["start_time"].as_f64()?,
                            c["title"].as_str()?.trim().to_string(),
                        ))
                    })
                    .collect()
            })
            .unwrap_or_default();
        About {
            title: s("title"),
            by: s("channel").or_else(|| s("uploader")),
            date,
            from: s("webpage_url"),
            length: v["duration"].as_f64(),
            description: s("description"),
            chapters,
        }
    }

    /// The container's own tags, by ffprobe, when it is installed.
    fn tagged(path: &Path) -> About {
        let Ok(out) = Command::new("ffprobe")
            .args([
                "-v",
                "error",
                "-show_entries",
                "format=duration:format_tags",
                "-of",
                "json",
            ])
            .arg(path)
            .output()
        else {
            return About::default();
        };
        let v: Value = serde_json::from_slice(&out.stdout).unwrap_or_default();
        let tags = &v["format"]["tags"];
        let tag = |names: &[&str]| {
            tags.as_object().and_then(|t| {
                t.iter()
                    .find(|(k, _)| names.contains(&k.to_ascii_lowercase().as_str()))
                    .and_then(|(_, v)| v.as_str())
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_string)
            })
        };
        About {
            title: tag(&["title"]),
            by: tag(&["artist", "album_artist", "author"]),
            date: tag(&["date", "creation_time"]),
            from: tag(&["purl"]),
            length: v["format"]["duration"]
                .as_str()
                .and_then(|d| d.parse().ok()),
            description: tag(&["description", "comment", "synopsis"]),
            chapters: Vec::new(),
        }
    }
}

/// The document: what the file says of itself, how its words were heard,
/// then a paragraph a stretch of speech, each starting with its time.
fn render(about: &About, model: &str, pieces: &[Piece], parts: usize) -> String {
    let mut out = String::new();
    let mut line = |label: &str, value: &Option<String>| {
        if let Some(v) = value {
            out.push_str(&format!("{label}: {v}\n"));
        }
    };
    line("Title", &about.title);
    line("By", &about.by);
    line("Date", &about.date);
    line("From", &about.from);
    line("Length", &about.length.map(clock));
    let paras = paragraphs(pieces);
    let mut speakers: Vec<i64> = Vec::new();
    for p in &paras {
        if let Some(s) = p.speaker {
            if !speakers.contains(&s) {
                speakers.push(s);
            }
        }
    }
    let named = speakers.len() > 1;
    out.push_str(&format!(
        "The words below were heard by the speech model {model}; each paragraph starts with \
         its time from the start of the recording."
    ));
    if named {
        out.push_str(
            " Speakers are numbered in the order they first speak, as the model told them apart.",
        );
        if parts > 1 {
            out.push_str(&format!(
                " The model heard the recording {} minutes at a time, so one person may have a \
                 new number after each of those times.",
                PART_SECONDS / 60
            ));
        }
    }
    out.push_str("\n\n");
    if let Some(d) = &about.description {
        out.push_str("Description, as it was published with the recording:\n");
        out.push_str(d);
        out.push_str("\n\n");
    }
    let mut chapters = about.chapters.iter().peekable();
    for p in &paras {
        while let Some((at, title)) = chapters.next_if(|(at, _)| *at <= p.start + 0.5) {
            out.push_str(&format!("[{}] Chapter: {title}\n\n", clock(*at)));
        }
        let who = match p.speaker {
            Some(s) if named => {
                let n = speakers.iter().position(|x| *x == s).unwrap_or(0) + 1;
                format!("Speaker {n}: ")
            }
            _ => String::new(),
        };
        out.push_str(&format!("[{}] {who}{}\n\n", clock(p.start), p.text));
    }
    for (at, title) in chapters {
        out.push_str(&format!("[{}] Chapter: {title}\n\n", clock(*at)));
    }
    out.truncate(out.trim_end().len());
    out.push('\n');
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn word(start: f64, end: f64, speaker: i64, w: &str) -> Value {
        json!({ "start": start, "end": end, "speaker": speaker, "word": w })
    }

    #[test]
    fn timed_words_become_paragraphs_with_their_times_and_speakers() {
        let first = json!({ "words": [
            word(1.0, 1.4, 0, "Good"), word(1.4, 1.9, 0, "morning."),
            word(2.0, 2.5, 1, "Thanks"), word(2.5, 3.0, 1, "for"), word(3.0, 3.5, 1, "coming."),
        ]});
        // The second part's times are from its own start, ten minutes in.
        let second = json!({ "words": [ word(4.0, 4.5, 0, "Goodbye.") ] });
        let text = render(
            &About {
                title: Some("A visit".into()),
                length: Some(605.0),
                ..About::default()
            },
            "a-model",
            &pieces(&[first, second]),
            2,
        );
        assert!(text.starts_with("Title: A visit\nLength: 10:05\nThe words below were heard by the speech model a-model;"), "{text}");
        assert!(
            text.contains("one person may have a new number after each of those times"),
            "{text}"
        );
        assert!(
            text.ends_with(
                "[0:01] Speaker 1: Good morning.\n\n[0:02] Speaker 2: Thanks for coming.\n\n\
                 [10:04] Speaker 3: Goodbye.\n"
            ),
            "{text}"
        );
    }

    #[test]
    fn one_speaker_is_not_named_and_long_speech_is_cut_at_a_sentence_end() {
        let mut words = Vec::new();
        for i in 0..60 {
            let t = i as f64;
            let w = if i == 49 { "end." } else { "word" };
            words.push(word(t, t + 0.5, 0, w));
        }
        let text = render(
            &About::default(),
            "m",
            &pieces(&[json!({ "words": words })]),
            1,
        );
        let paras: Vec<&str> = text.split("\n\n").skip(1).collect();
        assert_eq!(paras.len(), 2, "{text}");
        assert!(paras[0].starts_with("[0:00] word word"), "{text}");
        assert!(paras[0].ends_with("end."), "{text}");
        assert!(paras[1].starts_with("[0:50] word"), "{text}");
        assert!(!text.contains("Speaker"), "{text}");
    }

    #[test]
    fn segments_or_bare_text_are_read_when_there_are_no_words() {
        let segs = json!({ "segments": [
            { "start": 0.0, "end": 4.0, "text": " The well is dry." },
            { "start": 70.0, "end": 72.0, "text": " We dig in June." },
        ]});
        let text = render(&About::default(), "m", &pieces(&[segs]), 1);
        assert!(
            text.ends_with("[0:00] The well is dry.\n\n[1:10] We dig in June.\n"),
            "{text}"
        );
        let bare = render(
            &About::default(),
            "m",
            &pieces(&[json!({ "text": "Hello there." })]),
            1,
        );
        assert!(bare.ends_with("[0:00] Hello there.\n"), "{bare}");
        assert!(pieces(&[json!({ "text": "" })]).is_empty());
    }

    #[test]
    fn a_fetched_pages_account_goes_first_with_its_chapters_in_place() {
        let about = About::from_info(&json!({
            "title": "Digging a well", "channel": "Ada Lunde", "upload_date": "20240507",
            "webpage_url": "https://example.org/v/1", "duration": 130.0,
            "description": "How we dug it.",
            "chapters": [ { "start_time": 0.0, "title": "Start" }, { "start_time": 60.0, "title": "Water" } ],
        }));
        let segs = json!({ "segments": [
            { "start": 1.0, "end": 4.0, "text": "We began." },
            { "start": 61.0, "end": 64.0, "text": "Water came." },
        ]});
        let text = render(&about, "m", &pieces(&[segs]), 1);
        assert!(text.starts_with(
            "Title: Digging a well\nBy: Ada Lunde\nDate: 2024-05-07\nFrom: https://example.org/v/1\nLength: 2:10\n"
        ), "{text}");
        assert!(text.contains("Description, as it was published with the recording:\nHow we dug it.\n\n[0:00] Chapter: Start\n\n[0:01] We began.\n\n[1:00] Chapter: Water\n\n[1:01] Water came.\n"), "{text}");
    }

    #[test]
    fn a_route_is_under_v1_whether_the_base_names_it_or_not() {
        assert_eq!(route("http://h:1", "models"), "http://h:1/v1/models");
        assert_eq!(
            route("http://h:1/v1/", "audio/transcriptions"),
            "http://h:1/v1/audio/transcriptions"
        );
        assert_eq!(clock(3725.0), "1:02:05");
    }
}
