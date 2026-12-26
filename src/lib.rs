//! # TokenCut
//!
//! Compresor de contexto y prompts para IA, escrito en Rust puro y sin
//! dependencias externas. Reduce tokens (y costos) eliminando relleno,
//! repeticiones y ruido, sin tocar bloques de código, identificadores ni URLs.
//!
//! ```
//! use tokencut::{compress_with_level, Level};
//!
//! let r = compress_with_level("Hola.\n\n\n\nMundo.   ", Level::Balanced);
//! assert!(r.tokens_after <= r.tokens_before);
//! ```

pub mod compressor;
pub mod tokens;

pub use compressor::{compress, compress_with_level, CompressionResult, Level, Options};
pub use tokens::{cost_usd, estimate_tokens, monthly_savings, savings_by_model, savings_percent, ModelSavings, MODELS};

/// Versión del proyecto.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// Estadísticas de un texto sin comprimirlo.
#[derive(Debug, Clone, PartialEq)]
pub struct TextStats {
    pub tokens: usize,
    pub chars: usize,
    pub words: usize,
    pub lines: usize,
}

/// Calcula estadísticas básicas de un texto.
pub fn stats(text: &str) -> TextStats {
    TextStats {
        tokens: estimate_tokens(text),
        chars: text.chars().count(),
        words: text.split_whitespace().count(),
        lines: if text.is_empty() { 0 } else { text.lines().count() },
    }
}

/// Compara los tres niveles sobre el mismo texto.
pub fn compare_levels(text: &str) -> Vec<CompressionResult> {
    [Level::Light, Level::Balanced, Level::Aggressive]
        .iter()
        .map(|&level| compress_with_level(text, level))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    // ----- tokens -----

    #[test]
    fn empty_text_has_zero_tokens() {
        assert_eq!(estimate_tokens(""), 0);
    }

    #[test]
    fn short_words_count_as_one_token() {
        assert_eq!(estimate_tokens("hola mundo"), 2);
    }

    #[test]
    fn long_words_are_split() {
        assert!(estimate_tokens("internacionalización") > 1);
    }

    #[test]
    fn punctuation_counts() {
        assert_eq!(estimate_tokens("hola, mundo."), 4);
    }

    #[test]
    fn newlines_count_as_tokens() {
        assert_eq!(estimate_tokens("a\nb"), 3);
    }

    #[test]
    fn digits_group_by_three() {
        assert_eq!(estimate_tokens("123456"), 2);
    }

    #[test]
    fn tokens_grow_with_text() {
        let a = estimate_tokens("El servidor responde.");
        let b = estimate_tokens("El servidor responde. El servidor responde.");
        assert!(b > a);
    }

    #[test]
    fn cost_is_proportional() {
        let c = cost_usd(1_000_000, 2.5);
        assert!((c - 2.5).abs() < 1e-9);
        assert_eq!(cost_usd(0, 2.5), 0.0);
    }

    #[test]
    fn savings_percent_handles_edges() {
        assert_eq!(savings_percent(0, 0), 0.0);
        assert_eq!(savings_percent(100, 120), 0.0);
        assert!((savings_percent(200, 100) - 50.0).abs() < 1e-9);
    }

    #[test]
    fn savings_by_model_covers_all_models() {
        let s = savings_by_model(1000, 500);
        assert_eq!(s.len(), MODELS.len());
        for m in s {
            assert!(m.saved_per_request > 0.0);
            assert!(m.cost_after < m.cost_before);
        }
    }

    #[test]
    fn monthly_savings_scales() {
        let one = monthly_savings(1000, 500, 2.5, 1);
        let many = monthly_savings(1000, 500, 2.5, 1000);
        assert!((many - one * 1000.0).abs() < 1e-9);
    }

    // ----- niveles -----

    #[test]
    fn level_parse_accepts_english_and_spanish() {
        assert_eq!(Level::parse("light"), Some(Level::Light));
        assert_eq!(Level::parse("Suave"), Some(Level::Light));
        assert_eq!(Level::parse("BALANCED"), Some(Level::Balanced));
        assert_eq!(Level::parse("equilibrado"), Some(Level::Balanced));
        assert_eq!(Level::parse("aggressive"), Some(Level::Aggressive));
        assert_eq!(Level::parse("agresivo"), Some(Level::Aggressive));
        assert_eq!(Level::parse("otro"), None);
    }

    #[test]
    fn default_options_use_balanced() {
        let o = Options::default();
        assert_eq!(o.level, Level::Balanced);
        assert_eq!(o.max_tokens, None);
    }

    // ----- limpieza básica -----

    #[test]
    fn trims_trailing_spaces() {
        let r = compress_with_level("hola   \nmundo\t\n", Level::Light);
        assert_eq!(r.output, "hola\nmundo\n");
    }

    #[test]
    fn collapses_blank_lines() {
        let r = compress_with_level("a\n\n\n\n\nb", Level::Light);
        assert_eq!(r.output, "a\n\nb\n");
    }

    #[test]
    fn aggressive_removes_blank_lines() {
        let r = compress_with_level("a\n\nb\n\nc", Level::Aggressive);
        assert_eq!(r.output, "a\nb\nc\n");
    }

    #[test]
    fn removes_decorative_dividers() {
        let r = compress_with_level("Titulo\n==========\nTexto\n----------\n-----\nFin", Level::Light);
        assert!(!r.output.contains("===="));
        assert!(!r.output.contains("-----"));
        assert!(r.output.contains("Titulo"));
        assert!(r.output.contains("Fin"));
    }

    #[test]
    fn keeps_markdown_table_separators() {
        let input = "| a | b |\n|---|---|\n| 1 | 2 |";
        let r = compress_with_level(input, Level::Balanced);
        assert!(r.output.contains("|---|---|"));
    }

    #[test]
    fn normalizes_windows_line_endings() {
        let r = compress_with_level("a\r\nb\r\n", Level::Light);
        assert_eq!(r.output, "a\nb\n");
    }

    #[test]
    fn collapses_repeated_inner_spaces_when_balanced() {
        let r = compress_with_level("hola    mundo", Level::Balanced);
        assert_eq!(r.output, "hola mundo\n");
    }

    #[test]
    fn preserves_indentation() {
        let r = compress_with_level("lista:\n    - uno\n    - dos", Level::Balanced);
        assert!(r.output.contains("\n    - uno"));
    }

    // ----- repeticiones -----

    #[test]
    fn dedupes_consecutive_lines() {
        let r = compress_with_level("retry\nretry\nretry\nok", Level::Light);
        assert_eq!(r.output, "retry [×3 repetido]\nok\n");
    }

    #[test]
    fn dedupes_log_lines_with_different_timestamps() {
        let input = "2026-12-26 10:00:01 INFO health check ok\n2026-12-26 10:00:06 INFO health check ok\n2026-12-26 10:00:11 INFO health check ok\n2026-12-26 10:00:12 ERROR db down";
        let r = compress_with_level(input, Level::Balanced);
        assert!(r.output.contains("[×3 repetido]"), "{}", r.output);
        assert!(r.output.contains("ERROR db down"));
        assert!(r.output.starts_with("2026-12-26 10:00:01"));
    }

    #[test]
    fn dedupes_bracketed_iso_timestamps() {
        let input = "[2026-12-26T10:00:01.123Z] ping\n[2026-12-26T10:00:02.500Z] ping";
        let r = compress_with_level(input, Level::Light);
        assert!(r.output.contains("[×2 repetido]"), "{}", r.output);
    }

    #[test]
    fn dedupes_repeated_paragraphs() {
        let p = "Este es un párrafo de instrucciones muy largo que se repite varias veces en el documento.";
        let input = format!("{}\n\nOtro párrafo distinto con contenido propio y suficiente longitud.\n\n{}\n\nFinal.", p, p);
        let r = compress_with_level(&input, Level::Balanced);
        assert_eq!(r.output.matches("Este es un párrafo").count(), 1, "{}", r.output);
        assert!(r.output.contains("[×2 repetido]"));
        assert!(r.output.contains("Final."));
    }

    #[test]
    fn light_does_not_dedupe_paragraphs() {
        let p = "Este es un párrafo de instrucciones muy largo que se repite varias veces en el documento.";
        let input = format!("{}\n\nOtro párrafo distinto con contenido propio y suficiente longitud.\n\n{}", p, p);
        let r = compress_with_level(&input, Level::Light);
        assert_eq!(r.output.matches("Este es un párrafo").count(), 2);
    }

    // ----- relleno -----

    #[test]
    fn removes_spanish_filler() {
        let r = compress_with_level("Es importante destacar que el sistema funciona.", Level::Balanced);
        assert_eq!(r.output, "El sistema funciona.\n");
    }

    #[test]
    fn removes_english_filler() {
        let r = compress_with_level("It is important to note that the server is down.", Level::Balanced);
        assert_eq!(r.output, "The server is down.\n");
    }

    #[test]
    fn replaces_long_phrases() {
        let r = compress_with_level("Usa esto con el fin de ahorrar, due to the fact that it works.", Level::Balanced);
        assert!(r.output.contains("para ahorrar"), "{}", r.output);
        assert!(r.output.contains("because it works"), "{}", r.output);
    }

    #[test]
    fn light_keeps_filler() {
        let r = compress_with_level("Cabe destacar que funciona.", Level::Light);
        assert!(r.output.contains("Cabe destacar"));
    }

    #[test]
    fn aggressive_removes_politeness() {
        let r = compress_with_level("Hola, ¿podrías por favor resumir este texto? Muchas gracias.", Level::Aggressive);
        assert!(!r.output.to_lowercase().contains("por favor"), "{}", r.output);
        assert!(r.output.to_lowercase().contains("resumir este texto"), "{}", r.output);
    }

    #[test]
    fn balanced_keeps_politeness() {
        let r = compress_with_level("Por favor resume este texto.", Level::Balanced);
        assert!(r.output.to_lowercase().contains("por favor"));
    }

    #[test]
    fn filler_respects_word_boundaries() {
        let r = compress_with_level("La palabra pleaseholder no cambia.", Level::Aggressive);
        assert!(r.output.contains("pleaseholder"), "{}", r.output);
    }

    // ----- preservación -----

    #[test]
    fn preserves_code_blocks() {
        let input = "Texto\n\n```rust\nfn main() {\n    // create the variable\n    let x   =   1;   \n\n\n\n    println!(\"básicamente, {}\", x);\n}\n```\n\nFin";
        let r = compress_with_level(input, Level::Aggressive);
        assert!(r.output.contains("    let x   =   1;"), "{}", r.output);
        assert!(r.output.contains("// create the variable"));
        assert!(r.output.contains("básicamente, {}"));
        assert!(r.output.contains("\n\n\n\n    println"));
    }

    #[test]
    fn preserves_urls() {
        let input = "Visita https://example.com/in-order-to/please para más datos.";
        let r = compress_with_level(input, Level::Aggressive);
        assert!(r.output.contains("https://example.com/in-order-to/please"), "{}", r.output);
    }

    #[test]
    fn preserves_inline_code() {
        let input = "Ejecuta `please --basically` ahora.";
        let r = compress_with_level(input, Level::Aggressive);
        assert!(r.output.contains("`please --basically`"), "{}", r.output);
    }

    #[test]
    fn preserves_identifiers_and_numbers() {
        let input = "La función calcular_total_v2 devolvió 42 errores el 2026-12-26.";
        let r = compress_with_level(input, Level::Aggressive);
        assert!(r.output.contains("calcular_total_v2"));
        assert!(r.output.contains("42"));
        assert!(r.output.contains("2026-12-26"));
    }

    #[test]
    fn preserves_markdown_headings() {
        let input = "# Guía\n\n## Instalación\n\nPaso uno.";
        let r = compress_with_level(input, Level::Aggressive);
        assert!(r.output.contains("# Guía"));
        assert!(r.output.contains("## Instalación"));
    }

    // ----- comentarios -----

    #[test]
    fn strips_redundant_comments() {
        let input = "Explicación:\n// ==================\n// import the module\n// TODO: revisar el límite\nFin";
        let r = compress_with_level(input, Level::Balanced);
        assert!(!r.output.contains("====="), "{}", r.output);
        assert!(!r.output.contains("import the module"), "{}", r.output);
        assert!(r.output.contains("TODO: revisar"));
    }

    // ----- presupuesto -----

    #[test]
    fn budget_trimmer_respects_limit() {
        let input = (0..40).map(|i| format!("Línea número {} con algo de texto descriptivo.", i)).collect::<Vec<_>>().join("\n");
        let r = compress(&input, &Options { level: Level::Balanced, max_tokens: Some(60) });
        assert!(r.budget_applied);
        assert!(r.tokens_after <= 60, "{} tokens", r.tokens_after);
    }

    #[test]
    fn budget_keeps_high_signal_lines() {
        let input = "Resumen del incidente.\nbla bla bla bla bla bla\nbla bla bla bla bla bla\nERROR: la base de datos no responde en el puerto 5432.\nmás bla bla bla bla bla\nFin del informe.";
        let r = compress(input, &Options { level: Level::Balanced, max_tokens: Some(30) });
        assert!(r.output.contains("ERROR"), "{}", r.output);
        assert!(r.tokens_after <= 30, "{}", r.tokens_after);
    }

    #[test]
    fn budget_not_applied_when_under_limit() {
        let r = compress("hola mundo", &Options { level: Level::Balanced, max_tokens: Some(100) });
        assert!(!r.budget_applied);
        assert_eq!(r.output, "hola mundo\n");
    }

    #[test]
    fn budget_closes_code_fences() {
        let input = "Introducción breve.\n```py\nprint(1)\nprint(2)\nprint(3)\n```\nrelleno relleno relleno relleno relleno relleno";
        let r = compress(input, &Options { level: Level::Light, max_tokens: Some(12) });
        let fences = r.output.lines().filter(|l| l.trim_start().starts_with("```")).count();
        assert_eq!(fences % 2, 0, "{}", r.output);
    }

    // ----- propiedades generales -----

    #[test]
    fn empty_input_stays_empty() {
        for level in [Level::Light, Level::Balanced, Level::Aggressive] {
            let r = compress_with_level("", level);
            assert_eq!(r.output, "");
            assert_eq!(r.tokens_after, 0);
        }
    }

    #[test]
    fn compression_never_increases_tokens_on_samples() {
        for sample in [include_str!("../examples/logs_servidor.txt"), include_str!("../examples/prompt_largo.md")] {
            for level in [Level::Light, Level::Balanced, Level::Aggressive] {
                let r = compress_with_level(sample, level);
                assert!(r.tokens_after <= r.tokens_before);
            }
        }
    }

    #[test]
    fn samples_reach_target_reduction() {
        for sample in [include_str!("../examples/logs_servidor.txt"), include_str!("../examples/prompt_largo.md")] {
            let r = compress_with_level(sample, Level::Balanced);
            let p = r.percent_saved();
            assert!((30.0..=65.0).contains(&p), "reducción {:.1}%", p);
        }
    }

    #[test]
    fn levels_are_monotonic_on_samples() {
        for sample in [include_str!("../examples/logs_servidor.txt"), include_str!("../examples/prompt_largo.md")] {
            let c = compare_levels(sample);
            assert!(c[1].tokens_after <= c[0].tokens_after, "{} vs {}", c[1].tokens_after, c[0].tokens_after);
            assert!(c[2].tokens_after <= c[1].tokens_after, "{} vs {}", c[2].tokens_after, c[1].tokens_after);
        }
    }

    #[test]
    fn stats_counts_are_correct() {
        let s = stats("hola mundo\notra línea");
        assert_eq!(s.words, 4);
        assert_eq!(s.lines, 2);
        assert_eq!(s.chars, 21);
        assert!(s.tokens > 0);
    }

    #[test]
    fn result_reports_counts() {
        let r = compress_with_level("a\n\n\n\nb", Level::Light);
        assert_eq!(r.lines_before, 5);
        assert_eq!(r.lines_after, 3);
        assert_eq!(r.tokens_saved(), r.tokens_before - r.tokens_after);
    }

    #[test]
    fn unicode_is_handled_safely() {
        let input = "Ñandú, pingüino y 日本語 — básicamente, texto con acentos. 🚀";
        let r = compress_with_level(input, Level::Aggressive);
        assert!(r.output.contains("Ñandú"));
        assert!(r.output.contains("日本語"));
        assert!(r.output.contains("🚀"));
    }

    #[test]
    fn idempotent_enough_on_second_pass() {
        let sample = include_str!("../examples/prompt_largo.md");
        let once = compress_with_level(sample, Level::Balanced);
        let twice = compress_with_level(&once.output, Level::Balanced);
        assert!(twice.tokens_after <= once.tokens_after);
    }
}
