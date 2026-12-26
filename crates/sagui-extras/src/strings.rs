//! The words of this crate. An outside crate cannot add messages to sagui's
//! catalogue, so it follows the language of the application's locale itself.

// Some are only for screen readers.
#[cfg_attr(not(feature = "a11y"), allow(dead_code))]
pub(crate) struct Strings {
    pub hex_view: &'static str,
    pub copy_hex: &'static str,
    pub copy_text: &'static str,
    pub select_all: &'static str,
    pub no_data: &'static str,
    /// Before a count of bytes.
    pub selected: &'static str,
    pub offset: &'static str,
}

macro_rules! strings {
    ($($name:ident: $text:literal),*) => {
        &Strings { $($name: $text),* }
    };
}

/// English for a language this crate does not know.
pub(crate) fn strings(language_tag: &str) -> &'static Strings {
    match language_tag.split(['-', '_']).next().unwrap_or("") {
        "pt" => strings!(hex_view: "Visualizador hexadecimal", copy_hex: "Copiar como hexadecimal",
            copy_text: "Copiar como texto", select_all: "Selecionar tudo", no_data: "Sem dados",
            selected: "Bytes selecionados", offset: "posição"),
        "es" => strings!(hex_view: "Vista hexadecimal", copy_hex: "Copiar como hexadecimal",
            copy_text: "Copiar como texto", select_all: "Seleccionar todo", no_data: "Sin datos",
            selected: "Bytes seleccionados", offset: "posición"),
        "de" => strings!(hex_view: "Hexansicht", copy_hex: "Als Hex kopieren",
            copy_text: "Als Text kopieren", select_all: "Alles auswählen", no_data: "Keine Daten",
            selected: "Ausgewählte Bytes", offset: "Position"),
        "fr" => strings!(hex_view: "Vue hexadécimale", copy_hex: "Copier en hexadécimal",
            copy_text: "Copier comme texte", select_all: "Tout sélectionner", no_data: "Aucune donnée",
            selected: "Octets sélectionnés", offset: "position"),
        "ja" => strings!(hex_view: "16進ビュー", copy_hex: "16進でコピー",
            copy_text: "テキストとしてコピー", select_all: "すべて選択", no_data: "データなし",
            selected: "選択バイト数", offset: "位置"),
        "zh" => strings!(hex_view: "十六进制视图", copy_hex: "复制为十六进制",
            copy_text: "复制为文本", select_all: "全选", no_data: "无数据",
            selected: "已选字节数", offset: "偏移"),
        _ => strings!(hex_view: "Hex view", copy_hex: "Copy as hex", copy_text: "Copy as text",
            select_all: "Select all", no_data: "No data", selected: "Bytes selected",
            offset: "offset"),
    }
}
