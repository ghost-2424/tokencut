//! CLI de TokenCut.
//!
//! Uso:
//!   tokencut compress <archivo|-> [--level light|balanced|aggressive] [--max-tokens N] [--stats] [-o salida]
//!   tokencut stats <archivo|->
//!   tokencut demo
//!   tokencut --help | --version

use std::env;
use std::fs;
use std::io::{self, Read, Write};
use std::process::exit;
use tokencut::{compress, estimate_tokens, monthly_savings, savings_by_model, stats, Level, Options, VERSION};

const LOGS: &str = include_str!("../examples/logs_servidor.txt");
const PROMPT: &str = include_str!("../examples/prompt_largo.md");

fn help() {
    println!(
        "TokenCut {VERSION} — compresor de contexto y prompts para IA (Rust puro, 0 dependencias)

USO:
  tokencut compress <archivo|-> [--level <nivel>] [--max-tokens <n>] [--stats] [-o <salida>]
  tokencut stats <archivo|->
  tokencut demo
  tokencut --help
  tokencut --version

COMANDOS:
  compress   Comprime un archivo (o la entrada estándar si usas '-') y escribe el resultado.
  stats      Muestra tokens, caracteres, palabras, líneas y costo estimado por modelo.
  demo       Comprime los ejemplos incluidos y muestra el ahorro en cada nivel.

OPCIONES DE compress:
  --level <nivel>       light | balanced | aggressive (también: suave | equilibrado | agresivo).
                        Por defecto: balanced.
  --max-tokens <n>      Presupuesto máximo de tokens: conserva las líneas con más información.
  --stats               Muestra un resumen del ahorro en stderr.
  -o, --output <ruta>   Guarda el resultado en un archivo en vez de mostrarlo en pantalla.

EJEMPLOS:
  tokencut compress examples/logs_servidor.txt --level balanced
  tokencut compress prompt.md --level aggressive --max-tokens 800 --stats
  cat prompt.md | tokencut compress - --level light"
    );
}

fn read_input(path: &str) -> Result<String, String> {
    if path == "-" {
        let mut s = String::new();
        io::stdin().read_to_string(&mut s).map_err(|e| format!("No se pudo leer la entrada estándar: {e}"))?;
        Ok(s)
    } else {
        fs::read_to_string(path).map_err(|e| format!("No se pudo leer '{path}': {e}"))
    }
}

fn fmt_usd(v: f64) -> String {
    if v >= 0.01 || v == 0.0 {
        format!("${v:.4}")
    } else {
        format!("${v:.6}")
    }
}

fn print_stats(path: &str, text: &str) {
    let s = stats(text);
    println!("Estadísticas de {path}");
    println!("  Tokens estimados : {}", s.tokens);
    println!("  Caracteres       : {}", s.chars);
    println!("  Palabras         : {}", s.words);
    println!("  Líneas           : {}", s.lines);
    println!();
    println!("Costo estimado de entrada por petición:");
    for (model, price) in tokencut::MODELS {
        println!("  {:<18} {:>10}  (${price:.3} / 1M tokens)", model, fmt_usd(tokencut::cost_usd(s.tokens, *price)));
    }
    println!();
    println!("Reducción posible con TokenCut:");
    for level in [Level::Light, Level::Balanced, Level::Aggressive] {
        let r = tokencut::compress_with_level(text, level);
        println!(
            "  {:<12} {:>6} tokens  (-{:.1}%)",
            level.nombre(),
            r.tokens_after,
            r.percent_saved()
        );
    }
}

fn summary(before: usize, after: usize, level: Level, budget: bool) -> String {
    let pct = tokencut::savings_percent(before, after);
    let mut s = format!(
        "TokenCut [{}]: {} -> {} tokens (-{:.1}%, {} ahorrados)",
        level.nombre(),
        before,
        after,
        pct,
        before.saturating_sub(after)
    );
    if budget {
        s.push_str(" [presupuesto aplicado]");
    }
    s
}

fn run_compress(args: &[String]) -> Result<(), String> {
    let mut path: Option<String> = None;
    let mut level = Level::Balanced;
    let mut max_tokens: Option<usize> = None;
    let mut show_stats = false;
    let mut output: Option<String> = None;

    let mut i = 0;
    while i < args.len() {
        let a = &args[i];
        if let Some(v) = a.strip_prefix("--level=") {
            level = Level::parse(v).ok_or_else(|| format!("Nivel desconocido: '{v}'"))?;
        } else if a == "--level" || a == "-l" {
            i += 1;
            let v = args.get(i).ok_or("Falta el valor de --level")?;
            level = Level::parse(v).ok_or_else(|| format!("Nivel desconocido: '{v}'"))?;
        } else if let Some(v) = a.strip_prefix("--max-tokens=") {
            max_tokens = Some(v.parse().map_err(|_| format!("--max-tokens debe ser un número: '{v}'"))?);
        } else if a == "--max-tokens" {
            i += 1;
            let v = args.get(i).ok_or("Falta el valor de --max-tokens")?;
            max_tokens = Some(v.parse().map_err(|_| format!("--max-tokens debe ser un número: '{v}'"))?);
        } else if a == "--stats" || a == "-s" {
            show_stats = true;
        } else if a == "-o" || a == "--output" {
            i += 1;
            output = Some(args.get(i).ok_or("Falta la ruta de --output")?.clone());
        } else if a.starts_with('-') && a != "-" {
            return Err(format!("Opción desconocida: '{a}'"));
        } else if path.is_none() {
            path = Some(a.clone());
        } else {
            return Err(format!("Argumento inesperado: '{a}'"));
        }
        i += 1;
    }

    let path = path.ok_or("Falta el archivo. Uso: tokencut compress <archivo> --level balanced")?;
    let text = read_input(&path)?;
    let r = compress(&text, &Options { level, max_tokens });

    match output {
        Some(out) => {
            fs::write(&out, &r.output).map_err(|e| format!("No se pudo escribir '{out}': {e}"))?;
            eprintln!("{}", summary(r.tokens_before, r.tokens_after, level, r.budget_applied));
            eprintln!("Guardado en {out}");
        }
        None => {
            print!("{}", r.output);
            if show_stats {
                eprintln!("{}", summary(r.tokens_before, r.tokens_after, level, r.budget_applied));
            }
        }
    }
    Ok(())
}

fn run_demo() {
    println!("TokenCut {VERSION} — demostración\n");
    for (name, text) in [("examples/logs_servidor.txt", LOGS), ("examples/prompt_largo.md", PROMPT)] {
        let before = estimate_tokens(text);
        println!("== {name} ({before} tokens) ==");
        for level in [Level::Light, Level::Balanced, Level::Aggressive] {
            let r = tokencut::compress_with_level(text, level);
            println!(
                "  {:<12} {:>5} -> {:>5} tokens   -{:>5.1}%   ahorro mensual (GPT-4o, 100k usos): ${:.2}",
                level.nombre(),
                r.tokens_before,
                r.tokens_after,
                r.percent_saved(),
                monthly_savings(r.tokens_before, r.tokens_after, 2.50, 100_000)
            );
        }
        let balanced = tokencut::compress_with_level(text, Level::Balanced);
        println!("  Ahorro por petición (Equilibrado):");
        for m in savings_by_model(balanced.tokens_before, balanced.tokens_after) {
            println!("    {:<18} {}", m.model, fmt_usd(m.saved_per_request));
        }
        println!();
    }
    let preview = tokencut::compress_with_level(LOGS, Level::Balanced);
    println!("Vista previa de logs_servidor.txt (Equilibrado), primeras líneas:");
    for line in preview.output.lines().take(12) {
        println!("  {line}");
    }
}

fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    let code = match args.first().map(String::as_str) {
        None | Some("--help") | Some("-h") | Some("help") => {
            help();
            0
        }
        Some("--version") | Some("-V") => {
            println!("tokencut {VERSION}");
            0
        }
        Some("compress") => match run_compress(&args[1..]) {
            Ok(()) => 0,
            Err(e) => {
                eprintln!("Error: {e}");
                2
            }
        },
        Some("stats") => match args.get(1) {
            Some(p) => match read_input(p) {
                Ok(text) => {
                    print_stats(p, &text);
                    0
                }
                Err(e) => {
                    eprintln!("Error: {e}");
                    2
                }
            },
            None => {
                eprintln!("Error: falta el archivo. Uso: tokencut stats <archivo>");
                2
            }
        },
        Some("demo") => {
            run_demo();
            0
        }
        Some(other) => {
            eprintln!("Error: comando desconocido '{other}'. Usa 'tokencut --help'.");
            2
        }
    };
    let _ = io::stdout().flush();
    exit(code);
}
