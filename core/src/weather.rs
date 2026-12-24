//! The weather, for entries, from Open-Meteo (free for personal use, no account). Only the town's
//! position is sent, never anything from the journal. Place names come from GeoNames, through Open-Meteo.

use serde::Deserialize;

use crate::lookup::escape;

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
pub struct Place {
    #[serde(default)]
    pub name: String,
    #[serde(default, rename = "admin1")]
    pub region: Option<String>,
    #[serde(default)]
    pub country: Option<String>,
    #[serde(default)]
    pub latitude: f64,
    #[serde(default)]
    pub longitude: f64,
}

impl std::fmt::Display for Place {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let parts: Vec<&str> =
            [Some(self.name.as_str()), self.region.as_deref(), self.country.as_deref()].into_iter().flatten().filter(|x| !x.trim().is_empty()).collect();
        f.write_str(&parts.join(", "))
    }
}

pub fn places_url(typed: &str) -> String {
    format!("https://geocoding-api.open-meteo.com/v1/search?count=10&language=en&format=json&name={}", escape(typed.trim()))
}

pub fn parse_places(json: &str) -> Vec<Place> {
    #[derive(Deserialize)]
    struct Results {
        #[serde(default)]
        results: Option<Vec<Place>>,
    }
    serde_json::from_str::<Results>(json).ok().and_then(|r| r.results).unwrap_or_default()
}

pub fn now_url(latitude: f64, longitude: f64, celsius: bool) -> String {
    format!(
        "https://api.open-meteo.com/v1/forecast?latitude={}&longitude={}&current=temperature_2m,apparent_temperature,weather_code,wind_speed_10m,relative_humidity_2m&timezone=auto{}",
        trim4(latitude),
        trim4(longitude),
        if celsius { "" } else { "&temperature_unit=fahrenheit&wind_speed_unit=mph" }
    )
}

fn trim4(v: f64) -> String {
    let s = format!("{v:.4}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s.is_empty() || s == "-" { "0".into() } else { s.to_owned() }
}

fn degrees(n: i64) -> String {
    format!("{n} {}", if n.abs() == 1 { "degree" } else { "degrees" })
}

/// The weather now, said simply: "34 degrees and light snow, feels like 27 degrees".
pub fn describe(json: &str, celsius: bool) -> Option<String> {
    let v: serde_json::Value = serde_json::from_str(json).ok()?;
    let c = v.get("current")?;
    let num = |k: &str| c.get(k).and_then(serde_json::Value::as_f64);
    let t = num("temperature_2m")?.round() as i64;
    let feels = num("apparent_temperature").map_or(t, |f| f.round() as i64);
    let wind = num("wind_speed_10m").unwrap_or(0.0).round() as i64;
    let code = c.get("weather_code").and_then(serde_json::Value::as_i64).unwrap_or(-1);
    let mut s = format!("{}{} and {}", degrees(t), if celsius { " Celsius" } else { "" }, code_text(code));
    if (feels - t).abs() >= 3 {
        s.push_str(&format!(", feels like {}", degrees(feels)));
    }
    if wind >= 15 {
        s.push_str(&format!(", windy ({wind} {})", if celsius { "kilometers an hour" } else { "miles an hour" }));
    }
    Some(s)
}

/// What the international weather codes mean, in plain words.
pub fn code_text(code: i64) -> &'static str {
    match code {
        0 => "clear",
        1 => "mostly clear",
        2 => "partly cloudy",
        3 => "cloudy",
        45 | 48 => "foggy",
        51 => "light drizzle",
        53 => "drizzle",
        55 => "heavy drizzle",
        56 | 57 => "freezing drizzle",
        61 => "light rain",
        63 => "rain",
        65 => "heavy rain",
        66 | 67 => "freezing rain",
        71 => "light snow",
        73 => "snow",
        75 => "heavy snow",
        77 => "snow grains",
        80 => "light rain showers",
        81 => "rain showers",
        82 => "heavy rain showers",
        85 => "light snow showers",
        86 => "heavy snow showers",
        95 => "thunderstorms",
        96 | 99 => "thunderstorms with hail",
        _ => "unknown weather",
    }
}

/// What the music finder said ("title, tab, artist, tab, app") in words: "Dreams by Fleetwood Mac".
pub fn music_text(output: &str) -> Option<String> {
    let line = output.trim().lines().next()?.trim_matches(['\r', ' ']);
    let mut parts = line.split('\t');
    let title = parts.next().unwrap_or("").trim();
    let artist = parts.next().unwrap_or("").trim();
    if title.is_empty() {
        return None;
    }
    Some(if artist.is_empty() { title.to_owned() } else { format!("{title} by {artist}") })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn weather_words() {
        let j = r#"{"current":{"temperature_2m":33.6,"apparent_temperature":27.2,"weather_code":71,"wind_speed_10m":16.0}}"#;
        assert_eq!(describe(j, false).unwrap(), "34 degrees and light snow, feels like 27 degrees, windy (16 miles an hour)");
        let p = parse_places(r#"{"results":[{"name":"Burlington","admin1":"Vermont","country":"United States","latitude":44.47588,"longitude":-73.21207}]}"#);
        assert_eq!(p[0].to_string(), "Burlington, Vermont, United States");
        assert!(now_url(p[0].latitude, p[0].longitude, false).contains("latitude=44.4759&longitude=-73.2121"));
        assert_eq!(music_text("Dreams\tFleetwood Mac\tSpotify\r\n").unwrap(), "Dreams by Fleetwood Mac");
    }
}
