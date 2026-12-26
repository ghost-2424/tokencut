# TokenCut

[![License: MIT](https://img.shields.io/badge/License-MIT-0284C7.svg)](LICENSE)
[![Rust: 100% std](https://img.shields.io/badge/Rust-0%20dependencias-1D1D1F.svg)](Cargo.toml)
[![Web Interactiva](https://img.shields.io/badge/Demo%20en%20vivo-GitHub%20Pages-0071E3.svg)](https://ghost-2424.github.io/tokencut/)

**Compresor de contexto y prompts para IA, escrito en Rust puro y sin dependencias externas.**

TokenCut reduce los tokens que envías a un modelo de IA (entre un 30% y un 60% en textos con relleno o repeticiones) sin perder el código, los identificadores, las URLs ni los datos importantes. Menos tokens = respuestas más rápidas y menor costo.

- **Web interactiva con compresor en vivo**: https://ghost-2424.github.io/tokencut/
- **Repositorio**: https://github.com/ghost-2424/tokencut

---

## ¿Qué hace TokenCut?

Imagina que le envías a una IA un registro de servidor con la misma línea repetida 50 veces, o un prompt lleno de frases como *"Es importante destacar que..."*. El modelo cobra por cada token, aunque esa parte no aporte nada. TokenCut limpia ese texto antes de enviarlo.

| Nivel | Nombre | Qué hace |
|-------|--------|----------|
| `light` | Suave | Quita espacios al final, líneas en blanco de más, separadores decorativos (`====`, `----`) y une líneas repetidas seguidas. |
| `balanced` | Equilibrado | Todo lo anterior + quita frases de relleno en español e inglés, comentarios redundantes y párrafos repetidos. |
| `aggressive` | Agresivo | Todo lo anterior + quita saludos y cortesías (*"por favor"*, *"could you"*) y líneas en blanco. |

En todos los niveles se respetan:

- Los **bloques de código** entre \`\`\` ... \`\`\` (no se toca nada dentro).
- El **código en línea** entre comillas invertidas y las **URLs**.
- Los **identificadores**, cifras, fechas, encabezados y tablas Markdown.

Las repeticiones se marcan con `[×N repetido]`, así el modelo sabe cuántas veces ocurrió algo.

Además puedes fijar un **presupuesto máximo de tokens** (`--max-tokens`): si el resultado aún es demasiado largo, TokenCut conserva las líneas con más información (errores, cifras, encabezados, código) y marca los huecos con `[…]`.

---

## Arquitectura

```text
Texto de entrada (prompt, logs, Markdown)
        │
        ▼
  src/compressor.rs  ──► Limpieza → relleno → repeticiones → líneas en blanco → presupuesto
        │
        ▼
  src/tokens.rs      ──► Estimador de tokens + cálculo de costo y ahorro en USD
        │
        ▼
  src/lib.rs         ──► API pública (compress, stats, compare_levels) + pruebas
        │
        ▼
  src/main.rs        ──► CLI: compress · stats · demo
```

---

## Inicio rápido

### 1. Clona el repositorio

```bash
git clone https://github.com/ghost-2424/tokencut.git
cd tokencut
```

### 2. Compila en Rust

```bash
cargo build --release
cargo test
```

### 3. Comprime al instante

```bash
./target/release/tokencut compress examples/logs_servidor.txt --level balanced --stats
```

---

## Uso de la línea de comandos

```bash
# Comprimir un archivo (resultado en pantalla)
tokencut compress archivo.txt --level balanced

# Niveles: light | balanced | aggressive (o suave | equilibrado | agresivo)
tokencut compress prompt.md --level aggressive

# Presupuesto máximo de tokens
tokencut compress prompt.md --level balanced --max-tokens 800 --stats

# Guardar el resultado en un archivo
tokencut compress logs.txt -o logs_comprimidos.txt

# Leer desde la entrada estándar
cat prompt.md | tokencut compress - --level light

# Ver estadísticas y el ahorro posible en cada nivel
tokencut stats examples/prompt_largo.md

# Demostración con los ejemplos incluidos
tokencut demo

# Ayuda
tokencut --help
```

---

## Ejemplos incluidos

| Archivo | Contenido | Reducción (Equilibrado) |
|---------|-----------|-------------------------|
| `examples/logs_servidor.txt` | Registro nocturno de un servidor con muchas líneas repetidas | ~52% |
| `examples/prompt_largo.md` | Prompt de soporte con relleno, saludos y párrafos repetidos | ~38% |
| `examples/documentacion.md` | Guía Markdown con código, tablas y párrafos repetidos | ~34.8% |

> Los porcentajes usan el estimador heurístico de tokens incluido. El número exacto depende del tokenizador de cada modelo.

---

## Usar TokenCut como biblioteca

```rust
use tokencut::{compress, Level, Options};

fn main() {
    let texto = "Es importante destacar que el sistema funciona.\n\n\n\nFin.   ";
    let resultado = compress(texto, &Options { level: Level::Balanced, max_tokens: None });

    println!("{}", resultado.output);
    println!("Ahorro: {:.1}%", resultado.percent_saved());
}
```

---

## Sobre la estimación de tokens y costos

TokenCut no incluye el tokenizador de cada proveedor. Usa una **estimación heurística** parecida a los tokenizadores BPE: las palabras cortas cuentan como 1 token, las largas se dividen, los números se agrupan de a 3 dígitos y cada signo de puntuación cuenta. Los precios por modelo son valores de referencia para comparar; revisa siempre la tarifa vigente de tu proveedor.

---

## Contribuir

¡Las contribuciones son bienvenidas! Lee [CONTRIBUTING.md](CONTRIBUTING.md).

## Licencia

Publicado bajo la licencia [MIT](LICENSE). © 2026 TokenCut Contributors.
