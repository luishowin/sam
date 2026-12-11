//! The local model's reply, made readable: inline LaTeX becomes Unicode
//! (`$\pi r^2$` → `πr²`) and light Markdown becomes Pango markup. Small
//! models write both even when asked not to. Nothing here interprets the
//! text beyond its looks.

/// The reply as Pango markup for the card, and as plain text for Copy.
#[derive(Debug, PartialEq, Eq)]
pub struct Rendered {
    pub markup: String,
    pub plain: String,
}

pub fn render(text: &str) -> Rendered {
    let mut markup = Vec::new();
    let mut plain = Vec::new();
    for line in text.trim().lines() {
        let (line, heading) = block(line);
        let mut m = String::new();
        let mut p = String::new();
        for segment in split_math(&line) {
            match segment {
                Segment::Math(tex) => {
                    let unicode = latex_to_unicode(tex);
                    m.push_str(&escape(&unicode));
                    p.push_str(&unicode);
                }
                Segment::Text(text) => inline(text, &mut m, &mut p),
            }
        }
        if heading && !m.is_empty() {
            m = format!("<b>{m}</b>");
        }
        markup.push(m);
        plain.push(p);
    }
    Rendered {
        markup: markup.join("\n"),
        plain: plain.join("\n"),
    }
}

/// A line's block form: a heading is bold, a bullet is a dot.
fn block(line: &str) -> (std::borrow::Cow<'_, str>, bool) {
    let trimmed = line.trim_start();
    let indent = &line[..line.len() - trimmed.len()];
    let hashes = trimmed.chars().take_while(|&c| c == '#').count();
    if (1..=6).contains(&hashes) && trimmed[hashes..].starts_with(' ') {
        return (trimmed[hashes..].trim_start().into(), true);
    }
    for bullet in ["- ", "* ", "+ "] {
        if let Some(rest) = trimmed.strip_prefix(bullet) {
            return (format!("{indent}• {rest}").into(), false);
        }
    }
    (line.into(), false)
}

#[derive(Debug, PartialEq)]
enum Segment<'a> {
    Text(&'a str),
    Math(&'a str),
}

/// Split out `$$…$$`, `\[…\]`, `\(…\)` and `$…$`. A single `$` opens only
/// before a non-space and closes only after one and not before a digit,
/// so "$5 and $10" stays money.
fn split_math(line: &str) -> Vec<Segment<'_>> {
    let mut out = Vec::new();
    let mut rest = line;
    let mut text_start = 0;
    let base = line;
    while let Some(at) = rest.find(['$', '\\']) {
        let offset = base.len() - rest.len() + at;
        let here = &base[offset..];
        let found = [("$$", "$$"), ("\\[", "\\]"), ("\\(", "\\)")]
            .iter()
            .find_map(|(open, close)| {
                let inner = here.strip_prefix(open)?;
                let end = inner.find(close)?;
                Some((open.len(), end, close.len()))
            })
            .or_else(|| {
                let inner = here.strip_prefix('$')?;
                if inner.starts_with(char::is_whitespace) || inner.is_empty() {
                    return None;
                }
                let bytes = inner.as_bytes();
                let mut search = 0;
                while let Some(end) = inner[search..].find('$').map(|e| e + search) {
                    let before_ok = end > 0 && !bytes[end - 1].is_ascii_whitespace();
                    let after_ok = !inner[end + 1..].starts_with(|c: char| c.is_ascii_digit());
                    if before_ok && after_ok {
                        return Some((1, end, 1));
                    }
                    search = end + 1;
                }
                None
            });
        match found {
            Some((open, len, close)) => {
                if offset > text_start {
                    out.push(Segment::Text(&base[text_start..offset]));
                }
                out.push(Segment::Math(&base[offset + open..offset + open + len]));
                text_start = offset + open + len + close;
                rest = &base[text_start..];
            }
            None => {
                let skip = here.chars().next().map_or(1, char::len_utf8);
                rest = &base[offset + skip..];
            }
        }
    }
    if text_start < base.len() {
        out.push(Segment::Text(&base[text_start..]));
    }
    out
}

/// Inline Markdown: `**bold**`, `*italic*`, `_italic_` and `` `code` ``.
fn inline(text: &str, markup: &mut String, plain: &mut String) {
    let chars: Vec<char> = text.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        let rest: String = chars[i..].iter().collect();
        if rest.starts_with("**")
            && let Some(end) = rest[2..].find("**").filter(|&e| e > 0)
        {
            let inner = &rest[2..2 + end];
            let mut m = String::new();
            inline(inner, &mut m, plain);
            markup.push_str(&format!("<b>{m}</b>"));
            i += 4 + inner.chars().count();
            continue;
        }
        if c == '`'
            && let Some(end) = rest[1..].find('`').filter(|&e| e > 0)
        {
            let inner = &rest[1..1 + end];
            markup.push_str(&format!("<tt>{}</tt>", escape(inner)));
            plain.push_str(inner);
            i += 2 + inner.chars().count();
            continue;
        }
        if c == '*' || c == '_' {
            let opens = chars.get(i + 1).is_some_and(|n| !n.is_whitespace() && *n != c)
                && (c == '*' || i == 0 || !chars[i - 1].is_alphanumeric());
            if opens {
                let close = (i + 2..chars.len()).find(|&j| {
                    chars[j] == c
                        && !chars[j - 1].is_whitespace()
                        && (c == '*' || chars.get(j + 1).is_none_or(|n| !n.is_alphanumeric()))
                });
                if let Some(j) = close {
                    let inner: String = chars[i + 1..j].iter().collect();
                    let mut m = String::new();
                    inline(&inner, &mut m, plain);
                    markup.push_str(&format!("<i>{m}</i>"));
                    i = j + 1;
                    continue;
                }
            }
        }
        markup.push_str(&escape(&c.to_string()));
        plain.push(c);
        i += 1;
    }
}

fn escape(text: &str) -> String {
    glib::markup_escape_text(text).to_string()
}

/// The LaTeX small models write for school maths, as Unicode. Anything it
/// does not know keeps its name without the backslash.
pub fn latex_to_unicode(tex: &str) -> String {
    let mut out = String::new();
    let chars: Vec<char> = tex.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        match chars[i] {
            '\\' => {
                let name: String = chars[i + 1..]
                    .iter()
                    .take_while(|c| c.is_ascii_alphabetic())
                    .collect();
                if name.is_empty() {
                    // `\,` `\;` `\!` `\ ` are spacing; `\{` and `\%` are the character.
                    match chars.get(i + 1) {
                        Some(',' | ';' | ':' | ' ') => out.push(' '),
                        Some('!') | None => {}
                        Some(&other) => out.push(other),
                    }
                    i += 2;
                    continue;
                }
                i += 1 + name.chars().count();
                match name.as_str() {
                    "frac" | "dfrac" | "tfrac" => {
                        let (top, after) = group(&chars, i);
                        let (bottom, after) = group(&chars, after);
                        i = after;
                        out.push_str(&format!(
                            "{}/{}",
                            wrap(&latex_to_unicode(&top)),
                            wrap(&latex_to_unicode(&bottom))
                        ));
                    }
                    "sqrt" => {
                        let (inner, after) = group(&chars, i);
                        i = after;
                        let inner = latex_to_unicode(&inner);
                        out.push('√');
                        out.push_str(&wrap(&inner));
                    }
                    "text" | "mathrm" | "mathbf" | "mathit" | "textbf" | "operatorname" => {
                        let (inner, after) = group(&chars, i);
                        i = after;
                        out.push_str(&latex_to_unicode(&inner));
                    }
                    "left" | "right" | "displaystyle" | "big" | "Big" => {}
                    "quad" | "qquad" => out.push(' '),
                    other => out.push_str(symbol(other).unwrap_or(other)),
                }
            }
            '^' | '_' => {
                let sup = chars[i] == '^';
                let (inner, after) = group(&chars, i + 1);
                i = after;
                let inner = latex_to_unicode(&inner);
                match script(&inner, sup) {
                    Some(small) => out.push_str(&small),
                    None if sup => out.push_str(&format!("^({inner})")),
                    None => out.push_str(&format!("_({inner})")),
                }
            }
            '{' | '}' => i += 1,
            c => {
                out.push(c);
                i += 1;
            }
        }
    }
    out
}

/// A `{…}` group, or one character (`^2`, `\frac12`), from `at`; and where
/// it ends.
fn group(chars: &[char], at: usize) -> (String, usize) {
    let mut at = at;
    while chars.get(at) == Some(&' ') {
        at += 1;
    }
    match chars.get(at) {
        Some('{') => {
            let mut depth = 0;
            for (j, &c) in chars.iter().enumerate().skip(at) {
                match c {
                    '{' => depth += 1,
                    '}' => {
                        depth -= 1;
                        if depth == 0 {
                            return (chars[at + 1..j].iter().collect(), j + 1);
                        }
                    }
                    _ => {}
                }
            }
            (chars[at + 1..].iter().collect(), chars.len())
        }
        Some('\\') => {
            let len = 1 + chars[at + 1..].iter().take_while(|c| c.is_ascii_alphabetic()).count();
            (chars[at..at + len.max(2)].iter().collect(), at + len.max(2))
        }
        Some(&c) => (c.to_string(), at + 1),
        None => (String::new(), at),
    }
}

/// Parentheses round anything longer than one term.
fn wrap(text: &str) -> String {
    if text.chars().count() <= 1 || text.chars().all(|c| c.is_alphanumeric() || c == '.') {
        text.to_owned()
    } else {
        format!("({text})")
    }
}

fn script(text: &str, sup: bool) -> Option<String> {
    text.chars()
        .map(|c| {
            let (from, to) = if sup {
                ("0123456789+-=()niox°", "⁰¹²³⁴⁵⁶⁷⁸⁹⁺⁻⁼⁽⁾ⁿⁱᵒˣ°")
            } else {
                ("0123456789+-=()aeioxn", "₀₁₂₃₄₅₆₇₈₉₊₋₌₍₎ₐₑᵢₒₓₙ")
            };
            let c = if c == '∘' { '°' } else { c };
            from.chars().position(|f| f == c).and_then(|k| to.chars().nth(k))
        })
        .collect()
}

fn symbol(name: &str) -> Option<&'static str> {
    Some(match name {
        "pi" => "π",
        "Pi" => "Π",
        "theta" => "θ",
        "alpha" => "α",
        "beta" => "β",
        "gamma" => "γ",
        "delta" => "δ",
        "Delta" => "Δ",
        "epsilon" | "varepsilon" => "ε",
        "lambda" => "λ",
        "mu" => "μ",
        "sigma" => "σ",
        "Sigma" => "Σ",
        "omega" => "ω",
        "Omega" => "Ω",
        "phi" | "varphi" => "φ",
        "rho" => "ρ",
        "tau" => "τ",
        "times" => "×",
        "cdot" => "·",
        "div" => "÷",
        "pm" => "±",
        "mp" => "∓",
        "approx" => "≈",
        "neq" | "ne" => "≠",
        "leq" | "le" => "≤",
        "geq" | "ge" => "≥",
        "infty" => "∞",
        "circ" | "degree" => "°",
        "to" | "rightarrow" => "→",
        "Rightarrow" | "implies" => "⇒",
        "leftarrow" => "←",
        "sum" => "∑",
        "int" => "∫",
        "partial" => "∂",
        "in" => "∈",
        "ldots" | "dots" | "cdots" => "…",
        "percent" => "%",
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_circle_answer_reads_as_maths() {
        let reply = "The area of a circle is calculated using the formula $A = \\pi r^2$, where $r$ is the radius.";
        let out = render(reply);
        assert_eq!(
            out.plain,
            "The area of a circle is calculated using the formula A = π r², where r is the radius."
        );
        assert!(!out.markup.contains('$'));
    }

    #[test]
    fn common_latex_becomes_unicode() {
        assert_eq!(latex_to_unicode("\\frac{1}{2} \\times 4"), "1/2 × 4");
        assert_eq!(latex_to_unicode("\\frac{a+b}{2}"), "(a+b)/2");
        assert_eq!(latex_to_unicode("\\sqrt{x^2 + y^2}"), "√(x² + y²)");
        assert_eq!(latex_to_unicode("x_{12} \\leq 10^{-3}"), "x₁₂ ≤ 10⁻³");
        assert_eq!(latex_to_unicode("90^\\circ"), "90°");
        assert_eq!(latex_to_unicode("\\text{speed} = \\frac{d}{t}"), "speed = d/t");
        assert_eq!(latex_to_unicode("e^{ab}"), "e^(ab)");
    }

    #[test]
    fn display_and_bracket_maths_are_found() {
        assert_eq!(render("$$E = mc^2$$").plain, "E = mc²");
        assert_eq!(render("so \\(a^2 + b^2 = c^2\\).").plain, "so a² + b² = c².");
        assert_eq!(render("\\[ 2 \\cdot 3 \\]").plain, " 2 · 3 ");
    }

    #[test]
    fn money_is_not_maths() {
        assert_eq!(render("It costs $5 and $10.").plain, "It costs $5 and $10.");
        assert_eq!(render("Between $5 and $10").plain, "Between $5 and $10");
    }

    #[test]
    fn markdown_becomes_markup_and_plain_text() {
        let out = render("## Answer\n**Canberra** is the *capital*.\n- one `x`\n- snake_case_name");
        assert_eq!(
            out.markup,
            "<b>Answer</b>\n<b>Canberra</b> is the <i>capital</i>.\n• one <tt>x</tt>\n• snake_case_name"
        );
        assert_eq!(out.plain, "Answer\nCanberra is the capital.\n• one x\n• snake_case_name");
    }

    #[test]
    fn markup_characters_are_escaped() {
        assert_eq!(render("a < b & c").markup, "a &lt; b &amp; c");
        assert_eq!(render("$a < b$").markup, "a &lt; b");
    }
}
