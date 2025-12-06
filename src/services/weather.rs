use heapless::String;

/// Weather information
#[derive(Debug, Clone)]
pub struct Weather {
    pub temperature: i16, // in degrees Celsius
    pub feels_like: i16,
    pub condition: String<64>,
    pub humidity: u8,
}

// pub struct WeatherService {
//     api_key: String<64>,
//     http_client: HttpClient,
// }

// impl WeatherService {
//     pub fn new(api_key: String<64>) -> Self {
//         Self {
//             api_key,
//             http_client: reqwest::Client::new(),
//         }
//     }

//     pub async fn fetch_current_weather(&self, location: &str) -> Result<Weather, reqwest::Error> {
//         let url = format!(
//             "https://api.openweathermap.org/data/2.5/weather?q={}&appid={}",
//             location, self.api_key
//         );
//         let response = self.http_client.get(&url).send().await?;
//         let json = response.json::<serde_json::Value>().await?;

//         let temperature = json["main"]["temp"].as_f64().unwrap() as i16 - 273;
//         let feels_like = json["main"]["feels_like"].as_f64().unwrap() as i16 - 273;
//         let condition = json["weather"][0]["description"]
//             .as_str()
//             .unwrap()
//             .to_string();
//         let humidity = json["main"]["humidity"].as_u64().unwrap() as u8;

//         Ok(Weather {
//             temperature,
//             feels_like,
//             condition,
//             humidity,
//         })
//     }
// }
