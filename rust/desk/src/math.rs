//! Формулы TeX в заметках: перевод в обычный текст Юникода (греческие буквы, степени, дроби, корни, матрицы) без браузера и без картинок.

/// Символ по имени команды: `\pi` → «π».
fn symbol(name: &str) -> Option<&'static str> {
    log::trace!("desk:math::symbol({})", [chernila_core::journal::arg("name", &name)].join(", "));
    Some(match name {
        "alpha" => "α",
        "beta" => "β",
        "gamma" => "γ",
        "delta" => "δ",
        "epsilon" | "varepsilon" => "ε",
        "zeta" => "ζ",
        "eta" => "η",
        "theta" => "θ",
        "lambda" => "λ",
        "mu" => "μ",
        "nu" => "ν",
        "xi" => "ξ",
        "pi" => "π",
        "rho" => "ρ",
        "sigma" => "σ",
        "tau" => "τ",
        "phi" | "varphi" => "φ",
        "chi" => "χ",
        "psi" => "ψ",
        "omega" => "ω",
        "Gamma" => "Γ",
        "Delta" => "Δ",
        "Theta" => "Θ",
        "Lambda" => "Λ",
        "Xi" => "Ξ",
        "Pi" => "Π",
        "Sigma" => "Σ",
        "Phi" => "Φ",
        "Psi" => "Ψ",
        "Omega" => "Ω",
        "pm" => "±",
        "mp" => "∓",
        "times" => "×",
        "cdot" => "·",
        "div" => "÷",
        "leq" | "le" => "≤",
        "geq" | "ge" => "≥",
        "neq" | "ne" => "≠",
        "approx" => "≈",
        "equiv" => "≡",
        "sim" => "∼",
        "infty" => "∞",
        "sum" => "∑",
        "prod" => "∏",
        "int" => "∫",
        "oint" => "∮",
        "partial" => "∂",
        "nabla" => "∇",
        "to" | "rightarrow" => "→",
        "leftarrow" => "←",
        "Rightarrow" | "implies" => "⇒",
        "Leftarrow" => "⇐",
        "leftrightarrow" | "iff" => "⇔",
        "in" => "∈",
        "notin" => "∉",
        "subset" => "⊂",
        "subseteq" => "⊆",
        "cup" => "∪",
        "cap" => "∩",
        "forall" => "∀",
        "exists" => "∃",
        "emptyset" => "∅",
        "cdots" | "dots" | "ldots" => "…",
        "vdots" => "⋮",
        "ddots" => "⋱",
        "angle" => "∠",
        "degree" | "circ" => "°",
        "ell" => "ℓ",
        "hbar" => "ħ",
        "sin" | "cos" | "tan" | "cot" | "log" | "ln" | "exp" | "lim" | "min" | "max" | "det" | "sup" | "inf" => return None,
        _ => return None,
    })
}

fn superscript(c: char) -> Option<char> {
    Some(match c {
        '0' => '⁰',
        '1' => '¹',
        '2' => '²',
        '3' => '³',
        '4' => '⁴',
        '5' => '⁵',
        '6' => '⁶',
        '7' => '⁷',
        '8' => '⁸',
        '9' => '⁹',
        '+' => '⁺',
        '-' | '−' => '⁻',
        '=' => '⁼',
        '(' => '⁽',
        ')' => '⁾',
        'n' => 'ⁿ',
        'i' => 'ⁱ',
        _ => return None,
    })
}

fn subscript(c: char) -> Option<char> {
    Some(match c {
        '0' => '₀',
        '1' => '₁',
        '2' => '₂',
        '3' => '₃',
        '4' => '₄',
        '5' => '₅',
        '6' => '₆',
        '7' => '₇',
        '8' => '₈',
        '9' => '₉',
        '+' => '₊',
        '-' | '−' => '₋',
        '=' => '₌',
        '(' => '₍',
        ')' => '₎',
        'a' => 'ₐ',
        'e' => 'ₑ',
        'i' => 'ᵢ',
        'j' => 'ⱼ',
        'k' => 'ₖ',
        'n' => 'ₙ',
        'm' => 'ₘ',
        'x' => 'ₓ',
        _ => return None,
    })
}

/// Верхний или нижний индекс: если все знаки есть в Юникоде — мелкими знаками, иначе в скобках после `^` или `_`.
fn script(text: &str, up: bool) -> String {
    log::trace!("desk:math::script({})", [chernila_core::journal::arg("text", &text), chernila_core::journal::arg("up", &up)].join(", "));
    let map = if up { superscript } else { subscript };
    let small: Option<String> = text.chars().map(map).collect();
    match small {
        Some(s) if !text.is_empty() => s,
        _ if text.chars().count() <= 1 => format!("{}{text}", if up { '^' } else { '_' }),
        _ => format!("{}({text})", if up { '^' } else { '_' }),
    }
}

/// Простое выражение в дроби и корне не нуждается в скобках: число или одна буква.
fn simple(s: &str) -> bool {
    log::trace!("desk:math::simple({})", [chernila_core::journal::arg("s", &s)].join(", "));
    s.chars().count() == 1 && s != "-" || !s.is_empty() && s.chars().all(|c| c.is_ascii_digit() || c == '.')
}

struct Parser {
    c: Vec<char>,
    i: usize,
}

impl Parser {
    fn skip_spaces(&mut self) {
        while self.c.get(self.i).is_some_and(|c| c.is_whitespace()) {
            self.i += 1;
        }
    }

    /// Имя команды после «\»: буквы либо один знак.
    fn name(&mut self) -> String {
        let start = self.i;
        while self.c.get(self.i).is_some_and(|c| c.is_ascii_alphabetic()) {
            self.i += 1;
        }
        if self.i == start && self.i < self.c.len() {
            self.i += 1;
        }
        self.c[start..self.i].iter().collect()
    }

    /// Аргумент: группа в фигурных скобках, команда или один знак; возвращает уже переведённый текст.
    fn arg(&mut self) -> String {
        self.skip_spaces();
        match self.c.get(self.i) {
            Some('{') => {
                let inner = self.braced();
                to_text(&inner)
            }
            Some('\\') => {
                let start = self.i;
                self.i += 1;
                let _ = self.name();
                let raw: String = self.c[start..self.i].iter().collect();
                to_text(&raw)
            }
            Some(&c) => {
                self.i += 1;
                c.to_string()
            }
            None => String::new(),
        }
    }

    /// Содержимое группы `{…}` как есть (с учётом вложенных скобок); указатель после закрывающей.
    fn braced(&mut self) -> String {
        let mut depth = 0;
        let mut out = String::new();
        while let Some(&c) = self.c.get(self.i) {
            self.i += 1;
            match c {
                '{' => {
                    depth += 1;
                    if depth > 1 {
                        out.push(c);
                    }
                }
                '}' => {
                    depth -= 1;
                    if depth == 0 {
                        break;
                    }
                    out.push(c);
                }
                _ => out.push(c),
            }
        }
        out
    }

    /// Окружение `\begin{имя} … \end{имя}`: тело как есть.
    fn environment(&mut self) -> (String, String) {
        self.skip_spaces();
        let name = if self.c.get(self.i) == Some(&'{') { self.braced() } else { String::new() };
        let rest: String = self.c[self.i..].iter().collect();
        let end = format!("\\end{{{name}}}");
        match rest.find(&end) {
            Some(at) => {
                self.i += rest[..at].chars().count() + end.chars().count();
                (name, rest[..at].to_string())
            }
            None => {
                self.i = self.c.len();
                (name, rest)
            }
        }
    }
}

/// Строки матрицы: «\\» делит строки, «&» — ячейки.
fn matrix(kind: &str, body: &str) -> Vec<String> {
    log::trace!("desk:math::matrix({})", [chernila_core::journal::arg("kind", &kind), chernila_core::journal::arg("body", &body)].join(", "));
    let rows: Vec<Vec<String>> = body
        .split("\\\\")
        .map(|r| r.split('&').map(|c| to_text(c.trim()).trim().to_string()).collect::<Vec<_>>())
        .filter(|r| r.iter().any(|c| !c.is_empty()))
        .collect();
    let cols = rows.iter().map(|r| r.len()).max().unwrap_or(0);
    let widths: Vec<usize> = (0..cols).map(|x| rows.iter().map(|r| r.get(x).map_or(0, |c| c.chars().count())).max().unwrap_or(0)).collect();
    // скобки: верх, середина, низ, одна строка — слева и справа
    let (left, right): ([&str; 4], [&str; 4]) = match kind {
        "bmatrix" => (["⎡", "⎢", "⎣", "["], ["⎤", "⎥", "⎦", "]"]),
        "pmatrix" => (["⎛", "⎜", "⎝", "("], ["⎞", "⎟", "⎠", ")"]),
        "vmatrix" => (["│", "│", "│", "│"], ["│", "│", "│", "│"]),
        _ => (["", "", "", ""], ["", "", "", ""]),
    };
    let n = rows.len();
    rows.iter()
        .enumerate()
        .map(|(y, r)| {
            let k = if n == 1 {
                3
            } else if y == 0 {
                0
            } else if y + 1 == n {
                2
            } else {
                1
            };
            let cells: Vec<String> = (0..cols)
                .map(|x| {
                    let c = r.get(x).map_or("", |c| c.as_str());
                    format!("{c:>w$}", w = widths[x])
                })
                .collect();
            format!("{} {} {}", left[k], cells.join("  "), right[k]).trim().to_string()
        })
        .collect()
}

/// Формула TeX → текст. Несколько строк получаются из матриц и «\\».
pub fn to_text(tex: &str) -> String {
    log::trace!("desk:math::to_text({})", [chernila_core::journal::arg("tex", &tex)].join(", "));
    let mut p = Parser { c: tex.chars().collect(), i: 0 };
    let mut out = String::new();
    while let Some(&ch) = p.c.get(p.i) {
        p.i += 1;
        match ch {
            '\\' => {
                let name = p.name();
                match name.as_str() {
                    "frac" | "dfrac" | "tfrac" => {
                        let (a, b) = (p.arg(), p.arg());
                        let wrap = |s: String| if simple(&s) { s } else { format!("({s})") };
                        out.push_str(&format!("{}/{}", wrap(a), wrap(b)));
                    }
                    "sqrt" => {
                        p.skip_spaces();
                        let degree = if p.c.get(p.i) == Some(&'[') {
                            let end = p.c[p.i..].iter().position(|&c| c == ']').map_or(p.c.len(), |e| p.i + e);
                            let d: String = p.c[p.i + 1..end].iter().collect();
                            p.i = (end + 1).min(p.c.len());
                            Some(d)
                        } else {
                            None
                        };
                        let body = p.arg();
                        let root = match degree.as_deref() {
                            Some("3") => "∛",
                            Some("4") => "∜",
                            _ => "√",
                        };
                        out.push_str(&if simple(&body) { format!("{root}{body}") } else { format!("{root}({body})") });
                    }
                    "text" | "mathrm" | "mathbf" | "mathit" | "operatorname" | "mathbb" | "mathcal" | "textbf" | "boldsymbol" | "vec" | "hat" | "bar" => {
                        out.push_str(&p.arg());
                    }
                    "left" | "right" => {
                        p.skip_spaces();
                        if let Some(&d) = p.c.get(p.i) {
                            p.i += 1;
                            if d == '\\' {
                                out.push_str(&to_text(&format!("\\{}", p.name())));
                            } else if d != '.' {
                                out.push(d);
                            }
                        }
                    }
                    "begin" => {
                        let (kind, body) = p.environment();
                        let rows = matrix(&kind, &body);
                        // текст перед матрицей встаёт напротив её середины, остальные строки сдвигаются под него
                        let head_start = out.rfind('\n').map_or(0, |n| n + 1);
                        let prefix = out[head_start..].to_string();
                        let pad = " ".repeat(prefix.chars().count());
                        let mid = rows.len() / 2;
                        out.truncate(head_start);
                        for (y, r) in rows.iter().enumerate() {
                            if y > 0 {
                                out.push('\n');
                            }
                            out.push_str(if y == mid { &prefix } else { &pad });
                            out.push_str(r);
                        }
                    }
                    "\\" => out.push('\n'),
                    "," | ";" | ":" | " " | "quad" | "qquad" => out.push(' '),
                    "!" => {}
                    "{" | "}" | "%" | "$" | "&" | "#" | "_" => out.push_str(&name),
                    other => match symbol(other) {
                        Some(s) => out.push_str(s),
                        // sin, cos, lim и неизвестные команды: просто имя
                        None => out.push_str(other),
                    },
                }
            }
            '^' | '_' => {
                let arg = p.arg();
                out.push_str(&script(&arg, ch == '^'));
            }
            '{' | '}' => {}
            '~' => out.push(' '),
            c => out.push(c),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn greek_powers_and_plusminus() {
        assert_eq!(to_text("E = mc^2"), "E = mc²");
        assert_eq!(to_text("S = \\pi r^2"), "S = π r²");
        assert_eq!(to_text("ax^2 + bx + c = 0"), "ax² + bx + c = 0");
        assert_eq!(to_text("a_{n+1}"), "aₙ₊₁");
    }

    #[test]
    fn fractions_and_roots() {
        assert_eq!(to_text("x = \\frac{-b \\pm \\sqrt{b^2 - 4ac}}{2a}"), "x = (-b ± √(b² - 4ac))/(2a)");
        assert_eq!(to_text("\\frac{1}{2}"), "1/2");
        assert_eq!(to_text("\\sqrt[3]{x}"), "∛x");
    }

    #[test]
    fn sums_with_limits() {
        assert_eq!(to_text("\\sum_{i=1}^{n} i = \\frac{n(n+1)}{2}"), "∑ᵢ₌₁ⁿ i = (n(n+1))/2");
    }

    #[test]
    fn matrices_become_bracketed_rows_with_the_prefix_on_the_middle_row() {
        let t = to_text("A = \\begin{bmatrix} 1 & 2 & 3 \\\\ 4 & 5 & 6 \\\\ 7 & 8 & 9 \\end{bmatrix}");
        let lines: Vec<&str> = t.lines().collect();
        assert_eq!(lines.len(), 3, "{t}");
        assert_eq!(lines[0], "    ⎡ 1  2  3 ⎤");
        assert_eq!(lines[1], "A = ⎢ 4  5  6 ⎥");
        assert_eq!(lines[2], "    ⎣ 7  8  9 ⎦");
    }

    #[test]
    fn broken_input_does_not_panic() {
        for s in ["\\frac{1", "x^", "\\begin{bmatrix} 1 &", "\\sqrt[", "{{{", "\\", "\\left", "a_{"] {
            let _ = to_text(s);
        }
    }
}
