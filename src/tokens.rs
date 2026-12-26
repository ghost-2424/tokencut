//! Estimador heurístico rápido de tokens y calculadora de ahorro en USD.
//!
//! No usa ningún tokenizador externo: aplica reglas parecidas a las de los
//! tokenizadores BPE modernos (palabras cortas = 1 token, palabras largas se
//! parten en trozos, los números se agrupan de a 3 dígitos, cada signo de
//! puntuación cuenta y los saltos de línea cuentan como token).

/// Precios de referencia de **entrada** por cada millón de tokens (USD).
/// Son valores orientativos para comparar; revisa siempre la tarifa vigente
/// de cada proveedor.
pub const MODELS: &[(&str, f64)] = &[
    ("GPT-4o", 2.50),
    ("GPT-4o mini", 0.15),
    ("Claude 3.5 Sonnet", 3.00),
    ("Gemini 1.5 Pro", 1.25),
    ("Gemini 1.5 Flash", 0.075),
];

fn is_word_char(c: char) -> bool {
    c.is_alphanumeric() && !c.is_ascii_digit() || c == '_'
}

/// Estima cuántos tokens ocupa un texto.
pub fn estimate_tokens(text: &str) -> usize {
    let chars: Vec<char> = text.chars().collect();
    let n = chars.len();
    let mut i = 0;
    let mut tokens = 0usize;

    while i < n {
        let c = chars[i];
        if c == '\n' {
            tokens += 1;
            i += 1;
        } else if c.is_whitespace() {
            // Los espacios se pegan al token siguiente (como en BPE), salvo
            // las rachas largas de espacios, que sí cuestan tokens.
            let start = i;
            while i < n && chars[i].is_whitespace() && chars[i] != '\n' {
                i += 1;
            }
            let run = i - start;
            if run >= 4 {
                tokens += run / 4;
            }
        } else if c.is_ascii_digit() {
            let start = i;
            while i < n && chars[i].is_ascii_digit() {
                i += 1;
            }
            let len = i - start;
            tokens += len.div_ceil(3);
        } else if is_word_char(c) {
            let start = i;
            while i < n && is_word_char(chars[i]) && !chars[i].is_ascii_digit() {
                i += 1;
            }
            let len = i - start;
            tokens += if len <= 6 { 1 } else { 1 + (len - 6).div_ceil(5) };
        } else {
            // Signos de puntuación y símbolos.
            tokens += 1;
            i += 1;
        }
    }
    tokens
}

/// Costo en USD de enviar `tokens` tokens de entrada con una tarifa dada
/// (USD por millón de tokens).
pub fn cost_usd(tokens: usize, usd_per_million: f64) -> f64 {
    tokens as f64 * usd_per_million / 1_000_000.0
}

/// Porcentaje de tokens ahorrados entre `before` y `after`.
pub fn savings_percent(before: usize, after: usize) -> f64 {
    if before == 0 || after >= before {
        return 0.0;
    }
    (before - after) as f64 * 100.0 / before as f64
}

/// Ahorro estimado para un modelo concreto.
#[derive(Debug, Clone, PartialEq)]
pub struct ModelSavings {
    pub model: &'static str,
    pub usd_per_million: f64,
    /// Costo antes de comprimir, por cada petición.
    pub cost_before: f64,
    /// Costo después de comprimir, por cada petición.
    pub cost_after: f64,
    /// Ahorro por cada petición.
    pub saved_per_request: f64,
}

/// Calcula el ahorro por petición para todos los modelos de referencia.
pub fn savings_by_model(before: usize, after: usize) -> Vec<ModelSavings> {
    MODELS
        .iter()
        .map(|&(model, price)| {
            let cost_before = cost_usd(before, price);
            let cost_after = cost_usd(after, price);
            ModelSavings {
                model,
                usd_per_million: price,
                cost_before,
                cost_after,
                saved_per_request: (cost_before - cost_after).max(0.0),
            }
        })
        .collect()
}

/// Ahorro mensual estimado si se envía el mismo prompt `requests_per_month` veces.
pub fn monthly_savings(before: usize, after: usize, usd_per_million: f64, requests_per_month: usize) -> f64 {
    let saved = before.saturating_sub(after);
    cost_usd(saved, usd_per_million) * requests_per_month as f64
}
