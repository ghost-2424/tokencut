//! Compresor de contexto y prompts en varios niveles.
//!
//! El compresor trabaja línea por línea y nunca modifica el contenido de los
//! bloques de código (``` ... ```), los identificadores ni las URLs.

use crate::tokens::estimate_tokens;
use std::collections::HashMap;

/// Nivel de compresión.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Level {
    /// Suave: solo limpia espacios, líneas en blanco y separadores decorativos.
    Light,
    /// Equilibrado: además quita relleno y comentarios redundantes y une repeticiones.
    Balanced,
    /// Agresivo: además acorta frases largas y elimina cortesías y muletillas.
    Aggressive,
}

impl Level {
    /// Convierte un texto (`light`, `balanced`, `aggressive`, o sus nombres en
    /// español `suave`, `equilibrado`, `agresivo`) en un nivel.
    pub fn parse(s: &str) -> Option<Level> {
        match s.trim().to_lowercase().as_str() {
            "light" | "suave" | "1" => Some(Level::Light),
            "balanced" | "equilibrado" | "2" => Some(Level::Balanced),
            "aggressive" | "agresivo" | "3" => Some(Level::Aggressive),
            _ => None,
        }
    }

    /// Nombre en inglés, útil para la línea de comandos.
    pub fn name(self) -> &'static str {
        match self {
            Level::Light => "light",
            Level::Balanced => "balanced",
            Level::Aggressive => "aggressive",
        }
    }

    /// Nombre en español, útil para mostrar al usuario.
    pub fn nombre(self) -> &'static str {
        match self {
            Level::Light => "Suave",
            Level::Balanced => "Equilibrado",
            Level::Aggressive => "Agresivo",
        }
    }
}

/// Opciones de compresión.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Options {
    pub level: Level,
    /// Presupuesto máximo de tokens. Si el resultado lo supera, se conservan
    /// solo las líneas con más información.
    pub max_tokens: Option<usize>,
}

impl Default for Options {
    fn default() -> Self {
        Options { level: Level::Balanced, max_tokens: None }
    }
}

/// Resultado de una compresión, con estadísticas.
#[derive(Debug, Clone, PartialEq)]
pub struct CompressionResult {
    pub output: String,
    pub level: Level,
    pub tokens_before: usize,
    pub tokens_after: usize,
    pub chars_before: usize,
    pub chars_after: usize,
    pub lines_before: usize,
    pub lines_after: usize,
    /// `true` si se aplicó el recorte por presupuesto de tokens.
    pub budget_applied: bool,
}

impl CompressionResult {
    /// Tokens ahorrados.
    pub fn tokens_saved(&self) -> usize {
        self.tokens_before.saturating_sub(self.tokens_after)
    }

    /// Porcentaje de tokens ahorrados.
    pub fn percent_saved(&self) -> f64 {
        crate::tokens::savings_percent(self.tokens_before, self.tokens_after)
    }
}

// ---------------------------------------------------------------------------
// Utilidades de texto
// ---------------------------------------------------------------------------

fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

fn collapse_spaces(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut prev_space = false;
    for c in s.chars() {
        if c == ' ' || c == '\t' {
            if !prev_space {
                out.push(' ');
            }
            prev_space = true;
        } else {
            out.push(c);
            prev_space = false;
        }
    }
    out
}

fn leading_ws(s: &str) -> &str {
    let end = s.find(|c: char| c != ' ' && c != '\t').unwrap_or(s.len());
    &s[..end]
}

/// Quita espacios repetidos dentro de la línea, respetando la sangría inicial.
fn tidy_spaces(line: &str) -> String {
    let indent = leading_ws(line);
    let rest = &line[indent.len()..];
    let mut s = String::from(indent);
    s.push_str(collapse_spaces(rest).trim_end());
    // Espacio antes de puntuación: "hola , mundo" -> "hola, mundo".
    let mut out = String::with_capacity(s.len());
    let chars: Vec<char> = s.chars().collect();
    for (i, &c) in chars.iter().enumerate() {
        if c == ' ' && i + 1 < chars.len() && matches!(chars[i + 1], ',' | '.' | ';' | ':' | '!' | '?') {
            let prev_ok = i > 0 && !chars[i - 1].is_whitespace();
            let next_ok = i + 2 >= chars.len() || chars[i + 2].is_whitespace();
            if prev_ok && next_ok {
                continue;
            }
        }
        out.push(c);
    }
    out.trim_end().to_string()
}

fn is_fence(line: &str) -> bool {
    let t = line.trim_start();
    t.starts_with("```") || t.starts_with("~~~")
}

fn is_decorative(line: &str) -> bool {
    let t = line.trim();
    if t.chars().count() < 3 {
        return false;
    }
    let decorative = |c: char| {
        matches!(
            c,
            '=' | '-' | '*' | '_' | '~' | '#' | '+' | '.' | '─' | '━' | '═' | '—' | '–' | '•' | '·' | '/' | '\\' | '<' | '>' | '!'
        )
    };
    let all_dec = t.chars().all(|c| decorative(c) || c == ' ');
    if !all_dec {
        return false;
    }
    // Evita confundir separadores de tablas Markdown (|---|---|) o listas.
    let distinct: Vec<char> = t.chars().filter(|c| *c != ' ').collect();
    distinct.len() >= 3 && distinct.iter().any(|c| !matches!(c, '.' | '/' | '\\'))
}

fn is_table_separator(line: &str) -> bool {
    let t = line.trim();
    t.contains('|') && t.chars().all(|c| matches!(c, '|' | '-' | ':' | ' '))
}

/// Detecta y quita una marca de tiempo al inicio de una línea de log.
fn strip_timestamp(line: &str) -> &str {
    let t = line.trim_start();
    let bytes = t.as_bytes();
    let mut end = 0;
    // Formatos: 2026-12-26 10:00:01, 2026-12-26T10:00:01.123Z, [..], 10:00:01
    let bracketed = t.starts_with('[');
    let s = if bracketed { &t[1..] } else { t };
    let b = s.as_bytes();
    let is_d = |i: usize| i < b.len() && b[i].is_ascii_digit();
    let date = b.len() >= 10 && is_d(0) && is_d(1) && is_d(2) && is_d(3) && (b[4] == b'-' || b[4] == b'/') && is_d(5) && is_d(6) && (b[7] == b'-' || b[7] == b'/') && is_d(8) && is_d(9);
    let mut p = 0;
    if date {
        p = 10;
        if p < b.len() && (b[p] == b' ' || b[p] == b'T') {
            p += 1;
        }
    }
    let time = p + 8 <= b.len() && is_d(p) && is_d(p + 1) && b[p + 2] == b':' && is_d(p + 3) && is_d(p + 4) && b[p + 5] == b':' && is_d(p + 6) && is_d(p + 7);
    if time {
        p += 8;
        if p < b.len() && (b[p] == b'.' || b[p] == b',') {
            p += 1;
            while p < b.len() && b[p].is_ascii_digit() {
                p += 1;
            }
        }
        if p < b.len() && b[p] == b'Z' {
            p += 1;
        }
        if bracketed && p < b.len() && b[p] == b']' {
            p += 1;
        }
        end = p;
    } else if date {
        end = p;
        if bracketed && end < b.len() && b[end] == b']' {
            end += 1;
        }
    }
    let _ = bytes;
    if end == 0 {
        return t;
    }
    s[end..].trim_start()
}

fn normalize_key(line: &str) -> String {
    collapse_spaces(strip_timestamp(line).trim()).to_lowercase()
}

fn is_comment_line(line: &str) -> bool {
    let t = line.trim_start();
    t.starts_with("//") || (t.starts_with("/*") && t.ends_with("*/")) || (t.starts_with("<!--") && t.ends_with("-->"))
}

fn comment_body(line: &str) -> String {
    let t = line.trim();
    let t = t.strip_prefix("//").unwrap_or(t);
    let t = t.strip_prefix("/*").unwrap_or(t);
    let t = t.strip_suffix("*/").unwrap_or(t);
    let t = t.strip_prefix("<!--").unwrap_or(t);
    let t = t.strip_suffix("-->").unwrap_or(t);
    t.trim().to_string()
}

fn is_redundant_comment(line: &str) -> bool {
    if !is_comment_line(line) {
        return false;
    }
    let body = comment_body(line);
    if body.is_empty() || is_decorative(&body) || body.chars().all(|c| !c.is_alphanumeric()) {
        return true;
    }
    let lower = body.to_lowercase();
    const TAGS: &[&str] = &["todo", "fixme", "note", "nota", "warning", "aviso", "safety", "copyright", "license", "licencia", "spdx", "http"];
    if TAGS.iter().any(|t| lower.contains(t)) {
        return false;
    }
    const REDUNDANT: &[&str] = &[
        "import", "imports", "importa", "define", "declare", "declara", "create", "crea", "initialize", "inicializa",
        "set ", "establece", "return", "devuelve", "retorna", "loop", "bucle", "increment", "incrementa", "check if",
        "comprueba si", "verifica si", "end of", "fin de", "start of", "inicio de", "function", "función", "variable",
        "helper", "main", "constructor", "getter", "setter", "aquí", "here", "this ", "esto ", "este ",
    ];
    let words = lower.split_whitespace().count();
    words <= 12 && REDUNDANT.iter().any(|r| lower.starts_with(r) || lower.contains(&format!(" {} ", r)))
}

// ---------------------------------------------------------------------------
// Frases de relleno (español e inglés)
// ---------------------------------------------------------------------------

/// Frases que se eliminan por completo (en minúsculas).
const FILLER_REMOVE: &[&str] = &[
    // Español
    "como modelo de lenguaje de ia,",
    "como modelo de lenguaje,",
    "como una ia,",
    "como ia,",
    "es importante destacar que",
    "es importante mencionar que",
    "es importante señalar que",
    "es importante tener en cuenta que",
    "es importante notar que",
    "cabe destacar que",
    "cabe mencionar que",
    "cabe señalar que",
    "vale la pena mencionar que",
    "vale la pena destacar que",
    "hay que tener en cuenta que",
    "ten en cuenta que",
    "tenga en cuenta que",
    "no está de más decir que",
    "dicho sea de paso,",
    "como ya sabes,",
    "como sabes,",
    "como todos sabemos,",
    "obviamente,",
    "básicamente,",
    "en realidad,",
    "la verdad es que",
    "sinceramente,",
    "por supuesto,",
    "sin lugar a dudas,",
    "en pocas palabras,",
    "dicho de otro modo,",
    "en otras palabras,",
    "por así decirlo,",
    "digamos que",
    "pues bien,",
    "bueno,",
    // Inglés
    "as an ai language model,",
    "as a language model,",
    "as an ai,",
    "it is important to note that",
    "it's important to note that",
    "it is worth noting that",
    "it's worth noting that",
    "it should be noted that",
    "please note that",
    "please be aware that",
    "please keep in mind that",
    "keep in mind that",
    "needless to say,",
    "as you know,",
    "as we all know,",
    "as mentioned before,",
    "as mentioned above,",
    "obviously,",
    "basically,",
    "actually,",
    "in fact,",
    "to be honest,",
    "honestly,",
    "of course,",
    "certainly,",
    "in other words,",
    "that being said,",
    "with that said,",
    "at the end of the day,",
    "for what it's worth,",
    "i hope this helps.",
    "hope this helps!",
    "hope this helps.",
];

/// Frases largas que se sustituyen por otras más cortas.
const FILLER_REPLACE: &[(&str, &str)] = &[
    // Español
    ("debido al hecho de que", "porque"),
    ("por el hecho de que", "porque"),
    ("a pesar del hecho de que", "aunque"),
    ("con el fin de", "para"),
    ("con el objetivo de", "para"),
    ("con la finalidad de", "para"),
    ("a fin de", "para"),
    ("en el caso de que", "si"),
    ("en caso de que", "si"),
    ("en el momento en que", "cuando"),
    ("en la mayoría de los casos", "normalmente"),
    ("en la actualidad", "hoy"),
    ("hoy en día", "hoy"),
    ("en este momento", "ahora"),
    ("en un futuro cercano", "pronto"),
    ("tiene la capacidad de", "puede"),
    ("tienen la capacidad de", "pueden"),
    ("es capaz de", "puede"),
    ("son capaces de", "pueden"),
    ("lleva a cabo", "realiza"),
    ("llevar a cabo", "realizar"),
    ("da comienzo a", "inicia"),
    ("hace uso de", "usa"),
    ("hacer uso de", "usar"),
    ("un gran número de", "muchos"),
    ("una gran cantidad de", "muchos"),
    ("la mayor parte de", "casi todo"),
    ("con respecto a", "sobre"),
    ("en relación con", "sobre"),
    ("por medio de", "mediante"),
    ("a través de", "mediante"),
    ("de manera rápida", "rápido"),
    ("de forma rápida", "rápido"),
    ("de manera sencilla", "fácil"),
    ("de forma sencilla", "fácil"),
    // Inglés
    ("due to the fact that", "because"),
    ("owing to the fact that", "because"),
    ("in spite of the fact that", "although"),
    ("despite the fact that", "although"),
    ("in order to", "to"),
    ("in the event that", "if"),
    ("at this point in time", "now"),
    ("at the present time", "now"),
    ("in the near future", "soon"),
    ("for the purpose of", "for"),
    ("with regard to", "about"),
    ("with respect to", "about"),
    ("in regard to", "about"),
    ("a large number of", "many"),
    ("a great deal of", "much"),
    ("the majority of", "most"),
    ("has the ability to", "can"),
    ("have the ability to", "can"),
    ("is able to", "can"),
    ("are able to", "can"),
    ("in a timely manner", "promptly"),
    ("on a regular basis", "regularly"),
    ("prior to", "before"),
    ("subsequent to", "after"),
    ("in the process of", "while"),
    ("take into consideration", "consider"),
    ("make use of", "use"),
    ("makes use of", "uses"),
];

/// Cortesías y muletillas que solo se quitan en el nivel agresivo.
const AGGRESSIVE_REMOVE: &[&str] = &[
    "por favor,",
    "por favor",
    "porfa,",
    "¿podrías",
    "podrías",
    "¿puedes",
    "hola,",
    "hola!",
    "¡hola!",
    "please,",
    "please",
    "kindly",
    "thank you.",
    "thanks!",
    "i would like you to",
    "i'd like you to",
    "i want you to",
    "i need you to",
    "could you please",
    "can you please",
    "would you please",
    "could you",
    "can you",
    "would you",
    "hello,",
    "hi,",
];

/// Protege URLs y código en línea (`...`) para que las frases de relleno no los toquen.
fn protect_spans(line: &str) -> (String, Vec<String>) {
    let chars: Vec<char> = line.chars().collect();
    let mut out = String::new();
    let mut saved = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        let rest: String = chars[i..].iter().collect();
        if chars[i] == '`' {
            if let Some(close) = chars[i + 1..].iter().position(|&c| c == '`') {
                let span: String = chars[i..i + close + 2].iter().collect();
                out.push_str(&format!("\u{E000}{}\u{E001}", saved.len()));
                saved.push(span);
                i += close + 2;
                continue;
            }
        }
        if rest.starts_with("http://") || rest.starts_with("https://") || rest.starts_with("www.") {
            let mut j = i;
            while j < chars.len() && !chars[j].is_whitespace() {
                j += 1;
            }
            let span: String = chars[i..j].iter().collect();
            out.push_str(&format!("\u{E000}{}\u{E001}", saved.len()));
            saved.push(span);
            i = j;
            continue;
        }
        out.push(chars[i]);
        i += 1;
    }
    (out, saved)
}

fn restore_spans(line: &str, saved: &[String]) -> String {
    let mut out = line.to_string();
    for (i, s) in saved.iter().enumerate() {
        out = out.replace(&format!("\u{E000}{}\u{E001}", i), s);
    }
    out
}

/// Busca `needle` (en minúsculas) dentro de `lower` respetando límites de palabra.
fn find_phrase(lower: &str, needle: &str, from: usize) -> Option<usize> {
    let mut start = from;
    while let Some(pos) = lower[start..].find(needle) {
        let at = start + pos;
        let before_ok = lower[..at].chars().next_back().map(|c| !is_word(c)).unwrap_or(true);
        let after = at + needle.len();
        let needle_ends_word = needle.chars().next_back().map(is_word).unwrap_or(false);
        let after_ok = !needle_ends_word || lower[after..].chars().next().map(|c| !is_word(c)).unwrap_or(true);
        if before_ok && after_ok {
            return Some(at);
        }
        start = at + needle.len().max(1);
        if start >= lower.len() {
            break;
        }
    }
    None
}

fn capitalize_first(s: &str) -> String {
    let indent = leading_ws(s).to_string();
    let rest = &s[indent.len()..];
    let mut chars = rest.chars();
    match chars.next() {
        Some(c) if c.is_lowercase() => format!("{}{}{}", indent, c.to_uppercase(), chars.as_str()),
        _ => s.to_string(),
    }
}

/// Posición (en bytes) donde empieza el contenido de la línea, saltando sangría y viñetas.
fn content_start(text: &str) -> usize {
    let mut i = leading_ws(text).len();
    let rest = &text[i..];
    for bullet in ["- ", "* ", "+ ", "> "] {
        if rest.starts_with(bullet) {
            i += bullet.len();
            break;
        }
    }
    // Listas numeradas: "1. " o "1) ".
    let rest = &text[i..];
    let digits = rest.chars().take_while(|c| c.is_ascii_digit()).count();
    if digits > 0 {
        let after = &rest[digits..];
        if after.starts_with(". ") || after.starts_with(") ") {
            i += digits + 2;
        }
    }
    i
}

/// ¿La posición `at` está al comienzo de una oración?
fn at_sentence_start(text: &str, at: usize) -> bool {
    let before = text[..at].trim_end();
    if before.len() <= content_start(text) {
        return true;
    }
    before.ends_with('.') || before.ends_with('!') || before.ends_with('?') || before.ends_with(':')
}

fn capitalize_at(text: &str, at: usize) -> String {
    let mut idx = at;
    while idx < text.len() && text[idx..].starts_with(' ') {
        idx += 1;
    }
    let mut chars = text[idx..].chars();
    match chars.next() {
        Some(c) if c.is_lowercase() => format!("{}{}{}", &text[..idx], c.to_uppercase(), chars.as_str()),
        _ => text.to_string(),
    }
}

fn apply_phrases(line: &str, level: Level) -> String {
    if level == Level::Light {
        return line.to_string();
    }
    if line.trim_start().starts_with('|') {
        // Las filas de tablas Markdown conservan su alineación.
        return line.to_string();
    }
    let (protected, saved) = protect_spans(line);
    let mut text = protected;
    let mut capitalize_positions: Vec<usize> = Vec::new();

    // 1. Eliminar frases de relleno.
    for phrase in FILLER_REMOVE {
        loop {
            let lower = text.to_lowercase();
            if !same_boundaries(&lower, &text) {
                break;
            }
            let Some(at) = find_phrase(&lower, phrase, 0) else { break };
            let mut end = at + phrase.len();
            // Consume una coma que seguía a la frase: "Cabe destacar que, si..." -> "Si..."
            if text[end..].starts_with(',') {
                end += 1;
            }
            let sentence_start = at_sentence_start(&text, at);
            text = format!("{}{}", &text[..at], text[end..].trim_start_matches(' '));
            if sentence_start {
                capitalize_positions.push(at);
            }
        }
    }

    // 2. Sustituir frases largas por cortas.
    for (long, short) in FILLER_REPLACE {
        loop {
            let lower = text.to_lowercase();
            if !same_boundaries(&lower, &text) {
                break;
            }
            let Some(at) = find_phrase(&lower, long, 0) else { break };
            let end = at + long.len();
            let starts_upper = text[at..].chars().next().map(|c| c.is_uppercase()).unwrap_or(false);
            let replacement = if starts_upper { capitalize_first(short) } else { short.to_string() };
            text = format!("{}{}{}", &text[..at], replacement, &text[end..]);
        }
    }

    // 3. Nivel agresivo: cortesías.
    if level == Level::Aggressive {
        for phrase in AGGRESSIVE_REMOVE {
            loop {
                let lower = text.to_lowercase();
                if !same_boundaries(&lower, &text) {
                    break;
                }
                let Some(at) = find_phrase(&lower, phrase, 0) else { break };
                let mut end = at + phrase.len();
                if text[end..].starts_with(',') {
                    end += 1;
                }
                let sentence_start = at_sentence_start(&text, at);
                text = format!("{}{}", &text[..at], text[end..].trim_start_matches(' '));
                if sentence_start {
                    capitalize_positions.push(at);
                }
            }
        }
        // Signos de interrogación de apertura/cierre sueltos tras quitar "¿podrías".
        text = text.replace(" ?", "?").replace("¿?", "?").replace("¿ ", "");
        if text.trim_start().starts_with('¿') && !text.contains('?') {
            text = text.replacen('¿', "", 1);
        }
    }

    let mut cleaned = tidy_spaces(&text);
    // Restos de puntuación al inicio del contenido: "- , hola" -> "- hola".
    let cs = content_start(&cleaned);
    let body = cleaned[cs..].trim_start_matches([',', ' ']).to_string();
    cleaned = format!("{}{}", &cleaned[..cs], body);

    // Recapitaliza solo donde se quitó una frase al inicio de una oración.
    if !capitalize_positions.is_empty() {
        let cs = content_start(&cleaned);
        cleaned = capitalize_at(&cleaned, cs);
        // Oraciones internas: ". palabra" -> ". Palabra" cuando la frase quitada abría la oración.
        let mut out = String::new();
        let chars: Vec<char> = cleaned.chars().collect();
        for (i, &c) in chars.iter().enumerate() {
            if c.is_lowercase() && i >= 2 && chars[i - 1] == ' ' && matches!(chars[i - 2], '.' | '!' | '?') {
                out.extend(c.to_uppercase());
            } else {
                out.push(c);
            }
        }
        cleaned = out;
    }
    restore_spans(&cleaned, &saved)
}

/// Comprueba que pasar a minúsculas no cambió las posiciones de los bytes.
fn same_boundaries(lower: &str, original: &str) -> bool {
    lower.len() == original.len()
        && lower.char_indices().map(|(i, _)| i).eq(original.char_indices().map(|(i, _)| i))
}

// ---------------------------------------------------------------------------
// Pipeline principal
// ---------------------------------------------------------------------------

#[derive(Clone)]
struct Line {
    text: String,
    code: bool,
    fence: bool,
}

fn mark_lines(input: &str) -> Vec<Line> {
    let mut out = Vec::new();
    let mut in_code = false;
    for raw in input.replace("\r\n", "\n").replace('\r', "\n").split('\n') {
        let fence = is_fence(raw);
        if fence {
            out.push(Line { text: raw.trim_end().to_string(), code: true, fence: true });
            in_code = !in_code;
            continue;
        }
        out.push(Line { text: if in_code { raw.trim_end().to_string() } else { raw.to_string() }, code: in_code, fence: false });
    }
    out
}

fn is_blank(l: &Line) -> bool {
    !l.code && l.text.trim().is_empty()
}

/// Une líneas consecutivas repetidas (ignorando marcas de tiempo).
fn dedupe_consecutive(lines: Vec<Line>) -> Vec<Line> {
    let mut out: Vec<Line> = Vec::new();
    let mut i = 0;
    while i < lines.len() {
        let cur = &lines[i];
        if cur.code || cur.text.trim().is_empty() {
            out.push(cur.clone());
            i += 1;
            continue;
        }
        let key = normalize_key(&cur.text);
        let mut j = i + 1;
        while j < lines.len() && !lines[j].code && !lines[j].text.trim().is_empty() && normalize_key(&lines[j].text) == key {
            j += 1;
        }
        let count = j - i;
        if count > 1 && !key.is_empty() {
            let mut l = cur.clone();
            l.text = format!("{} [×{} repetido]", cur.text.trim_end(), count);
            out.push(l);
        } else {
            out.push(cur.clone());
        }
        i = j;
    }
    out
}

/// Marca párrafos repetidos (separados por líneas en blanco) que no son consecutivos.
fn dedupe_paragraphs(lines: Vec<Line>) -> Vec<Line> {
    // Divide en párrafos.
    let mut paragraphs: Vec<Vec<Line>> = Vec::new();
    let mut current: Vec<Line> = Vec::new();
    for l in lines {
        if is_blank(&l) {
            if !current.is_empty() {
                paragraphs.push(std::mem::take(&mut current));
            }
            paragraphs.push(vec![l]);
        } else {
            current.push(l);
        }
    }
    if !current.is_empty() {
        paragraphs.push(current);
    }

    let key_of = |p: &Vec<Line>| -> Option<String> {
        if p.iter().all(is_blank) || p.iter().any(|l| l.code) {
            return None;
        }
        let k = p.iter().map(|l| normalize_key(&l.text)).collect::<Vec<_>>().join("\n");
        if k.chars().count() < 40 {
            None
        } else {
            Some(k)
        }
    };

    let mut counts: HashMap<String, usize> = HashMap::new();
    for p in &paragraphs {
        if let Some(k) = key_of(p) {
            *counts.entry(k).or_insert(0) += 1;
        }
    }
    let mut seen: HashMap<String, bool> = HashMap::new();
    let mut out: Vec<Line> = Vec::new();
    for p in paragraphs {
        if let Some(k) = key_of(&p) {
            let total = *counts.get(&k).unwrap_or(&1);
            if total > 1 {
                if seen.contains_key(&k) {
                    // Se omite el párrafo repetido y la línea en blanco previa sobrante.
                    while out.last().map(is_blank).unwrap_or(false) {
                        out.pop();
                    }
                    out.push(Line { text: String::new(), code: false, fence: false });
                    continue;
                }
                seen.insert(k, true);
                let mut p = p;
                if let Some(last) = p.last_mut() {
                    last.text = format!("{} [×{} repetido]", last.text.trim_end(), total);
                }
                out.extend(p);
                continue;
            }
        }
        out.extend(p);
    }
    out
}

/// Comprime un texto con las opciones indicadas.
pub fn compress(input: &str, options: &Options) -> CompressionResult {
    let level = options.level;
    let tokens_before = estimate_tokens(input);
    let chars_before = input.chars().count();
    let lines_before = if input.is_empty() { 0 } else { input.lines().count() };

    let mut lines = mark_lines(input);

    // 1. Espacios finales, espacios repetidos y separadores decorativos.
    for l in lines.iter_mut() {
        if l.code {
            continue;
        }
        l.text = l.text.trim_end().to_string();
        if is_table_separator(&l.text) {
            continue;
        }
        if is_decorative(&l.text) {
            l.text = String::new();
            continue;
        }
        if level != Level::Light && !l.text.trim_start().starts_with('|') {
            l.text = tidy_spaces(&l.text);
        }
    }

    // 2. Comentarios redundantes y frases de relleno.
    if level != Level::Light {
        lines.retain(|l| l.code || !is_redundant_comment(&l.text));
        for l in lines.iter_mut() {
            if !l.code {
                l.text = apply_phrases(&l.text, level);
            }
        }
    }

    // 3. Repeticiones.
    lines = dedupe_consecutive(lines);
    if level != Level::Light {
        lines = dedupe_paragraphs(lines);
    }

    // 4. Líneas en blanco excesivas.
    let max_blank = if level == Level::Aggressive { 0 } else { 1 };
    let mut compact: Vec<Line> = Vec::new();
    let mut blanks = 0;
    for l in lines {
        if is_blank(&l) {
            blanks += 1;
            if blanks <= max_blank && !compact.is_empty() {
                compact.push(l);
            }
        } else {
            blanks = 0;
            compact.push(l);
        }
    }
    while compact.last().map(is_blank).unwrap_or(false) {
        compact.pop();
    }

    let mut budget_applied = false;
    if let Some(max) = options.max_tokens {
        let joined = join_lines(&compact);
        if estimate_tokens(&joined) > max {
            compact = trim_to_budget(compact, max);
            budget_applied = true;
        }
    }

    let output = join_lines(&compact);
    let tokens_after = estimate_tokens(&output);
    CompressionResult {
        output,
        level,
        tokens_before,
        tokens_after,
        chars_before,
        chars_after: 0,
        lines_before,
        lines_after: 0,
        budget_applied: false,
    }
    .with_counts()
    .with_budget(budget_applied)
}

impl CompressionResult {
    fn with_counts(mut self) -> Self {
        self.chars_after = self.output.chars().count();
        self.lines_after = if self.output.is_empty() { 0 } else { self.output.lines().count() };
        self
    }
    fn with_budget(mut self, b: bool) -> Self {
        self.budget_applied = b;
        self
    }
}

fn join_lines(lines: &[Line]) -> String {
    let mut s = lines.iter().map(|l| l.text.as_str()).collect::<Vec<_>>().join("\n");
    if !s.is_empty() {
        s.push('\n');
    }
    s
}

/// Puntaje de información de una línea: más alto = más importante conservar.
fn signal_score(line: &Line, index: usize, total: usize) -> f64 {
    let t = line.text.trim();
    if t.is_empty() {
        // Las líneas en blanco dentro de un bloque de código forman parte del código.
        return if line.code { 6.0 } else { -5.0 };
    }
    let mut score = 1.0;
    if line.code {
        score += 4.0;
    }
    if t.starts_with('#') {
        score += 3.0; // encabezados
    }
    if t.contains("http://") || t.contains("https://") {
        score += 2.0;
    }
    if t.chars().any(|c| c.is_ascii_digit()) {
        score += 1.5; // datos, cifras, fechas
    }
    let upper = t.to_uppercase();
    if ["ERROR", "WARN", "FATAL", "CRITICAL", "IMPORTANTE", "IMPORTANT", "DEBE", "MUST", "NUNCA", "NEVER", "SIEMPRE", "ALWAYS"]
        .iter()
        .any(|k| upper.contains(k))
    {
        score += 3.0;
    }
    if t.contains('_') || t.contains("::") || t.contains("()") {
        score += 1.0; // identificadores
    }
    if t.starts_with("- ") || t.starts_with("* ") || t.chars().next().map(|c| c.is_ascii_digit()).unwrap_or(false) && t.contains(". ") {
        score += 0.5;
    }
    if index == 0 || index + 1 == total {
        score += 2.5; // primera y última línea suelen dar contexto
    }
    if t.contains("[×") {
        score += 1.0;
    }
    // Penaliza líneas muy largas de poco valor relativo por token.
    let toks = estimate_tokens(t).max(1) as f64;
    score + (score / toks) * 2.0
}

fn trim_to_budget(lines: Vec<Line>, max: usize) -> Vec<Line> {
    let total = lines.len();
    let mut scored: Vec<(usize, f64)> = lines
        .iter()
        .enumerate()
        .map(|(i, l)| (i, signal_score(l, i, total)))
        .collect();
    // Menor puntaje primero; en empate, se descartan antes las líneas del final.
    scored.sort_by(|a, b| a.1.partial_cmp(&b.1).unwrap_or(std::cmp::Ordering::Equal).then(b.0.cmp(&a.0)));

    let mut keep = vec![true; total];
    let mut order = scored.into_iter().map(|(i, _)| i);
    loop {
        let current: Vec<Line> = lines.iter().zip(&keep).filter(|(_, k)| **k).map(|(l, _)| l.clone()).collect();
        if estimate_tokens(&join_lines(&current)) <= max {
            break;
        }
        match order.next() {
            Some(i) => keep[i] = false,
            None => break,
        }
    }

    // Reconstruye, cerrando bloques de código que quedaron abiertos.
    let mut out: Vec<Line> = Vec::new();
    let mut removed_any = false;
    let mut in_code = false;
    let mut fence_text = String::from("```");
    for (i, l) in lines.iter().enumerate() {
        if !keep[i] {
            if !removed_any && !l.code {
                // marcador discreto de recorte
            }
            removed_any = true;
            if l.fence {
                in_code = !in_code;
            }
            continue;
        }
        if removed_any && !l.code && !out.is_empty() && !is_blank(l) {
            out.push(Line { text: "[…]".to_string(), code: false, fence: false });
        }
        removed_any = false;
        if l.fence {
            in_code = !in_code;
            fence_text = l.text.trim().chars().take(3).collect();
        }
        out.push(l.clone());
    }
    if in_code {
        out.push(Line { text: fence_text, code: true, fence: true });
    }
    // Si aún supera el presupuesto (por marcadores), elimina marcadores.
    while estimate_tokens(&join_lines(&out)) > max && out.iter().any(|l| l.text == "[…]") {
        if let Some(pos) = out.iter().rposition(|l| l.text == "[…]") {
            out.remove(pos);
        }
    }
    out
}

/// Atajo: comprime con un nivel y sin presupuesto.
pub fn compress_with_level(input: &str, level: Level) -> CompressionResult {
    compress(input, &Options { level, max_tokens: None })
}
