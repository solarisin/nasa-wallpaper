/*
   Copyright 2019-2026 David Población Criado

   Licensed under the Apache License, Version 2.0 (the "License");
   you may not use this file except in compliance with the License.
   You may obtain a copy of the License at

       https://www.apache.org/licenses/LICENSE-2.0

   Unless required by applicable law or agreed to in writing, software
   distributed under the License is distributed on an "AS IS" BASIS,
   WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
   See the License for the specific language governing permissions and
   limitations under the License.
*/

extern crate chrono;
extern crate chrono_tz;
extern crate clap;
extern crate colored;
extern crate json;
extern crate rand;
extern crate reqwest;
extern crate wallpaper;

#[macro_use]
extern crate serde_derive;

mod schedule;

use chrono::prelude::*;
use chrono_tz::Tz;
use chrono_tz::US::Eastern;
use clap::{builder::PossibleValue, Arg, Command, ValueEnum};
use colored::*;
use rand::RngExt;
use std::borrow::Cow;
use std::error::Error;
use std::ffi::{OsStr, OsString};
use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};
use std::process;

const LICENSE_TEXT: &str = r#"
   Copyright 2019-2026 David Población Criado

   Licensed under the Apache License, Version 2.0 (the 'License');
   you may not use this file except in compliance with the License.
   You may obtain a copy of the License at

       https://www.apache.org/licenses/LICENSE-2.0

   Unless required by applicable law or agreed to in writing, software
   distributed under the License is distributed on an "AS IS" BASIS,
   WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
"#;

const VERSION: &str = env!("CARGO_PKG_VERSION");
const MSG_DONE: &str = "Done";
const MSG_CHANGING: &str = "Changing wallpaper...";
const NASA_IMAGE_API_URL: &str = "https://images-api.nasa.gov/search";
const NASA_IMAGE_PAGE_SIZE: usize = 100;
const NASA_IMAGE_MAX_PAGE: usize = 100;

type WallpaperResult<T> = Result<T, Box<dyn Error>>;

#[derive(Clone, Debug)]
pub enum Mode {
    Center,
    Crop,
    Fit,
    Span,
    Stretch,
    Tile,
}

impl Mode {
    pub fn possible_values() -> impl Iterator<Item = PossibleValue> {
        Self::value_variants()
            .iter()
            .filter_map(ValueEnum::to_possible_value)
    }
}

impl std::fmt::Display for Mode {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.to_possible_value()
            .expect("no values are skipped")
            .get_name()
            .fmt(f)
    }
}

impl std::str::FromStr for Mode {
    type Err = String;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        for variant in Self::value_variants() {
            if variant.to_possible_value().unwrap().matches(s, false) {
                return Ok(variant.clone());
            }
        }
        Err(format!("invalid variant: {s}"))
    }
}

impl ValueEnum for Mode {
    fn value_variants<'a>() -> &'a [Self] {
        &[Self::Center,
            Self::Crop,
            Self::Fit,
            Self::Span,
            Self::Stretch,
            Self::Tile,]
    }
    fn to_possible_value(&self) -> Option<PossibleValue> {
        Some(match self {
            Self::Center => PossibleValue::new("center").alias("Center"),
            Self::Crop => PossibleValue::new("crop").alias("Crop"),
            Self::Fit => PossibleValue::new("fit").alias("Fit"),
            Self::Span => PossibleValue::new("span").alias("Span"),
            Self::Stretch => PossibleValue::new("stretch").alias("Stretch"),
            Self::Tile => PossibleValue::new("tile").alias("Tile"),
        })
    }
}

fn conv_mode(mode: &Mode) -> wallpaper::Mode {
    match mode {
        Mode::Center => {wallpaper::Mode::Center},
        Mode::Crop => {wallpaper::Mode::Crop},
        Mode::Fit => {wallpaper::Mode::Fit},
        Mode::Span => {wallpaper::Mode::Span},
        Mode::Stretch => {wallpaper::Mode::Stretch},
        Mode::Tile => {wallpaper::Mode::Tile},        
    }
}

#[derive(Deserialize)]
struct Apod {
    #[serde(default)]
    copyright: Option<String>,
    #[serde(default)]
    credit: Option<String>,
    date: String,
    explanation: String,
    #[serde(default, rename = "hdurl")]
    image_url: Option<String>,
    media_type: String,
    title: String,
    #[serde(rename = "url")]
    page_url: String,
}

impl fmt::Display for Apod {
    /// Formats an [`Apod`] instance for terminal output.
    ///
    /// This is the text shown by `println!("{apod}")`.
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(
            f,
            "Title: {}\nDate: {}\nExplanation: {}\nCopyright: {}",
            self.title.bold().italic(),
            self.date.italic(),
            self.explanation,
            self.copyright.as_deref().unwrap_or("")
        )
    }
}

#[derive(Debug, Deserialize)]
struct NasaImage {
    nasa_id: String,
    title: String,
    center: String,
    description: String,
    date: String,
    url: String,
}

impl fmt::Display for NasaImage {
    /// Formats a [`NasaImage`] instance for terminal output.
    ///
    /// This is the text shown by `println!("{nasa_image}")`.
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(
            f,
            "Title: {}\nDate: {}\nExplanation: {}\nCenter: {}\nNASA id: {}",
            self.title.bold().italic(),
            self.date.italic(),
            self.description,
            self.center,
            self.nasa_id
        )
    }
}

/// Fetches a single APOD Basic entry for a validated calendar date.
fn get_apod(date: &str) -> WallpaperResult<Apod> {
    get_apod_from(date, "https://science.nasa.gov/wp-json/wp/v2/apod-basic")
}

fn parse_apod_date(date: &str) -> WallpaperResult<NaiveDate> {
    if date.len() != 10 || !date.bytes().enumerate().all(|(index, byte)| {
        if index == 4 || index == 7 { byte == b'-' } else { byte.is_ascii_digit() }
    }) {
        return Err(format!("Invalid APOD date '{date}': expected YYYY-MM-DD").into());
    }
    NaiveDate::parse_from_str(date, "%Y-%m-%d")
        .map_err(|_| format!("Invalid APOD date '{date}': expected a calendar date YYYY-MM-DD").into())
}

/// The private request boundary also allows deterministic local HTTP tests.
fn get_apod_from(date: &str, base_url: &str) -> WallpaperResult<Apod> {
    let requested = parse_apod_date(date)?;
    let request_url = format!("{}/{}", base_url.trim_end_matches('/'), requested.format("%y%m%d"));
    let response = reqwest::blocking::get(&request_url)
        .map_err(|err| format!("APOD request failed: {err}"))?;
    let status = response.status();
    if status == reqwest::StatusCode::NOT_FOUND {
        return Err(format!("No APOD has been published for {date} yet.").into());
    }
    if !status.is_success() {
        let body = response.text()
            .map_err(|err| format!("APOD HTTP {status}: could not read response: {err}"))?;
        let detail = match json::parse(&body) {
            Ok(error) if error["message"].as_str().is_some() => {
                let message = render_apod_text(error["message"].as_str().unwrap())?;
                match error["code"].as_str() {
                    Some(code) => format!("{code}: {message}"),
                    None => message,
                }
            }
            _ => body.trim().to_owned(),
        };
        return Err(format!("APOD HTTP {status} for {date}: {detail}").into());
    }
    let mut apod = response.json::<Apod>()
        .map_err(|err| format!("Invalid APOD response for {date}: {err}"))?;
    if apod.date != date {
        return Err(format!("APOD date mismatch: requested {date}, returned {}", apod.date).into());
    }
    apod.title = render_apod_text(&apod.title)?;
    apod.explanation = remove_metadata_label(render_apod_text(&apod.explanation)?, &["Explanation:"]);
    let copyright = remove_metadata_label(
        render_apod_text(apod.copyright.as_deref().unwrap_or(""))?,
        &["Image Credit & Copyright:", "Image Credit:", "Credit:", "Copyright:"],
    );
    let attribution = if copyright.is_empty() {
        render_apod_text(apod.credit.as_deref().unwrap_or(""))?
    } else {
        copyright
    };
    apod.copyright = Some(remove_metadata_label(attribution, &["Image Credit & Copyright:", "Image Credit:", "Credit:", "Copyright:"]));
    Ok(apod)
}

fn render_apod_text(html: &str) -> WallpaperResult<String> {
    html2text::config::with_decorator(html2text::render::TrivialDecorator::new())
        .string_from_read(html.as_bytes(), 100)
        .map(|mut text| {
            text.truncate(text.trim_end().len());
            let leading = text.len() - text.trim_start().len();
            text.drain(..leading);
            text
        })
        .map_err(|err| format!("Could not render APOD metadata: {err}").into())
}

fn remove_metadata_label(mut text: String, labels: &[&str]) -> String {
    for label in labels {
        if let Some(rest) = text.strip_prefix(label) {
            let leading = text.len() - rest.trim_start().len();
            text.drain(..leading);
            return text;
        }
    }
    text
}

/// Selects only eligible images; default downloads borrow the exact API URL.
fn apod_image_url(apod: &Apod, low: bool) -> WallpaperResult<Option<Cow<'_, str>>> {
    if apod.media_type != "image" {
        return Ok(None);
    }
    let image_url = apod.image_url.as_deref().filter(|url| !url.trim().is_empty())
        .ok_or_else(|| format!("APOD image unavailable for {}. Article: {}", apod.date, apod.page_url))?;
    if !low {
        return Ok(Some(Cow::Borrowed(image_url)));
    }
    let unavailable = || format!("Low-resolution rendition unavailable for {}. Article: {}", apod.date, apod.page_url);
    let mut url = reqwest::Url::parse(image_url).map_err(|_| unavailable())?;
    if url.scheme() != "https" || url.host_str() != Some("assets.science.nasa.gov")
        || !url.username().is_empty() || url.password().is_some() || url.port().is_some()
    {
        return Err(unavailable().into());
    }
    let path = url.path();
    if let Some(asset) = path.strip_prefix("/content/dam/").filter(|asset| !asset.is_empty()) {
        let path = format!("/dynamicimage/assets/{asset}");
        url.set_path(&path);
    } else if !path.strip_prefix("/dynamicimage/assets/").is_some_and(|asset| !asset.is_empty()) {
        return Err(unavailable().into());
    }
    let mut width = false;
    let mut height = false;
    let mut pairs = Vec::new();
    for (name, value) in url.query_pairs() {
        let value = match name.as_ref() {
            "w" | "h" => {
                let dimension = if !value.is_empty() && value.bytes().all(|byte| byte.is_ascii_digit()) {
                    value.parse::<u32>().ok().filter(|dimension| *dimension > 0)
                } else {
                    None
                }.ok_or_else(unavailable)?;
                let seen = if name == "w" { &mut width } else { &mut height };
                if *seen { return Err(unavailable().into()); }
                *seen = true;
                dimension.min(1280).to_string()
            }
            "fit" => continue,
            _ => value.into_owned(),
        };
        pairs.push((name.into_owned(), value));
    }
    if !width || !height {
        return Err(unavailable().into());
    }
    url.query_pairs_mut().clear().extend_pairs(pairs).append_pair("fit", "clip");
    Ok(Some(Cow::Owned(url.into())))
}

/// Returns the last available page; NASA pages start at 1 and stop at 100.
fn last_nasa_image_page(num_hits: usize) -> usize {
    num_hits
        .div_ceil(NASA_IMAGE_PAGE_SIZE)
        .clamp(1, NASA_IMAGE_MAX_PAGE)
}

/// Fetches NASA Image Library JSON, preserving the API's error reason.
fn fetch_nasa_image_json(url: &str) -> WallpaperResult<json::JsonValue> {
    let response = reqwest::blocking::get(url)?;
    let status = response.status();
    let body = response.text()?;
    if !status.is_success() {
        let reason = json::parse(&body)
            .ok()
            .and_then(|error| error["reason"].as_str().map(str::to_owned));
        let message = match reason {
            Some(reason) => format!("NASA Image API error ({}): {reason}", status.as_u16()),
            None => format!("NASA Image API error ({status})"),
        };
        return Err(message.into());
    }
    json::parse(&body)
        .map_err(|error| format!("Invalid NASA Image API response: {error}").into())
}

/// Fetches a random image from the NASA Image and Video Library.
///
/// # Arguments
/// - `base_url`: Search endpoint; injectable for local HTTP tests.
/// - `q`: Free text search terms.
/// - `center`: NASA center which published the media.
/// - `location`: Terms to search for in “Location” fields.
/// - `nasa_id`: The media asset’s NASA ID.
/// - `photographer`: The primary photographer’s name.
/// - `title`: Terms to search for in “Title” fields.
/// - `year_start`: Start year for results (`YYYY`).
/// - `year_end`: End year for results (`YYYY`).
///
/// # Errors
/// Returns an error if a request fails, the search yields no results or the
/// response does not have the expected shape.
#[allow(clippy::too_many_arguments)]
fn get_nasa_image(
    base_url: &str,
    q: &str,
    center: &str,
    location: &str,
    nasa_id: &str,
    photographer: &str,
    title: &str,
    year_start: &str,
    year_end: &str,
) -> WallpaperResult<NasaImage> {
    let mut request_url = reqwest::Url::parse(base_url)
        .map_err(|err| format!("Invalid NASA Image API URL '{base_url}': {err}"))?;
    request_url
        .query_pairs_mut()
        .append_pair("media_type", "image")
        .append_pair("q", q)
        .append_pair("center", center)
        .append_pair("location", location)
        .append_pair("nasa_id", nasa_id)
        .append_pair("photographer", photographer)
        .append_pair("title", title)
        .append_pair("year_start", year_start)
        .append_pair("year_end", year_end);

    let search = fetch_nasa_image_json(request_url.as_str())?;
    let num_hits = search["collection"]["metadata"]["total_hits"]
        .as_usize()
        .ok_or("Unexpected NASA Image API response: missing total_hits")?;

    println!("Number of results: {num_hits}, {request_url}");
    if num_hits == 0 {
        return Err("Couldn't find the file you're looking for. Try another tag.".into());
    }

    let mut rng = rand::rng();
    let page = rng.random_range(1..=last_nasa_image_page(num_hits));
    let mut page_url = request_url.clone();
    page_url
        .query_pairs_mut()
        .append_pair("page", &page.to_string());
    let results = fetch_nasa_image_json(page_url.as_str())?;

    let items = &results["collection"]["items"];
    if !items.is_array() {
        return Err("Unexpected NASA Image API response: missing items".into());
    }
    if items.is_empty() {
        return Err(format!("The NASA Image API returned no items for page {page}").into());
    }
    // A page can contain fewer than 100 items, including the last page.
    let item = &items[rng.random_range(0..items.len())];
    let data = &item["data"][0];
    let collection_url = item["href"]
        .as_str()
        .ok_or("Unexpected NASA Image API response: missing href")?;
    let collection = fetch_nasa_image_json(collection_url)?;
    let url = collection[0]
        .as_str()
        .ok_or("The selected NASA image has no files")?
        .to_owned();

    // Missing display-only metadata does not make an image unusable.
    let field = |name: &str| data[name].as_str().unwrap_or_default().to_owned();
    Ok(NasaImage {
        nasa_id: field("nasa_id"),
        title: field("title"),
        center: field("center"),
        description: field("description"),
        date: field("date_created").chars().take(10).collect(),
        url,
    })
}

/// Returns the platform-appropriate cache directory for downloaded wallpapers.
fn wallpaper_cache_dir() -> PathBuf {
    #[cfg(target_os = "windows")]
    {
        if let Some(local_app_data) = std::env::var_os("LOCALAPPDATA").filter(|v| !v.is_empty()) {
            return PathBuf::from(local_app_data)
                .join("nasa-wallpaper")
                .join("cache");
        }
    }
    #[cfg(target_os = "macos")]
    {
        if let Some(home) = std::env::var_os("HOME").filter(|v| !v.is_empty()) {
            return PathBuf::from(home)
                .join("Library")
                .join("Caches")
                .join("nasa-wallpaper");
        }
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        if let Some(xdg) = std::env::var_os("XDG_CACHE_HOME").filter(|v| !v.is_empty()) {
            return PathBuf::from(xdg).join("nasa-wallpaper");
        }
        if let Some(home) = std::env::var_os("HOME").filter(|v| !v.is_empty()) {
            return PathBuf::from(home)
                .join(".cache")
                .join("nasa-wallpaper");
        }
    }
    std::env::temp_dir().join("nasa-wallpaper")
}

fn percent_decode_lossy(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let (Some(hi), Some(lo)) = (hex_value(bytes[i + 1]), hex_value(bytes[i + 2])) {
                out.push((hi << 4) | lo);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn hex_value(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

fn extension_from_content_type(content_type: Option<&str>) -> Option<&'static str> {
    let mime = content_type?.split(';').next()?.trim().to_ascii_lowercase();
    match mime.as_str() {
        "image/jpeg" | "image/jpg" => Some("jpg"),
        "image/png" => Some("png"),
        "image/bmp" | "image/x-ms-bmp" => Some("bmp"),
        "image/webp" => Some("webp"),
        "image/gif" => Some("gif"),
        "image/tiff" => Some("tiff"),
        _ => None,
    }
}

fn normalize_image_extension(ext: &str) -> Option<String> {
    let lower = ext.to_ascii_lowercase();
    match lower.as_str() {
        "jpg" | "jpeg" | "png" | "bmp" | "webp" | "gif" | "tif" | "tiff" => Some(lower),
        _ => None,
    }
}

fn is_windows_reserved_name(name: &str) -> bool {
    let base = name.split('.').next().unwrap_or(name);
    matches!(
        base.to_ascii_uppercase().as_str(),
        "CON"
            | "PRN"
            | "AUX"
            | "NUL"
            | "COM1"
            | "COM2"
            | "COM3"
            | "COM4"
            | "COM5"
            | "COM6"
            | "COM7"
            | "COM8"
            | "COM9"
            | "LPT1"
            | "LPT2"
            | "LPT3"
            | "LPT4"
            | "LPT5"
            | "LPT6"
            | "LPT7"
            | "LPT8"
            | "LPT9"
    )
}

/// Builds a Windows-safe filename from an image URL and optional HTTP `Content-Type`.
fn sanitize_wallpaper_filename(image_url: &str, content_type: Option<&str>) -> String {
    const MAX_STEM_CHARS: usize = 120;

    let raw_segment = reqwest::Url::parse(image_url)
        .ok()
        .and_then(|url| {
            url.path_segments()
                .and_then(|mut segments| segments.rfind(|s| !s.is_empty()).map(str::to_owned))
        })
        .map(|segment| percent_decode_lossy(&segment))
        .unwrap_or_default();

    let (raw_stem, ext) = match raw_segment.rsplit_once('.') {
        Some((stem_part, ext_part)) => match normalize_image_extension(ext_part) {
            Some(valid_ext) => (stem_part, valid_ext),
            None => (
                raw_segment.as_str(),
                extension_from_content_type(content_type)
                    .unwrap_or("jpg")
                    .to_owned(),
            ),
        },
        None => (
            raw_segment.as_str(),
            extension_from_content_type(content_type)
                .unwrap_or("jpg")
                .to_owned(),
        ),
    };

    let sanitized: String = raw_stem
        .chars()
        .map(|c| {
            if matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*') || c.is_control() {
                '_'
            } else {
                c
            }
        })
        .collect();

    let mut stem: String = sanitized
        .trim_matches([' ', '.'])
        .chars()
        .take(MAX_STEM_CHARS)
        .collect();
    stem = stem.trim_end_matches([' ', '.']).to_owned();

    if stem.is_empty() {
        stem = "wallpaper".to_owned();
    } else if is_windows_reserved_name(&stem) {
        stem = format!("nasa_{stem}");
    }

    format!("{stem}.{ext}")
}

/// Downloads an image URL to a Windows-safe path inside `dir` using an atomic rename.
fn download_wallpaper_to_dir(image_url: &str, dir: &Path) -> WallpaperResult<PathBuf> {
    let response = reqwest::blocking::get(image_url)
        .map_err(|err| format!("Failed to download wallpaper: {err}"))?;
    let status = response.status();
    if !status.is_success() {
        return Err(format!("Failed to download wallpaper: HTTP {status}").into());
    }
    let content_type = response
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .map(str::to_owned);
    let bytes = response
        .bytes()
        .map_err(|err| format!("Failed to read wallpaper image bytes: {err}"))?;

    fs::create_dir_all(dir)?;
    let filename = sanitize_wallpaper_filename(image_url, content_type.as_deref());
    let target = dir.join(&filename);
    let unique: u64 = rand::rng().random();
    let tmp_path = dir.join(format!(".{filename}.{}.{unique:016x}.tmp", process::id()));

    fs::write(&tmp_path, &bytes)?;
    if let Err(err) = fs::rename(&tmp_path, &target) {
        let _ = fs::remove_file(&tmp_path);
        return Err(err.into());
    }
    Ok(target)
}

/// Downloads the selected image and applies the existing wallpaper mode.
fn set_wallpaper(image_url: &str, mode: &Mode) -> WallpaperResult<()> {
    let cache_dir = wallpaper_cache_dir();
    let path = download_wallpaper_to_dir(image_url, &cache_dir)?;
    let path_str = path
        .to_str()
        .ok_or_else(|| format!("Wallpaper cache path is not valid UTF-8: {}", path.display()))?;
    wallpaper::set_from_path(path_str)?;
    wallpaper::set_mode(conv_mode(mode))?;
    Ok(())
}

fn show_apod(apod: &Apod, info: bool, low: bool, mode: &Mode) -> WallpaperResult<()> {
    println!("{apod}");
    if apod.media_type != "image" {
        println!("{}", format!("This APOD is not an image. Article: {}", apod.page_url).yellow());
        return Ok(());
    }
    if info {
        return Ok(());
    }
    let image_url = apod_image_url(apod, low)?.expect("image media was checked");
    println!("{}", MSG_CHANGING.yellow());
    set_wallpaper(&image_url, mode)?;
    println!("{}", MSG_DONE.green());
    Ok(())
}

/// Prints the program license text to stdout.
fn print_license() {
    println!("{}", LICENSE_TEXT);
}

/// Returns today's date in US Eastern time (EST/EDT).
///
/// The APOD "day" is keyed off US Eastern time, so using this avoids fetching
/// "tomorrow" in other time zones.
fn get_today_est() -> (i32, u32, u32) {
    let est_now: DateTime<Tz> = Utc::now().with_timezone(&Eastern);
    (est_now.year(), est_now.month(), est_now.day())
}

/// Builds the CLI definition (commands/flags) for `nasa-wallpaper`.
fn cli() -> Command {
    Command::new("nasa-wallpaper")
        .version(VERSION)
        .author("David Población Criado")
        .about("Change desktop wallpaper with NASA images")
        .arg_required_else_help(true)
        .subcommand(
            Command::new("apod")
                .about("Get the APOD (Astronomical Picture of the Day)")
                .arg(Arg::new("date").short('d').long("date").value_name("DATE"))
                .arg(
                    Arg::new("low")
                        .short('l')
                        .long("low")
                        .help("Use the low definition image. It is faster than the HD photo")
                        .action(clap::ArgAction::SetTrue),
                )
                .arg(
                    Arg::new("info")
                        .short('i')
                        .long("info")
                        .help("Show the APOD information in terminal instead of setting it as wallpaper")
                        .action(clap::ArgAction::SetTrue),
                ),
        )
        .subcommand(
            Command::new("nasa_image")
                .about("Get a random image from the NASA Image Library (https://images.nasa.gov)")
                .arg(
                    Arg::new("query")
                        .short('q')
                        .long("query")
                        .value_name("Q")
                        .action(clap::ArgAction::Set)
                        .help("Free text search terms to compare to all indexed metadata"),
                )
                .arg(
                    Arg::new("center")
                        .short('c')
                        .long("center")
                        .value_name("CENTER")
                        .action(clap::ArgAction::Set)
                        .help("NASA center which published the media"),
                )
                .arg(
                    Arg::new("location")
                        .short('o')
                        .long("location")
                        .value_name("LOCATION")
                        .action(clap::ArgAction::Set)
                        .help("Terms to search for in “Location” fields"),
                )
                .arg(
                    Arg::new("nasa_id")
                        .short('i')
                        .long("nasa_id")
                        .value_name("NASA_ID")
                        .action(clap::ArgAction::Set)
                        .help("The media asset’s NASA ID"),
                )
                .arg(
                    Arg::new("photographer")
                        .short('p')
                        .long("photographer")
                        .alias("phtographer")
                        .value_name("PHOTOGRAPHER")
                        .action(clap::ArgAction::Set)
                        .help("The primary photographer’s name"),
                )
                .arg(
                    Arg::new("title")
                        .short('t')
                        .long("title")
                        .value_name("TITLE")
                        .action(clap::ArgAction::Set)
                        .help("Terms to search for in “Title” fields"),
                )
                .arg(
                    Arg::new("year_start")
                        .long("year_start")
                        .value_name("YEAR_START")
                        .action(clap::ArgAction::Set)
                        .help("The start year for results. Format: YYYY"),
                )
                .arg(
                    Arg::new("year_end")
                        .long("year_end")
                        .value_name("YEAR_END")
                        .action(clap::ArgAction::Set)
                        .help("The end year for results. Format: YYYY"),
                ),
        )
        .subcommand(Command::new("license").about("Print the license of this program"))
        .subcommand(schedule::command())
        .arg(
            Arg::new("mode")
                .short('m')
                .long("mode")
                .value_parser(clap::builder::EnumValueParser::<Mode>::new())
                .help("Sets the wallpaper display mode."),
        )
}

/// Normalizes arguments for backwards-compatible shorthand flags.
///
/// Converts legacy forms like `nasa-wallpaper -a ...` into
/// `nasa-wallpaper apod ...` and similarly `-n` to `nasa_image`.
fn normalize_args(mut args: Vec<OsString>) -> Vec<OsString> {
    // Backwards-compatible shorthand flags:
    // `nasa-wallpaper -a ...` => `nasa-wallpaper apod ...`
    // `nasa-wallpaper -n ...` => `nasa-wallpaper nasa_image ...`
    if args.len() >= 2 {
        if args[1] == OsStr::new("-a") {
            args[1] = OsString::from("apod");
        } else if args[1] == OsStr::new("-n") {
            args[1] = OsString::from("nasa_image");
        }
    }
    args
}

/// Program entry point.
///
/// Parses CLI arguments and dispatches to the chosen subcommand.
fn main() {
    let args = normalize_args(std::env::args_os().collect());
    let matches = cli().get_matches_from(args);
    let mode = matches.get_one::<Mode>("mode").unwrap_or(&Mode::Crop);

    match matches.subcommand() {
        Some(("apod", sub_matches)) => {
            let (year, month, day) = get_today_est();
            let today = format!("{year:04}-{month:02}-{day:02}");
            let date = sub_matches
                .get_one::<String>("date")
                .map(|s| s.as_str())
                .unwrap_or(&today);
            let low = sub_matches.get_flag("low");
            let info = sub_matches.get_flag("info");

            let result = get_apod(date)
                .and_then(|apod| show_apod(&apod, info, low, mode));
            if let Err(err) = result {
                eprintln!("{}", format!("Warning: {err}").yellow());
            }
        }
        Some(("nasa_image", sub_matches)) => {
            let q = sub_matches
                .get_one::<String>("query")
                .map(|s| s.as_str())
                .unwrap_or("");
            let center = sub_matches
                .get_one::<String>("center")
                .map(|s| s.as_str())
                .unwrap_or("");
            let location = sub_matches
                .get_one::<String>("location")
                .map(|s| s.as_str())
                .unwrap_or("");
            let nasa_id = sub_matches
                .get_one::<String>("nasa_id")
                .map(|s| s.as_str())
                .unwrap_or("");
            let photographer = sub_matches
                .get_one::<String>("photographer")
                .map(|s| s.as_str())
                .unwrap_or("");
            let title = sub_matches
                .get_one::<String>("title")
                .map(|s| s.as_str())
                .unwrap_or("");
            let year_start = sub_matches
                .get_one::<String>("year_start")
                .map(|s| s.as_str())
                .unwrap_or("1900");
            let (est_year, _, _) = get_today_est();
            let est_year_str = est_year.to_string();
            let year_end = sub_matches
                .get_one::<String>("year_end")
                .map(|s| s.as_str())
                .unwrap_or(&est_year_str);

            let nasa_image = match get_nasa_image(
                NASA_IMAGE_API_URL,
                q,
                center,
                location,
                nasa_id,
                photographer,
                title,
                year_start,
                year_end,
            ) {
                Ok(image) => image,
                Err(err) => {
                    eprintln!("{}", format!("Error: {err}").red());
                    process::exit(1);
                }
            };
            println!("{}", nasa_image);
            println!("{}", MSG_CHANGING.yellow());
            if let Err(err) = set_wallpaper(&nasa_image.url, mode) {
                eprintln!("{}", format!("Warning: {err}").yellow());
            } else {
                println!("{}", MSG_DONE.green());
            }
        }
        Some(("license", _)) => {
            print_license();
        }
        Some(("schedule", sub_matches)) => {
            if let Err(err) = schedule::dispatch(sub_matches, &cli()) {
                eprintln!("{}", format!("Error: {err}").red());
                process::exit(1);
            }
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::thread;

    const ASSET: &str = "https://assets.science.nasa.gov/dynamicimage/assets/science/Moon%20Trail.jpg?w=1824&h=1037&fit=crop&crop=faces%2Cfocalpoint";
    const ARTICLE: &str = "https://science.nasa.gov/apod/example/";

    fn payload(date: &str, media: &str, image: Option<&str>) -> String {
        let mut value = json::object! {
            date: date,
            media_type: media,
            title: "Moon &amp; <em>Stars</em>",
            explanation: "<p><strong>Explanation:</strong> First &amp; &#9733;.</p><p>Second<br>Third <a href=\"https://example.com/\">link</a>.</p>",
            copyright: null,
            credit: "<p>Credit: A &amp; B</p>",
            url: ARTICLE,
        };
        if let Some(image) = image {
            value["hdurl"] = image.into();
        }
        value.dump()
    }

    fn serve(status: &str, body: String) -> (String, thread::JoinHandle<String>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}/apod", listener.local_addr().unwrap());
        let status = status.to_owned();
        let handle = thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            stream.set_read_timeout(Some(std::time::Duration::from_secs(5))).unwrap();
            let mut request = Vec::new();
            let mut buffer = [0; 1024];
            while !request.windows(4).any(|bytes| bytes == b"\r\n\r\n") {
                let count = stream.read(&mut buffer).unwrap();
                assert!(count > 0);
                request.extend_from_slice(&buffer[..count]);
            }
            write!(stream, "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).unwrap();
            String::from_utf8(request).unwrap().lines().next().unwrap().to_owned()
        });
        (base, handle)
    }

    fn fetch(body: String) -> Apod {
        let (base, request) = serve("200 OK", body);
        let apod = get_apod_from("1999-03-27", &base).unwrap();
        assert_eq!(request.join().unwrap(), "GET /apod/990327 HTTP/1.1");
        apod
    }

    #[test]
    fn calendar_dates_reach_the_expected_single_date_routes() {
        for (date, route) in [
            ("1999-12-31", "991231"),
            ("2000-01-01", "000101"),
            ("2000-02-29", "000229"),
            ("2024-02-29", "240229"),
            ("1900-03-01", "000301"),
        ] {
            let (base, request) = serve("200 OK", payload(date, "image", Some(ASSET)));
            get_apod_from(date, &base).unwrap();
            assert_eq!(request.join().unwrap(), format!("GET /apod/{route} HTTP/1.1"));
        }
    }

    #[test]
    fn invalid_calendar_dates_fail_without_any_http_request() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        for date in ["1999-02-30", "1900-02-29", "2023-02-29", "2024-13-01", "2024-00-01", "2024-01-00", "2024-1-01", "24-01-01", "2024-01-01extra"] {
            assert!(get_apod_from(date, &base).is_err(), "{date}");
        }
        assert_eq!(listener.accept().unwrap_err().kind(), std::io::ErrorKind::WouldBlock);
    }

    #[test]
    fn full_date_identity_rejects_wrong_day_and_century() {
        for returned in ["1999-03-28", "2099-03-27"] {
            let (base, request) = serve("200 OK", payload(returned, "image", Some(ASSET)));
            let error = get_apod_from("1999-03-27", &base).err().unwrap().to_string();
            assert!(error.contains("1999-03-27") && error.contains(returned));
            request.join().unwrap();
        }
    }

    #[test]
    fn http_failures_keep_status_and_original_response_details() {
        let (base, request) = serve("503 Service Unavailable", "Upstream temporarily unavailable".to_owned());
        let error = get_apod_from("1999-03-27", &base).err().unwrap().to_string();
        assert!(error.contains("503 Service Unavailable") && error.contains("Upstream temporarily unavailable"), "{error}");
        request.join().unwrap();
        let (base, request) = serve("200 OK", "not valid JSON".to_owned());
        assert!(get_apod_from("1999-03-27", &base).is_err());
        request.join().unwrap();
    }

    #[test]
    fn missing_entries_report_a_plain_message() {
        let (base, request) = serve("404 Not Found", r#"{"code":"apod_basic_not_found","message":"APOD not found."}"#.to_owned());
        let error = get_apod_from("1999-03-27", &base).err().unwrap().to_string();
        assert_eq!(error, "No APOD has been published for 1999-03-27 yet.");
        request.join().unwrap();
    }

    #[test]
    fn default_selection_uses_exact_asset_not_article() {
        let apod = fetch(payload("1999-03-27", "image", Some(ASSET)));
        assert_eq!(apod_image_url(&apod, false).unwrap().as_deref(), Some(ASSET));
    }

    #[test]
    fn nonimage_entries_never_install_featured_stills() {
        for media in ["video", "iframe"] {
            for image in [None, Some(ASSET)] {
                let apod = fetch(payload("1999-03-27", media, image));
                assert!(apod_image_url(&apod, true).unwrap().is_none());
            }
        }
    }

    #[test]
    fn missing_null_and_empty_image_assets_fail_with_article_context() {
        let absent = payload("1999-03-27", "image", None);
        let mut null = json::parse(&absent).unwrap();
        null["hdurl"] = json::Null;
        for body in [absent, null.dump(), payload("1999-03-27", "image", Some("")), payload("1999-03-27", "image", Some("  "))] {
            let apod = fetch(body);
            let error = apod_image_url(&apod, false).unwrap_err().to_string();
            assert!(error.contains(ARTICLE));
        }
    }

    #[test]
    fn low_renditions_cap_both_families_preserving_encoded_paths_and_parameters() {
        for prefix in ["dynamicimage/assets", "content/dam"] {
            let image = format!("https://assets.science.nasa.gov/{prefix}/science/Moon%20Trail%2BStars.jpg?w=1824&h=1037&fit=crop&crop=faces%2Cfocalpoint&token=a%2Bb");
            let apod = fetch(payload("1999-03-27", "image", Some(&image)));
            let selected = apod_image_url(&apod, true).unwrap().unwrap();
            let url = reqwest::Url::parse(&selected).unwrap();
            assert_eq!(url.path(), "/dynamicimage/assets/science/Moon%20Trail%2BStars.jpg");
            let pairs: std::collections::HashMap<_, _> = url.query_pairs().collect();
            assert_eq!(pairs.get("w").unwrap(), "1280");
            assert_eq!(pairs.get("h").unwrap(), "1037");
            assert_eq!(pairs.get("fit").unwrap(), "clip");
            assert_eq!(pairs.get("crop").unwrap(), "faces,focalpoint");
            assert_eq!(pairs.get("token").unwrap(), "a+b");
            assert_eq!(apod_image_url(&apod, false).unwrap().unwrap(), image);
        }
        for (image, width, height) in [
            ("https://assets.science.nasa.gov/dynamicimage/assets/small.png?w=594&h=516&fit=clip", "594", "516"),
            ("https://assets.science.nasa.gov/content/dam/tall.jpg?w=900&h=3000", "900", "1280"),
        ] {
            let apod = fetch(payload("1999-03-27", "image", Some(image)));
            let selected = apod_image_url(&apod, true).unwrap().unwrap();
            let url = reqwest::Url::parse(&selected).unwrap();
            let pairs: std::collections::HashMap<_, _> = url.query_pairs().collect();
            assert_eq!(pairs.get("w").unwrap(), width);
            assert_eq!(pairs.get("h").unwrap(), height);
        }
    }

    #[test]
    fn unsupported_low_renditions_fail_instead_of_installing_full_size() {
        for image in [
            "https://example.com/image.jpg?w=2000&h=2000",
            "http://assets.science.nasa.gov/content/dam/image.jpg?w=2000&h=2000",
            "https://assets.science.nasa.gov/other/image.jpg?w=2000&h=2000",
            "https://assets.science.nasa.gov/content/dam/",
            "https://assets.science.nasa.gov/content/dam/image.jpg",
            "https://assets.science.nasa.gov/content/dam/image.jpg?w=2000",
            "https://assets.science.nasa.gov/content/dam/image.jpg?w=0&h=2000",
            "https://assets.science.nasa.gov/content/dam/image.jpg?w=-1&h=2000",
            "https://assets.science.nasa.gov/content/dam/image.jpg?w=1.5&h=2000",
            "https://assets.science.nasa.gov/content/dam/image.jpg?w=abc&h=2000",
            "https://assets.science.nasa.gov/content/dam/image.jpg?w=2000&h=",
            "https://assets.science.nasa.gov/content/dam/image.jpg?w=4294967296&h=2000",
            "https://assets.science.nasa.gov/content/dam/image.jpg?w=2000&w=900&h=2000",
        ] {
            let apod = fetch(payload("1999-03-27", "image", Some(image)));
            assert!(apod_image_url(&apod, true).is_err(), "{image}");
            assert_eq!(apod_image_url(&apod, false).unwrap().unwrap(), image);
        }
    }

    #[test]
    fn metadata_is_readable_with_entities_paragraphs_and_attribution_fallback() {
        let apod = fetch(payload("1999-03-27", "image", Some(ASSET)));
        assert_eq!(apod.title, "Moon & Stars");
        assert!(apod.explanation.contains("First & ★."));
        assert!(!apod.explanation.contains('<') && !apod.explanation.contains('[') && !apod.explanation.contains("https://example.com"));
        assert!(apod.explanation.contains("Third link."));
        assert!(!apod.explanation.starts_with("Explanation:"));
        assert_eq!(apod.copyright.as_deref(), Some("A & B"));
        for copyright in ["", "<p> </p>", "<p>Copyright:</p>", "<p><b>Copyright:</b> C &#169; D</p>"] {
            let mut body = json::parse(&payload("1999-03-27", "image", Some(ASSET))).unwrap();
            body["copyright"] = copyright.into();
            let apod = fetch(body.dump());
            assert_eq!(apod.copyright.as_deref(), Some(if copyright.contains("&#169;") { "C © D" } else { "A & B" }));
        }
        let mut body = json::parse(&payload("1999-03-27", "image", Some(ASSET))).unwrap();
        body["copyright"] = "<b>Image Credit &amp; <a href=\"https://example.com/rights\">Copyright</a>:</b> <a href=\"https://example.com/photographer\">Federico Pelliccia</a>".into();
        assert_eq!(fetch(body.dump()).copyright.as_deref(), Some("Federico Pelliccia"));
        let mut body = json::parse(&payload("1999-03-27", "image", Some(ASSET))).unwrap();
        body.remove("copyright");
        assert_eq!(fetch(body.dump()).copyright.as_deref(), Some("A & B"));
    }

    #[test]
    fn metadata_preserves_paragraph_and_line_break_boundaries() {
        let text = render_apod_text("<p>Alpha</p><p>Beta<br>Gamma</p>").unwrap();
        let paragraphs: Vec<Vec<_>> = text
            .split("\n\n")
            .map(|paragraph| paragraph.lines().collect())
            .collect();
        assert_eq!(paragraphs, [vec!["Alpha"], vec!["Beta", "Gamma"]]);
    }


    fn serve_bytes(
        status: &str,
        content_type: &str,
        body: Vec<u8>,
    ) -> (String, thread::JoinHandle<String>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let status = status.to_owned();
        let content_type = content_type.to_owned();
        let handle = thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            stream
                .set_read_timeout(Some(std::time::Duration::from_secs(5)))
                .unwrap();
            let mut request = Vec::new();
            let mut buffer = [0; 1024];
            while !request.windows(4).any(|bytes| bytes == b"\r\n\r\n") {
                let count = stream.read(&mut buffer).unwrap();
                assert!(count > 0);
                request.extend_from_slice(&buffer[..count]);
            }
            write!(
                stream,
                "HTTP/1.1 {status}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            )
            .unwrap();
            stream.write_all(&body).unwrap();
            String::from_utf8(request)
                .unwrap()
                .lines()
                .next()
                .unwrap()
                .to_owned()
        });
        (base, handle)
    }

    fn serve_nasa_responses(
        responses: impl FnOnce(&str) -> Vec<(&'static str, String)>,
    ) -> (String, thread::JoinHandle<Vec<String>>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let responses = responses(&base);
        let handle = thread::spawn(move || {
            let mut requests = Vec::new();
            for (status, body) in responses {
                let (mut stream, _) = listener.accept().unwrap();
                stream
                    .set_read_timeout(Some(std::time::Duration::from_secs(5)))
                    .unwrap();
                let mut request = Vec::new();
                let mut buffer = [0; 1024];
                while !request.windows(4).any(|bytes| bytes == b"\r\n\r\n") {
                    let count = stream.read(&mut buffer).unwrap();
                    assert!(count > 0);
                    request.extend_from_slice(&buffer[..count]);
                }
                write!(stream, "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).unwrap();
                requests.push(
                    String::from_utf8(request)
                        .unwrap()
                        .lines()
                        .next()
                        .unwrap()
                        .to_owned(),
                );
            }
            requests
        });
        (base, handle)
    }

    fn search_nasa_image(base: &str) -> WallpaperResult<NasaImage> {
        get_nasa_image(base, "earth", "", "", "", "", "", "1900", "2026")
    }

    #[test]
    fn nasa_image_page_limits_cover_partial_pages_and_api_limit() {
        for (hits, expected) in [
            (1, 1),
            (56, 1),
            (100, 1),
            (101, 2),
            (123, 2),
            (380, 4),
            (10_000, 100),
            (41_339, 100),
            (usize::MAX, 100),
        ] {
            assert_eq!(last_nasa_image_page(hits), expected, "{hits} hits");
        }
    }

    #[test]
    fn nasa_image_search_handles_few_results_and_short_pages() {
        for hits in [1, 6, 7, 56, 100, 123, 380, 41_339] {
            let (base, requests) = serve_nasa_responses(|base| {
                let item = json::object! {
                    href: format!("{base}/collection.json"),
                    data: [{
                        nasa_id: "ID1",
                        title: "Earth",
                        center: "JPL",
                        description: "Our planet",
                        date_created: "2020-01-02T00:00:00Z",
                    }],
                };
                vec![
                    ("200 OK", json::object! {
                        collection: { metadata: { total_hits: hits } },
                    }.dump()),
                    ("200 OK", json::object! {
                        collection: { items: [item] },
                    }.dump()),
                    ("200 OK", r#"["https://example.com/earth.jpg"]"#.to_owned()),
                ]
            });
            let image = search_nasa_image(&base).unwrap();
            let requests = requests.join().unwrap();
            let target = requests[1].split_whitespace().nth(1).unwrap();
            let url = reqwest::Url::parse(&format!("{base}{target}")).unwrap();
            let page = url.query_pairs()
                .find(|(name, _)| name == "page")
                .unwrap().1.parse::<usize>().unwrap();
            assert!((1..=last_nasa_image_page(hits)).contains(&page));
            assert_eq!(requests[2], "GET /collection.json HTTP/1.1");
            assert_eq!(image.nasa_id, "ID1");
            assert_eq!(image.title, "Earth");
            assert_eq!(image.center, "JPL");
            assert_eq!(image.description, "Our planet");
            assert_eq!(image.date, "2020-01-02");
            assert_eq!(image.url, "https://example.com/earth.jpg");
        }
    }

    #[test]
    fn nasa_image_search_reports_search_failures() {
        for (status, body, expected) in [
            ("200 OK", r#"{"collection":{"metadata":{"total_hits":0}}}"#, "Couldn't find the file"),
            ("200 OK", "{}", "missing total_hits"),
            ("200 OK", "<html>not json</html>", "Invalid NASA Image API response"),
            ("400 Bad Request", r#"{"reason":"Unacceptable value year_start=abc."}"#, "NASA Image API error (400): Unacceptable value year_start=abc."),
            ("503 Service Unavailable", "temporarily unavailable", "NASA Image API error (503 Service Unavailable)"),
        ] {
            let (base, request) = serve(status, body.to_owned());
            let error = search_nasa_image(&base).unwrap_err().to_string();
            request.join().unwrap();
            assert!(error.contains(expected), "{error}");
        }
    }

    #[test]
    fn nasa_image_search_rejects_unusable_pages_and_collections() {
        for (page, collection, expected) in [
            ("{}", None, "missing items"),
            (r#"{"collection":{"items":[]}}"#, None, "no items for page 1"),
            (r#"{"collection":{"items":[{}]}}"#, None, "missing href"),
            ("not json", None, "Invalid NASA Image API response"),
            (r#"{"collection":{"items":[{"href":"COLLECTION_URL","data":[{}]}]}}"#, Some("[]"), "has no files"),
            (r#"{"collection":{"items":[{"href":"COLLECTION_URL","data":[{}]}]}}"#, Some("[null]"), "has no files"),
            (r#"{"collection":{"items":[{"href":"COLLECTION_URL","data":[{}]}]}}"#, Some("not json"), "Invalid NASA Image API response"),
        ] {
            let (base, requests) = serve_nasa_responses(|base| {
                let mut responses = vec![
                    ("200 OK", r#"{"collection":{"metadata":{"total_hits":1}}}"#.to_owned()),
                    ("200 OK", page.replace("COLLECTION_URL", &format!("{base}/collection.json"))),
                ];
                if let Some(collection) = collection {
                    responses.push(("200 OK", collection.to_owned()));
                }
                responses
            });
            let error = search_nasa_image(&base).unwrap_err().to_string();
            requests.join().unwrap();
            assert!(error.contains(expected), "{error}");
        }
    }

    #[test]
    fn nasa_image_search_allows_missing_display_metadata() {
        let (base, requests) = serve_nasa_responses(|base| vec![
            ("200 OK", r#"{"collection":{"metadata":{"total_hits":1}}}"#.to_owned()),
            ("200 OK", json::object! {
                collection: { items: [{ href: format!("{base}/collection.json") }] },
            }.dump()),
            ("200 OK", r#"["https://example.com/earth.jpg"]"#.to_owned()),
        ]);
        let image = search_nasa_image(&base).unwrap();
        requests.join().unwrap();
        assert_eq!(image.url, "https://example.com/earth.jpg");
        assert!(image.nasa_id.is_empty() && image.title.is_empty() && image.center.is_empty());
        assert!(image.description.is_empty() && image.date.is_empty());
    }

    #[test]
    fn nasa_image_search_encodes_reserved_query_characters() {
        let (base, requests) = serve_nasa_responses(|base| {
            vec![
                ("200 OK", r#"{"collection":{"metadata":{"total_hits":1}}}"#.to_owned()),
                (
                    "200 OK",
                    json::object! {
                        collection: { items: [{ href: format!("{base}/collection.json") }] },
                    }
                    .dump(),
                ),
                ("200 OK", r#"["https://example.com/nebula.jpg"]"#.to_owned()),
            ]
        });

        let image = get_nasa_image(
            &base,
            "black hole & galaxy #1",
            "JPL",
            "Mars?+100%",
            "",
            "A & B",
            "Stars & Stripes",
            "1900",
            "2026",
        )
        .unwrap();
        let requests = requests.join().unwrap();
        assert_eq!(image.url, "https://example.com/nebula.jpg");

        for req_line in [&requests[0], &requests[1]] {
            let target = req_line.split_whitespace().nth(1).unwrap();
            let parsed = reqwest::Url::parse(&format!("{base}{target}")).unwrap();
            let pairs: std::collections::HashMap<_, _> = parsed.query_pairs().collect();
            assert_eq!(pairs.get("media_type").unwrap(), "image");
            assert_eq!(pairs.get("q").unwrap(), "black hole & galaxy #1");
            assert_eq!(pairs.get("location").unwrap(), "Mars?+100%");
            assert_eq!(pairs.get("photographer").unwrap(), "A & B");
            assert_eq!(pairs.get("title").unwrap(), "Stars & Stripes");
        }
    }

    #[test]
    fn nasa_image_search_returns_connection_errors() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        drop(listener);
        let error = search_nasa_image(&base).unwrap_err();
        assert!(error.downcast_ref::<reqwest::Error>().unwrap().is_connect());
    }

    #[test]
    fn removed_key_options_are_rejected() {
        for removed in ["--key", "-k"] {
            let error = cli()
                .try_get_matches_from(["nasa-wallpaper", "apod", removed, "obsolete"])
                .unwrap_err();
            assert_eq!(error.kind(), clap::error::ErrorKind::UnknownArgument);
        }
    }

    #[test]
    fn cli_version_matches_cargo_package_version() {
        assert_eq!(VERSION, env!("CARGO_PKG_VERSION"));
    }

    #[test]
    fn sanitize_filename_strips_apod_query_strings_and_decodes_names() {
        let filename = sanitize_wallpaper_filename(ASSET, Some("image/jpeg"));
        assert_eq!(filename, "Moon Trail.jpg");
        assert!(!filename.contains('?') && !filename.contains('&'));

        let encoded = "https://assets.science.nasa.gov/content/dam/science/Moon%20Trail%2BStars.jpg?w=1824&h=1037&fit=crop";
        assert_eq!(
            sanitize_wallpaper_filename(encoded, None),
            "Moon Trail+Stars.jpg"
        );
    }

    #[test]
    fn sanitize_filename_handles_missing_extension_reserved_names_and_long_paths() {
        assert_eq!(
            sanitize_wallpaper_filename("https://example.com/apod/image?w=1280", Some("image/png; charset=binary")),
            "image.png"
        );
        assert_eq!(
            sanitize_wallpaper_filename("https://example.com/apod/image", None),
            "image.jpg"
        );
        assert_eq!(
            sanitize_wallpaper_filename("https://example.com/CON.jpg", None),
            "nasa_CON.jpg"
        );
        assert_eq!(
            sanitize_wallpaper_filename("https://example.com/lpt1.tar.png", None),
            "nasa_lpt1.tar.png"
        );
        assert_eq!(
            sanitize_wallpaper_filename("https://example.com/a:b*c%3Fd%3Ce%3Ef%7Cg.png", None),
            "a_b_c_d_e_f_g.png"
        );
        assert_eq!(
            sanitize_wallpaper_filename("https://example.com/", Some("image/webp")),
            "wallpaper.webp"
        );

        let long_name = format!("https://example.com/{}.jpg?w=100", "a".repeat(250));
        let sanitized = sanitize_wallpaper_filename(&long_name, None);
        assert!(sanitized.ends_with(".jpg"));
        assert!(sanitized.len() <= 124);
    }

    #[test]
    fn download_wallpaper_writes_bytes_to_windows_safe_path() {
        let payload = vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 42];
        let (base, request) = serve_bytes("200 OK", "image/png", payload.clone());
        let url = format!(
            "{base}/dynamicimage/assets/Moon%20Trail.png?w=1824&h=1037&fit=crop&crop=faces%2Cfocalpoint"
        );
        let temp_dir = std::env::temp_dir().join(format!(
            "nasa-wallpaper-test-{}-{}",
            process::id(),
            rand::rng().random::<u64>()
        ));

        let saved_path = download_wallpaper_to_dir(&url, &temp_dir).unwrap();
        let req_line = request.join().unwrap();
        assert!(req_line.starts_with("GET /dynamicimage/assets/Moon%20Trail.png?w=1824"));
        assert_eq!(
            saved_path.file_name().and_then(OsStr::to_str),
            Some("Moon Trail.png")
        );
        assert_eq!(fs::read(&saved_path).unwrap(), payload);

        let _ = fs::remove_dir_all(&temp_dir);
    }

    #[test]
    fn download_wallpaper_returns_error_on_http_failure() {
        let (base, request) = serve_bytes("404 Not Found", "text/plain", b"missing".to_vec());
        let url = format!("{base}/missing.jpg?w=800");
        let temp_dir = std::env::temp_dir().join(format!(
            "nasa-wallpaper-test-err-{}-{}",
            process::id(),
            rand::rng().random::<u64>()
        ));

        let err = download_wallpaper_to_dir(&url, &temp_dir)
            .unwrap_err()
            .to_string();
        request.join().unwrap();
        assert!(err.contains("404"), "{err}");
        assert!(!temp_dir.exists());
    }

    #[test]
    fn schedule_parses_daily_time_and_intervals() {
        assert_eq!(schedule::parse_daily_time("09:00").unwrap(), (9, 0));
        assert_eq!(schedule::parse_daily_time("00:00").unwrap(), (0, 0));
        assert_eq!(schedule::parse_daily_time("23:59").unwrap(), (23, 59));
        for bad in ["9:00", "24:00", "12:60", "ab:cd", "1200", ""] {
            assert!(schedule::parse_daily_time(bad).is_err(), "{bad}");
        }

        let m = schedule::parse_interval("30m").unwrap();
        assert_eq!(m.to_iso8601(), "PT30M");
        assert_eq!(m.to_systemd(), "30m");

        let h = schedule::parse_interval("2H").unwrap();
        assert_eq!(h.to_iso8601(), "PT2H");
        assert_eq!(h.to_systemd(), "2h");

        let d = schedule::parse_interval("1d").unwrap();
        assert_eq!(d.to_iso8601(), "P1D");
        assert_eq!(d.to_systemd(), "1d");

        for bad in ["0m", "0h", "32d", "10s", "abc", "", "5"] {
            assert!(schedule::parse_interval(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn schedule_validates_forwarded_cli_arguments() {
        let root = cli();
        assert_eq!(
            schedule::validate_forwarded_args(&root, &[]).unwrap(),
            vec!["apod"]
        );
        assert_eq!(
            schedule::validate_forwarded_args(
                &root,
                &[
                    "--mode".to_owned(),
                    "fit".to_owned(),
                    "nasa_image".to_owned(),
                    "-q".to_owned(),
                    "nebula".to_owned(),
                ]
            )
            .unwrap(),
            vec!["--mode", "fit", "nasa_image", "-q", "nebula"]
        );
        assert_eq!(
            schedule::validate_forwarded_args(&root, &["-a".to_owned(), "--low".to_owned()])
                .unwrap(),
            vec!["apod", "--low"]
        );

        // Rejects invalid flags, recursive schedule, and non-wallpaper subcommands.
        assert!(schedule::validate_forwarded_args(
            &root,
            &["apod".to_owned(), "--key".to_owned(), "bad".to_owned()]
        )
        .is_err());
        assert!(schedule::validate_forwarded_args(
            &root,
            &["schedule".to_owned(), "status".to_owned()]
        )
        .is_err());
        assert!(schedule::validate_forwarded_args(&root, &["license".to_owned()]).is_err());
    }

    #[test]
    fn windows_task_xml_renders_triggers_and_escapes_arguments() {
        let exe = Path::new(r#"C:\Program Files\NASA & Space\nasa-wallpaper.exe"#);
        let daily_cfg = schedule::ScheduleConfig {
            trigger: schedule::ScheduleTrigger::Daily { hour: 9, minute: 30 },
            on_logon: true,
            args: vec![
                "--mode".to_owned(),
                "fit".to_owned(),
                "nasa_image".to_owned(),
                "-q".to_owned(),
                r#"deep "space" & <nebula>"#.to_owned(),
            ],
        };
        let xml = schedule::windows::render_task_xml(exe, &daily_cfg, Some(r"HOST\Alice"));
        assert!(xml.contains("<CalendarTrigger>"));
        assert!(xml.contains("<StartBoundary>2026-01-01T09:30:00</StartBoundary>"));
        assert!(xml.contains("<LogonTrigger>"));
        assert!(xml.contains("<UserId>HOST\\Alice</UserId>"));
        assert!(xml.contains("<Delay>PT45S</Delay>"));
        assert!(xml.contains("<LogonType>InteractiveToken</LogonType>"));
        assert!(xml.contains("<RunLevel>LeastPrivilege</RunLevel>"));
        assert!(xml.contains("<StartWhenAvailable>true</StartWhenAvailable>"));
        assert!(xml.contains("<DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries>"));
        assert!(xml.contains("NASA &amp; Space"));
        assert!(xml.contains("&lt;nebula&gt;"));

        let utf16 = schedule::windows::encode_utf16le_with_bom(&xml);
        assert_eq!(&utf16[..2], &[0xFF, 0xFE]);

        let every_cfg = schedule::ScheduleConfig {
            trigger: schedule::ScheduleTrigger::Every(schedule::parse_interval("2h").unwrap()),
            on_logon: false,
            args: vec!["apod".to_owned()],
        };
        let every_xml = schedule::windows::render_task_xml(exe, &every_cfg, None);
        assert!(every_xml.contains("<TimeTrigger>"));
        assert!(every_xml.contains("<Interval>PT2H</Interval>"));
        assert!(!every_xml.contains("<LogonTrigger>"));
    }

    #[test]
    fn linux_systemd_units_and_escaping_render_cleanly() {
        assert_eq!(
            schedule::linux::systemd_user_dir_from(Some("/custom/config"), Some("/home/u")),
            Some(PathBuf::from("/custom/config").join("systemd").join("user"))
        );
        assert_eq!(
            schedule::linux::systemd_user_dir_from(None, Some("/home/u")),
            Some(
                PathBuf::from("/home/u")
                    .join(".config")
                    .join("systemd")
                    .join("user")
            )
        );

        let exe = Path::new("/opt/my tools/nasa-wallpaper");
        let cfg = schedule::ScheduleConfig {
            trigger: schedule::ScheduleTrigger::Daily { hour: 8, minute: 15 },
            on_logon: true,
            args: vec![
                "nasa_image".to_owned(),
                "-q".to_owned(),
                r#"100% "moon" \stars"#.to_owned(),
            ],
        };
        let service = schedule::linux::render_service_unit(exe, &cfg);
        assert!(service.contains("Type=oneshot"));
        assert!(service.contains("After=graphical-session.target network-online.target"));
        assert!(service.contains(
            r#"ExecStart="/opt/my tools/nasa-wallpaper" nasa_image -q "100%% \"moon\" \\stars""#
        ));

        let timer = schedule::linux::render_timer_unit(&cfg);
        assert!(timer.contains("OnCalendar=*-*-* 08:15:00"));
        assert!(timer.contains("OnStartupSec=1m"));
        assert!(timer.contains("Persistent=true"));

        let every_cfg = schedule::ScheduleConfig {
            trigger: schedule::ScheduleTrigger::Every(schedule::parse_interval("45m").unwrap()),
            on_logon: false,
            args: vec!["apod".to_owned()],
        };
        let every_timer = schedule::linux::render_timer_unit(&every_cfg);
        assert!(every_timer.contains("OnActiveSec=1m"));
        assert!(every_timer.contains("OnUnitActiveSec=45m"));
        assert!(!every_timer.contains("OnStartupSec="));

        let cron = schedule::linux::format_crontab_fallback(exe, &every_cfg);
        assert!(cron.starts_with("*/45 * * * * "));
        assert!(cron.contains("'/opt/my tools/nasa-wallpaper' apod"));
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn windows_task_scheduler_lifecycle_install_status_uninstall() {
        let task_name = format!(r"\nasa-wallpaper\Test-{}", process::id());
        struct Cleanup(String);
        impl Drop for Cleanup {
            fn drop(&mut self) {
                let _ = schedule::windows::uninstall_task(&self.0);
            }
        }
        let _cleanup = Cleanup(task_name.clone());

        let cfg = schedule::ScheduleConfig {
            trigger: schedule::ScheduleTrigger::Daily { hour: 9, minute: 0 },
            on_logon: true,
            args: vec!["apod".to_owned(), "--low".to_owned()],
        };
        schedule::windows::install_task(&task_name, &cfg).unwrap();

        let status = schedule::windows::query_status(&task_name).unwrap();
        assert!(status.contains(&task_name), "{status}");
        assert!(!status.contains("Not installed"), "{status}");

        schedule::windows::uninstall_task(&task_name).unwrap();
        let after = schedule::windows::query_status(&task_name).unwrap();
        assert!(after.contains("Not installed"), "{after}");
    }
}
