//! Account settings: the home country, which decides someone's home currency, and whether they
//! see public transport times.

use axum::{
    extract::State,
    http::StatusCode,
    routing::{get, put},
    Json, Router,
};
use axum_extra::extract::cookie::CookieJar;
use serde::{Deserialize, Serialize};

use crate::{
    auth::{clear_cookie, User},
    error::AppError,
    AppState,
};

/// Each currency, then the countries and territories that use it.
#[rustfmt::skip]
const CURRENCIES: &[(&str, &str)] = &[
    ("AED", "AE"), ("AFN", "AF"), ("ALL", "AL"), ("AMD", "AM"), ("AOA", "AO"), ("ARS", "AR"),
    ("AUD", "AU CC CX KI NF NR TV"), ("AWG", "AW"), ("AZN", "AZ"), ("BAM", "BA"), ("BBD", "BB"),
    ("BDT", "BD"), ("BHD", "BH"), ("BIF", "BI"), ("BMD", "BM"), ("BND", "BN"), ("BOB", "BO"),
    ("BRL", "BR"), ("BSD", "BS"), ("BTN", "BT"), ("BWP", "BW"), ("BYN", "BY"), ("BZD", "BZ"),
    ("CAD", "CA"), ("CDF", "CD"), ("CHF", "CH LI"), ("CLP", "CL"), ("CNY", "CN"), ("COP", "CO"),
    ("CRC", "CR"), ("CUP", "CU"), ("CVE", "CV"), ("CZK", "CZ"), ("DJF", "DJ"), ("DKK", "DK FO GL"),
    ("DOP", "DO"), ("DZD", "DZ"), ("EGP", "EG"), ("ERN", "ER"), ("ETB", "ET"),
    ("EUR", "AD AT AX BE BG BL CY DE EE ES FI FR GF GP GR HR IE IT LT LU LV MC ME MF MQ MT NL PM PT RE SI SK SM VA XK YT"),
    ("FJD", "FJ"), ("FKP", "FK"), ("GBP", "GB GG IM JE"), ("GEL", "GE"), ("GHS", "GH"),
    ("GIP", "GI"), ("GMD", "GM"), ("GNF", "GN"), ("GTQ", "GT"), ("GYD", "GY"), ("HKD", "HK"),
    ("HNL", "HN"), ("HTG", "HT"), ("HUF", "HU"), ("IDR", "ID"), ("ILS", "IL PS"), ("INR", "IN"),
    ("IQD", "IQ"), ("IRR", "IR"), ("ISK", "IS"), ("JMD", "JM"), ("JOD", "JO"), ("JPY", "JP"),
    ("KES", "KE"), ("KGS", "KG"), ("KHR", "KH"), ("KMF", "KM"), ("KPW", "KP"), ("KRW", "KR"),
    ("KWD", "KW"), ("KYD", "KY"), ("KZT", "KZ"), ("LAK", "LA"), ("LBP", "LB"), ("LKR", "LK"),
    ("LRD", "LR"), ("LSL", "LS"), ("LYD", "LY"), ("MAD", "EH MA"), ("MDL", "MD"), ("MGA", "MG"),
    ("MKD", "MK"), ("MMK", "MM"), ("MNT", "MN"), ("MOP", "MO"), ("MRU", "MR"), ("MUR", "MU"),
    ("MVR", "MV"), ("MWK", "MW"), ("MXN", "MX"), ("MYR", "MY"), ("MZN", "MZ"), ("NAD", "NA"),
    ("NGN", "NG"), ("NIO", "NI"), ("NOK", "NO SJ"), ("NPR", "NP"), ("NZD", "CK NU NZ PN TK"),
    ("OMR", "OM"), ("PAB", "PA"), ("PEN", "PE"), ("PGK", "PG"), ("PHP", "PH"), ("PKR", "PK"),
    ("PLN", "PL"), ("PYG", "PY"), ("QAR", "QA"), ("RON", "RO"), ("RSD", "RS"), ("RUB", "RU"),
    ("RWF", "RW"), ("SAR", "SA"), ("SBD", "SB"), ("SCR", "SC"), ("SDG", "SD"), ("SEK", "SE"),
    ("SGD", "SG"), ("SHP", "SH"), ("SLE", "SL"), ("SOS", "SO"), ("SRD", "SR"), ("SSP", "SS"),
    ("STN", "ST"), ("SYP", "SY"), ("SZL", "SZ"), ("THB", "TH"), ("TJS", "TJ"), ("TMT", "TM"),
    ("TND", "TN"), ("TOP", "TO"), ("TRY", "TR"), ("TTD", "TT"), ("TWD", "TW"), ("TZS", "TZ"),
    ("UAH", "UA"), ("UGX", "UG"), ("USD", "AS BQ EC FM GU IO MH MP PR PW SV TC TL US VG VI"),
    ("UYU", "UY"), ("UZS", "UZ"), ("VES", "VE"), ("VND", "VN"), ("VUV", "VU"), ("WST", "WS"),
    ("XAF", "CF CG CM GA GQ TD"), ("XCD", "AG AI DM GD KN LC MS VC"), ("XCG", "CW SX"),
    ("XOF", "BF BJ CI GW ML NE SN TG"), ("XPF", "NC PF WF"), ("YER", "YE"), ("ZAR", "ZA"),
    ("ZMW", "ZM"), ("ZWG", "ZW"),
];

#[derive(Serialize)]
struct Country {
    code: &'static str,
    currency: &'static str,
}

#[derive(Deserialize)]
struct Settings {
    home_country: Option<String>,
    /// Left as it was when missing.
    show_transit: Option<bool>,
}

pub fn routes() -> Router<AppState> {
    Router::new().route("/", put(update).delete(remove)).route(
        "/countries",
        get(|| async { Json(countries().collect::<Vec<_>>()) }),
    )
}

fn countries() -> impl Iterator<Item = Country> {
    CURRENCIES
        .iter()
        .flat_map(|&(currency, codes)| codes.split(' ').map(move |code| Country { code, currency }))
}

pub fn currency_of(country: &str) -> Option<&'static str> {
    countries().find(|c| c.code == country).map(|c| c.currency)
}

async fn update(
    user: User,
    State(state): State<AppState>,
    Json(input): Json<Settings>,
) -> Result<Json<User>, AppError> {
    if input
        .home_country
        .as_deref()
        .is_some_and(|c| currency_of(c).is_none())
    {
        return Err(AppError::Client(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Pick a country from the list.",
        ));
    }
    let user = sqlx::query_as(
        "UPDATE users SET home_country = $2, show_transit = COALESCE($3, show_transit) WHERE id = $1
         RETURNING id, email, name, home_country, show_transit",
    )
    .bind(user.id)
    .bind(input.home_country)
    .bind(input.show_transit)
    .fetch_one(&state.db)
    .await?;
    Ok(Json(user))
}

/// The app stores require this. Trips they own are deleted for everyone on them. On other trips
/// they stay as a name in the group, like someone who hasn't joined, and their stops stay too.
async fn remove(
    user: User,
    State(state): State<AppState>,
    jar: CookieJar,
) -> Result<(CookieJar, StatusCode), AppError> {
    let mut tx = state.db.begin().await?;
    sqlx::query(
        "DELETE FROM trips WHERE id IN
         (SELECT trip_id FROM trip_members WHERE user_id = $1 AND role = 'owner')",
    )
    .bind(user.id)
    .execute(&mut *tx)
    .await?;
    sqlx::query("DELETE FROM users WHERE id = $1")
        .bind(user.id)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok((clear_cookie(jar), StatusCode::NO_CONTENT))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_country_is_listed_once_with_a_currency_people_can_pick() {
        let pickable = include_str!("../../frontend/src/currencies.ts");
        let mut seen = std::collections::HashSet::new();
        for c in countries() {
            assert!(seen.insert(c.code), "{} is listed twice", c.code);
            assert!(pickable.contains(c.currency), "{} is missing", c.currency);
        }
    }
}
