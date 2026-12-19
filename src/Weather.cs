// Fido - the weather, for entries.
// Uses Open-Meteo (open-meteo.com), which is free for personal use and needs no account. Only the town's position
// is sent to it, never anything from the journal. Place names come from GeoNames, through Open-Meteo.

using System;
using System.Collections.Generic;
using System.Globalization;
using System.Linq;
using System.Net;
using System.Runtime.Serialization;
using System.Text;

namespace Fido
{
    [DataContract]
    public class Place
    {
        [DataMember(Name = "name")] public string Name;
        [DataMember(Name = "admin1")] public string Region;
        [DataMember(Name = "country")] public string Country;
        [DataMember(Name = "latitude")] public double Latitude;
        [DataMember(Name = "longitude")] public double Longitude;
        public override string ToString() { return string.Join(", ", new[] { Name, Region, Country }.Where(x => !string.IsNullOrWhiteSpace(x))); }
    }

    [DataContract] class PlaceResults { [DataMember(Name = "results")] public List<Place> Results; }

    [DataContract]
    class CurrentWeather
    {
        [DataMember(Name = "temperature_2m")] public double Temperature;
        [DataMember(Name = "apparent_temperature")] public double FeelsLike;
        [DataMember(Name = "weather_code")] public int Code;
        [DataMember(Name = "wind_speed_10m")] public double Wind;
        [DataMember(Name = "relative_humidity_2m")] public double Humidity;
    }

    [DataContract] class WeatherResult { [DataMember(Name = "current")] public CurrentWeather Current; }

    public static class Weather
    {
        static string Get(string url)
        {
            ServicePointManager.SecurityProtocol |= SecurityProtocolType.Tls12;
            using (var c = new WebClient())
            {
                c.Headers[HttpRequestHeader.UserAgent] = "Fido/" + typeof(Weather).Assembly.GetName().Version;
                c.Encoding = Encoding.UTF8;
                return c.DownloadString(url);
            }
        }

        /// <summary>Towns matching what the user typed, like "Holton" or "Holton, Michigan".</summary>
        public static List<Place> FindPlaces(string typed)
        {
            string name = (typed ?? "").Trim();
            if (name.Length == 0) return new List<Place>();
            return ParsePlaces(Get("https://geocoding-api.open-meteo.com/v1/search?count=10&language=en&format=json&name=" + Uri.EscapeDataString(name)));
        }

        public static List<Place> ParsePlaces(string json)
        {
            var r = Storage.FromJson<PlaceResults>(json);
            return r == null || r.Results == null ? new List<Place>() : r.Results;
        }

        /// <summary>The weather now, said simply: "34 degrees and light snow, feels like 27".</summary>
        public static string Now(double latitude, double longitude, bool celsius)
        {
            var inv = CultureInfo.InvariantCulture;
            string url = "https://api.open-meteo.com/v1/forecast?latitude=" + latitude.ToString("0.####", inv) + "&longitude=" + longitude.ToString("0.####", inv)
                + "&current=temperature_2m,apparent_temperature,weather_code,wind_speed_10m,relative_humidity_2m&timezone=auto"
                + (celsius ? "" : "&temperature_unit=fahrenheit&wind_speed_unit=mph");
            return Describe(Get(url), celsius);
        }

        public static string Describe(string json, bool celsius)
        {
            var r = Storage.FromJson<WeatherResult>(json);
            if (r == null || r.Current == null) return null;
            var c = r.Current;
            int t = (int)Math.Round(c.Temperature), feels = (int)Math.Round(c.FeelsLike), wind = (int)Math.Round(c.Wind);
            string s = Degrees(t) + (celsius ? " Celsius" : "") + " and " + CodeText(c.Code);
            if (Math.Abs(feels - t) >= 3) s += ", feels like " + Degrees(feels);
            if (wind >= 15) s += ", windy (" + wind + (celsius ? " kilometers an hour" : " miles an hour") + ")";
            return s;
        }

        static string Degrees(int n) { return n + (Math.Abs(n) == 1 ? " degree" : " degrees"); }

        /// <summary>What the international weather codes mean, in plain words.</summary>
        public static string CodeText(int code)
        {
            switch (code)
            {
                case 0: return "clear";
                case 1: return "mostly clear";
                case 2: return "partly cloudy";
                case 3: return "cloudy";
                case 45: case 48: return "foggy";
                case 51: return "light drizzle";
                case 53: return "drizzle";
                case 55: return "heavy drizzle";
                case 56: case 57: return "freezing drizzle";
                case 61: return "light rain";
                case 63: return "rain";
                case 65: return "heavy rain";
                case 66: case 67: return "freezing rain";
                case 71: return "light snow";
                case 73: return "snow";
                case 75: return "heavy snow";
                case 77: return "snow grains";
                case 80: return "light rain showers";
                case 81: return "rain showers";
                case 82: return "heavy rain showers";
                case 85: return "light snow showers";
                case 86: return "heavy snow showers";
                case 95: return "thunderstorms";
                case 96: case 99: return "thunderstorms with hail";
                default: return "unknown weather";
            }
        }
    }
}
