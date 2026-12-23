use crate::models::Language;
use std::collections::{HashMap, HashSet};
use std::sync::{LazyLock, Mutex, OnceLock};

macro_rules! translations {
    ($($key:expr => {
        $([$lang:expr] => $text:expr),* $(,)?
    }),* $(,)?) => {{
        LazyLock::new(|| {
            let mut result = HashMap::new();
            $(
                $(
                    result.entry($lang)
                        .or_insert_with(HashMap::new)
                        .insert($key, $text);
                )*
            )*
            result
        })
    }};
}

static TRANSLATIONS: LazyLock<HashMap<&'static str, HashMap<&'static str, &'static str>>> = translations! {
    "Location" => {
        ["en"] => "Location",
        ["ru"] => "Локация",
        ["es"] => "Ubicación",
        ["ko"] => "위치",
        ["zh-TW"] => "地點",
    },
    "Temperature" => {
        ["en"] => "Temperature",
        ["ru"] => "Температура",
        ["es"] => "Temperatura",
        ["ko"] => "온도",
        ["zh-TW"] => "溫度",
    },
    "Condition" => {
        ["en"] => "Condition",
        ["ru"] => "Погода",
        ["es"] => "Condición",
        ["ko"] => "상태",
        ["zh-TW"] => "天氣",
    },
    "Wind" => {
        ["en"] => "Wind",
        ["ru"] => "Ветер",
        ["es"] => "Viento",
        ["ko"] => "바람",
        ["zh-TW"] => "風速",
    },
    "Humidity" => {
        ["en"] => "Humidity",
        ["ru"] => "Влажность",
        ["es"] => "Humedad",
        ["ko"] => "습도",
        ["zh-TW"] => "濕度",
    },
    "Precipitation" => {
        ["en"] => "Precip",
        ["ru"] => "Осадки",
        ["es"] => "Lluvias",
        ["ko"] => "강수량",
        ["zh-TW"] => "降水",
    },
    "Pressure" => {
        ["en"] => "Pressure",
        ["ru"] => "Давление",
        ["es"] => "Presión",
        ["ko"] => "기압",
        ["zh-TW"] => "氣壓",
    },
    "UV index" => {
        ["en"] => "UV index",
        ["ru"] => "УФ индекс",
        ["es"] => "Índice UV",
        ["ko"] => "자외선 지수",
        ["zh-TW"] => "紫外線指數",
    },
    "dew point" => {
        ["en"] => "dew point",
        ["ru"] => "точка росы",
        ["es"] => "punto de rocío",
        ["ko"] => "이슬점",
        ["zh-TW"] => "露點",
    },
    // Weather conditions
    "Clear" => {
        ["en"] => "Clear",
        ["ru"] => "Ясно",
        ["es"] => "Despejado",
        ["ko"] => "맑음",
        ["zh-TW"] => "晴",
    },
    "Mostly clear" => {
        ["en"] => "Mostly clear",
        ["ru"] => "Легкая облачность",
        ["es"] => "Mayormente despejado",
        ["ko"] => "대체로 맑음",
        ["zh-TW"] => "晴時多雲",
    },
    "Partly cloudy" => {
        ["en"] => "Partly cloudy",
        ["ru"] => "Переменная облачность",
        ["es"] => "Parcialmente nublado",
        ["ko"] => "부분적으로 흐림",
        ["zh-TW"] => "多雲時晴",
    },
    "Mostly cloudy" => {
        ["en"] => "Mostly cloudy",
        ["ru"] => "Сильная облачность",
        ["es"] => "Mayormente nublado",
        ["ko"] => "대체로 흐림",
        ["zh-TW"] => "多雲時陰",
    },
    "Overcast" => {
        ["en"] => "Overcast",
        ["ru"] => "Пасмурно",
        ["es"] => "Nublado",
        ["ko"] => "흐림",
        ["zh-TW"] => "陰",
    },
    "Cloudy" => {
        ["en"] => "Cloudy",
        ["ru"] => "Облачно",
        ["es"] => "Nublado",
        ["ko"] => "흐림",
        ["zh-TW"] => "多雲",
    },
    "Fog" => {
        ["en"] => "Fog",
        ["ru"] => "Туман",
        ["es"] => "Niebla",
        ["ko"] => "안개",
        ["zh-TW"] => "霧",
    },
    "Light fog" => {
        ["en"] => "Light fog",
        ["ru"] => "Легкий туман",
        ["es"] => "Niebla ligera",
        ["ko"] => "옅은 안개",
        ["zh-TW"] => "薄霧",
    },
    "Depositing rime fog" => {
        ["en"] => "Depositing rime fog",
        ["ru"] => "Изморозь",
        ["es"] => "Niebla con escarcha",
        ["ko"] => "서리 안개",
        ["zh-TW"] => "霧淞",
    },
    "Drizzle" => {
        ["en"] => "Drizzle",
        ["ru"] => "Морось",
        ["es"] => "Llovizna",
        ["ko"] => "이슬비",
        ["zh-TW"] => "毛毛雨",
    },
    "Light drizzle" => {
        ["en"] => "Light drizzle",
        ["ru"] => "Легкая морось",
        ["es"] => "Llovizna ligera",
        ["ko"] => "약한 이슬비",
        ["zh-TW"] => "輕微毛毛雨",
    },
    "Moderate drizzle" => {
        ["en"] => "Moderate drizzle",
        ["ru"] => "Умеренная морось",
        ["es"] => "Llovizna moderada",
        ["ko"] => "보통 이슬비",
        ["zh-TW"] => "中等毛毛雨",
    },
    "Dense drizzle" => {
        ["en"] => "Dense drizzle",
        ["ru"] => "Сильная морось",
        ["es"] => "Llovizna intensa",
        ["ko"] => "짙은 이슬비",
        ["zh-TW"] => "強毛毛雨",
    },
    "Freezing drizzle" => {
        ["en"] => "Freezing drizzle",
        ["ru"] => "Ледяная морось",
        ["es"] => "Llovizna helada",
        ["ko"] => "얼음 이슬비",
        ["zh-TW"] => "凍毛毛雨",
    },
    "Light freezing drizzle" => {
        ["en"] => "Light freezing drizzle",
        ["ru"] => "Слабая ледяная морось",
        ["es"] => "Llovizna helada ligera",
        ["ko"] => "약한 얼음 이슬비",
        ["zh-TW"] => "輕微凍毛毛雨",
    },
    "Dense freezing drizzle" => {
        ["en"] => "Dense freezing drizzle",
        ["ru"] => "Сильная ледяная морось",
        ["es"] => "Llovizna helada intensa",
        ["ko"] => "짙은 얼음 이슬비",
        ["zh-TW"] => "強凍毛毛雨",
    },
    "Rain" => {
        ["en"] => "Rain",
        ["ru"] => "Дождь",
        ["es"] => "Lluvia",
        ["ko"] => "비",
        ["zh-TW"] => "雨",
    },
    "Light rain" => {
        ["en"] => "Light rain",
        ["ru"] => "Небольшой дождь",
        ["es"] => "Lluvia ligera",
        ["ko"] => "약한 비",
        ["zh-TW"] => "小雨",
    },
    "Moderate rain" => {
        ["en"] => "Moderate rain",
        ["ru"] => "Умеренный дождь",
        ["es"] => "Lluvia moderada",
        ["ko"] => "보통 비",
        ["zh-TW"] => "中雨",
    },
    "Heavy rain" => {
        ["en"] => "Heavy rain",
        ["ru"] => "Сильный дождь",
        ["es"] => "Lluvia intensa",
        ["ko"] => "강한 비",
        ["zh-TW"] => "大雨",
    },
    "Freezing rain" => {
        ["en"] => "Freezing rain",
        ["ru"] => "Ледяной дождь",
        ["es"] => "Lluvia helada",
        ["ko"] => "얼음 비",
        ["zh-TW"] => "凍雨",
    },
    "Light freezing rain" => {
        ["en"] => "Light freezing rain",
        ["ru"] => "Слабый ледяной дождь",
        ["es"] => "Lluvia helada ligera",
        ["ko"] => "약한 얼음 비",
        ["zh-TW"] => "小凍雨",
    },
    "Heavy freezing rain" => {
        ["en"] => "Heavy freezing rain",
        ["ru"] => "Сильный ледяной дождь",
        ["es"] => "Lluvia helada intensa",
        ["ko"] => "강한 얼음 비",
        ["zh-TW"] => "大凍雨",
    },
    "Light sleet showers" => {
        ["en"] => "Light sleet showers",
        ["ru"] => "Небольшой мокрый снег с ливнем",
        ["es"] => "Chubascos de aguanieve ligeros",
        ["ko"] => "약한 진눈깨비 소나기",
        ["zh-TW"] => "小陣雨夾雪",
    },
    "Sleet showers" => {
        ["en"] => "Sleet showers",
        ["ru"] => "Мокрый снег с ливнем",
        ["es"] => "Chubascos de aguanieve",
        ["ko"] => "진눈깨비 소나기",
        ["zh-TW"] => "陣雨夾雪",
    },
    "Heavy sleet showers" => {
        ["en"] => "Heavy sleet showers",
        ["ru"] => "Сильный мокрый снег с ливнем",
        ["es"] => "Chubascos de aguanieve intensos",
        ["ko"] => "강한 진눈깨비 소나기",
        ["zh-TW"] => "大陣雨夾雪",
    },
    "Light sleet" => {
        ["en"] => "Light sleet",
        ["ru"] => "Небольшой мокрый снег",
        ["es"] => "Aguanieve ligera",
        ["ko"] => "약한 진눈깨비",
        ["zh-TW"] => "小雨夾雪",
    },
    "Sleet" => {
        ["en"] => "Sleet",
        ["ru"] => "Мокрый снег",
        ["es"] => "Aguanieve",
        ["ko"] => "진눈깨비",
        ["zh-TW"] => "雨夾雪",
    },
    "Heavy sleet" => {
        ["en"] => "Heavy sleet",
        ["ru"] => "Сильный мокрый снег",
        ["es"] => "Aguanieve intensa",
        ["ko"] => "강한 진눈깨비",
        ["zh-TW"] => "大雨夾雪",
    },
    "Snow" => {
        ["en"] => "Snow",
        ["ru"] => "Снег",
        ["es"] => "Nevada",
        ["ko"] => "눈",
        ["zh-TW"] => "雪",
    },
    "Slight snow fall" => {
        ["en"] => "Slight snow fall",
        ["ru"] => "Небольшой снег",
        ["es"] => "Nevada ligera",
        ["ko"] => "약한 눈",
        ["zh-TW"] => "小雪",
    },
    "Moderate snow fall" => {
        ["en"] => "Moderate snow fall",
        ["ru"] => "Умеренный снег",
        ["es"] => "Nevada moderada",
        ["ko"] => "보통 눈",
        ["zh-TW"] => "中雪",
    },
    "Heavy snow fall" => {
        ["en"] => "Heavy snow fall",
        ["ru"] => "Сильный снегопад",
        ["es"] => "Nevada intensa",
        ["ko"] => "강한 눈",
        ["zh-TW"] => "大雪",
    },
    "Flurries" => {
        ["en"] => "Flurries",
        ["ru"] => "Небольшой снег",
        ["es"] => "Chubascos de nieve",
        ["ko"] => "눈날림",
        ["zh-TW"] => "飄雪",
    },
    "Snow grains" => {
        ["en"] => "Snow grains",
        ["ru"] => "Снежная крупа",
        ["es"] => "Granos de nieve",
        ["ko"] => "눈 알갱이",
        ["zh-TW"] => "雪粒",
    },
    "Ice pellets" => {
        ["en"] => "Ice pellets",
        ["ru"] => "Град",
        ["es"] => "Granizo",
        ["ko"] => "우박",
        ["zh-TW"] => "冰珠",
    },
    "Light ice pellets" => {
        ["en"] => "Light ice pellets",
        ["ru"] => "Небольшой град",
        ["es"] => "Granizo ligero",
        ["ko"] => "약한 우박",
        ["zh-TW"] => "輕微冰珠",
    },
    "Heavy ice pellets" => {
        ["en"] => "Heavy ice pellets",
        ["ru"] => "Сильный град",
        ["es"] => "Granizo intenso",
        ["ko"] => "강한 우박",
        ["zh-TW"] => "強冰珠",
    },
    "Slight rain showers" => {
        ["en"] => "Slight rain showers",
        ["ru"] => "Небольшой ливень",
        ["es"] => "Chubascos ligeros",
        ["ko"] => "약한 소나기",
        ["zh-TW"] => "小陣雨",
    },
    "Moderate rain showers" => {
        ["en"] => "Moderate rain showers",
        ["ru"] => "Умеренный ливень",
        ["es"] => "Chubascos moderados",
        ["ko"] => "보통 소나기",
        ["zh-TW"] => "陣雨",
    },
    "Violent rain showers" => {
        ["en"] => "Violent rain showers",
        ["ru"] => "Сильный ливень",
        ["es"] => "Chubascos intensos",
        ["ko"] => "강한 소나기",
        ["zh-TW"] => "強陣雨",
    },
    "Light snow" => {
        ["en"] => "Light snow",
        ["ru"] => "Небольшой снег",
        ["es"] => "Nieve ligera",
        ["ko"] => "약한 눈",
        ["zh-TW"] => "小雪",
    },
    "Heavy snow" => {
        ["en"] => "Heavy snow",
        ["ru"] => "Сильный снег",
        ["es"] => "Nieve intensa",
        ["ko"] => "강한 눈",
        ["zh-TW"] => "大雪",
    },
    "Slight snow showers" => {
        ["en"] => "Slight snow showers",
        ["ru"] => "Небольшой снежный ливень",
        ["es"] => "Chubascos de nieve ligeros",
        ["ko"] => "약한 눈 소나기",
        ["zh-TW"] => "小陣雪",
    },
    "Heavy snow showers" => {
        ["en"] => "Heavy snow showers",
        ["ru"] => "Сильный снежный ливень",
        ["es"] => "Chubascos de nieve intensos",
        ["ko"] => "강한 눈 소나기",
        ["zh-TW"] => "大陣雪",
    },
    "Snow showers" => {
        ["en"] => "Snow showers",
        ["ru"] => "Снежный ливень",
        ["es"] => "Chubascos de nieve",
        ["ko"] => "눈 소나기",
        ["zh-TW"] => "陣雪",
    },
    "Thunderstorm" => {
        ["en"] => "Thunderstorm",
        ["ru"] => "Гроза",
        ["es"] => "Tormenta",
        ["ko"] => "뇌우",
        ["zh-TW"] => "雷雨",
    },
    "Thunderstorm with slight hail" => {
        ["en"] => "Thunderstorm with slight hail",
        ["ru"] => "Гроза с небольшим градом",
        ["es"] => "Tormenta con granizo ligero",
        ["ko"] => "약한 우박을 동반한 뇌우",
        ["zh-TW"] => "雷雨伴隨輕微冰雹",
    },
    "Thunderstorm with heavy hail" => {
        ["en"] => "Thunderstorm with heavy hail",
        ["ru"] => "Гроза с сильным градом",
        ["es"] => "Tormenta con granizo intenso",
        ["ko"] => "강한 우박을 동반한 뇌우",
        ["zh-TW"] => "雷雨伴隨強烈冰雹",
    },
    "Thunderstorm with hail" => {
        ["en"] => "Thunderstorm with hail",
        ["ru"] => "Гроза с градом",
        ["es"] => "Tormenta con granizo",
        ["ko"] => "우박을 동반한 뇌우",
        ["zh-TW"] => "雷雨伴隨冰雹",
    },
    "Mist" => {
        ["en"] => "Mist",
        ["ru"] => "Дымка",
        ["es"] => "Neblina",
        ["ko"] => "박무",
        ["zh-TW"] => "靄",
    },
    "Smoke" => {
        ["en"] => "Smoke",
        ["ru"] => "Дым",
        ["es"] => "Humo",
        ["ko"] => "연기",
        ["zh-TW"] => "煙霧",
    },
    "Haze" => {
        ["en"] => "Haze",
        ["ru"] => "Мгла",
        ["es"] => "Calima",
        ["ko"] => "연무",
        ["zh-TW"] => "霾",
    },
    "Dust" => {
        ["en"] => "Dust",
        ["ru"] => "Пыль",
        ["es"] => "Polvo",
        ["ko"] => "모래 먼지",
        ["zh-TW"] => "沙塵",
    },
    "Freezing fog" => {
        ["en"] => "Freezing fog",
        ["ru"] => "Ледяной туман",
        ["es"] => "Niebla helada",
        ["ko"] => "어는 안개",
        ["zh-TW"] => "凍霧",
    },
    "Unknown precipitation" => {
        ["en"] => "Unknown precipitation",
        ["ru"] => "Неизвестные осадки",
        ["es"] => "Precipitación desconocida",
        ["ko"] => "알 수 없는 강수",
        ["zh-TW"] => "未知降水",
    },
    "Unknown" => {
        ["en"] => "Unknown",
        ["ru"] => "Неизвестно",
        ["es"] => "Desconocido",
        ["ko"] => "알 수 없음",
        ["zh-TW"] => "未知",
    },
    // Units
    "feels like" => {
        ["en"] => "feels like",
        ["ru"] => "ощущается как",
        ["es"] => "se siente como",
        ["ko"] => "체감 온도",
        ["zh-TW"] => "體感溫度",
    },
    "mph" => {
        ["en"] => "mph",
        ["ru"] => "миль/ч",
        ["es"] => "mph",
        ["ko"] => "mph",
        ["zh-TW"] => "mph",
    },
    "m/s" => {
        ["en"] => "m/s",
        ["ru"] => "м/с",
        ["es"] => "m/s",
        ["ko"] => "m/s",
        ["zh-TW"] => "m/s",
    },
    "mm" => {
        ["en"] => "mm",
        ["ru"] => "мм",
        ["es"] => "mm",
        ["ko"] => "mm",
        ["zh-TW"] => "毫米",
    },
    "inch" => {
        ["en"] => "inch",
        ["ru"] => "дюйм",
        ["es"] => "pulgada",
        ["ko"] => "인치",
        ["zh-TW"] => "英吋",
    },
    "hPa" => {
        ["en"] => "hPa",
        ["ru"] => "гПа",
        ["es"] => "hPa",
        ["ko"] => "hPa",
        ["zh-TW"] => "百帕",
    },
    "inHg" => {
        ["en"] => "inHg",
        ["ru"] => "дюйм рт. ст.",
        ["es"] => "inHg",
        ["ko"] => "inHg",
        ["zh-TW"] => "inHg",
    },
};

fn missing_keys_set() -> &'static Mutex<HashSet<&'static str>> {
    static SET: OnceLock<Mutex<HashSet<&'static str>>> = OnceLock::new();
    SET.get_or_init(|| Mutex::new(HashSet::new()))
}

pub fn ll(lang: Language, key: &'static str) -> &'static str {
    if let Some(translated) = TRANSLATIONS
        .get(lang.code())
        .and_then(|translations| translations.get(key))
    {
        return translated;
    }
    let mut seen = missing_keys_set()
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if seen.insert(key) {
        crate::warn!("missing translation for key: {key}");
    }
    key
}

#[cfg(test)]
pub(crate) fn missing_keys_seen(key: &'static str) -> bool {
    missing_keys_set().lock().is_ok_and(|s| s.contains(key))
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::ValueEnum;

    #[test]
    fn every_language_translates_every_key() {
        for language in Language::value_variants() {
            for key in TRANSLATIONS["en"].keys() {
                assert!(
                    TRANSLATIONS[language.code()].contains_key(key),
                    "{language:?}: {key}"
                );
            }
        }
    }

    #[test]
    fn missing_keys_are_logged_only_once() {
        let key = "test_missing_key_dedup";
        let _ = ll(Language::English, key);
        let _ = ll(Language::English, key);
        let _ = ll(Language::English, key);
        assert!(missing_keys_seen(key));
    }

    #[test]
    fn known_keys_do_not_register_as_missing() {
        let key = "Clear";
        let _ = ll(Language::English, key);
        assert!(!missing_keys_seen(key));
    }
}
