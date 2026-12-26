//! The words of this crate. An outside crate cannot add messages to sagui's
//! catalogue, so it follows the language of the application's locale itself.

// Some are only for screen readers.
#[cfg_attr(not(feature = "a11y"), allow(dead_code))]
pub(crate) struct Strings {
    pub latest: &'static str,
    pub lowest: &'static str,
    pub highest: &'static str,
    pub no_data: &'static str,
    pub chart: &'static str,
    pub trend: &'static str,
}

macro_rules! strings {
    ($latest:literal, $lowest:literal, $highest:literal, $no_data:literal, $chart:literal, $trend:literal) => {
        &Strings {
            latest: $latest,
            lowest: $lowest,
            highest: $highest,
            no_data: $no_data,
            chart: $chart,
            trend: $trend,
        }
    };
}

/// English for a language this crate does not know.
pub(crate) fn strings(language_tag: &str) -> &'static Strings {
    match language_tag.split(['-', '_']).next().unwrap_or("") {
        "pt" => strings!(
            "atual",
            "mínimo",
            "máximo",
            "Sem dados",
            "Gráfico",
            "Tendência"
        ),
        "es" => strings!(
            "último",
            "mínimo",
            "máximo",
            "Sin datos",
            "Gráfico",
            "Tendencia"
        ),
        "de" => strings!(
            "zuletzt",
            "niedrigster",
            "höchster",
            "Keine Daten",
            "Diagramm",
            "Verlauf"
        ),
        "fr" => strings!(
            "dernier",
            "minimum",
            "maximum",
            "Aucune donnée",
            "Graphique",
            "Tendance"
        ),
        "ja" => strings!("最新", "最小", "最大", "データなし", "グラフ", "推移"),
        "zh" => strings!("最新", "最低", "最高", "无数据", "图表", "趋势"),
        _ => strings!("latest", "lowest", "highest", "No data", "Chart", "Trend"),
    }
}
