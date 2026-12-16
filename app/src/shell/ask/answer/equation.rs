use std::iter::Peekable;
use std::str::Chars;

fn symbol(name: &str) -> Option<&'static str> {
    Some(match name {
        "alpha" => "α",
        "beta" => "β",
        "gamma" => "γ",
        "delta" => "δ",
        "epsilon" => "ϵ",
        "varepsilon" => "ε",
        "zeta" => "ζ",
        "eta" => "η",
        "theta" => "θ",
        "iota" => "ι",
        "kappa" => "κ",
        "lambda" => "λ",
        "mu" => "μ",
        "nu" => "ν",
        "xi" => "ξ",
        "pi" => "π",
        "rho" => "ρ",
        "sigma" => "σ",
        "tau" => "τ",
        "upsilon" => "υ",
        "phi" => "ϕ",
        "varphi" => "φ",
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
        "cdot" => "·",
        "times" => "×",
        "div" => "÷",
        "approx" => "≈",
        "ne" | "neq" => "≠",
        "le" | "leq" => "≤",
        "ge" | "geq" => "≥",
        "equiv" => "≡",
        "propto" => "∝",
        "infty" => "∞",
        "circ" => "∘",
        "sum" => "∑",
        "prod" => "∏",
        "int" => "∫",
        "nabla" => "∇",
        "partial" => "∂",
        "to" | "rightarrow" => "→",
        "Rightarrow" => "⇒",
        "leftarrow" => "←",
        "leftrightarrow" => "↔",
        "Leftrightarrow" => "⇔",
        "in" => "∈",
        "notin" => "∉",
        "subset" => "⊂",
        "subseteq" => "⊆",
        "cup" => "∪",
        "cap" => "∩",
        "forall" => "∀",
        "exists" => "∃",
        "emptyset" => "∅",
        "ldots" => "…",
        "cdots" => "⋯",
        "sin" => "sin",
        "cos" => "cos",
        "tan" => "tan",
        "log" => "log",
        "ln" => "ln",
        "exp" => "exp",
        "lim" => "lim",
        "min" => "min",
        "max" => "max",
        "quad" => "  ",
        "qquad" => "    ",
        _ => return None,
    })
}

fn raised(body: &str, upper: bool) -> Option<String> {
    if upper && body == "∘" {
        return Some("°".into());
    }
    let (from, to) = if upper {
        ("0123456789+-=()in", "⁰¹²³⁴⁵⁶⁷⁸⁹⁺⁻⁼⁽⁾ⁱⁿ")
    } else {
        (
            "0123456789+-=()aehijklmnoprstuvx",
            "₀₁₂₃₄₅₆₇₈₉₊₋₌₍₎ₐₑₕᵢⱼₖₗₘₙₒₚᵣₛₜᵤᵥₓ",
        )
    };
    body.chars()
        .map(|ch| to.chars().nth(from.chars().position(|v| ch == v)?))
        .collect()
}

fn group(input: &mut Peekable<Chars>, depth: usize) -> Option<String> {
    if depth > 16 || input.next()? != '{' {
        return None;
    }
    let mut out = String::new();
    while *input.peek()? != '}' {
        out.push_str(&atom(input, depth + 1)?);
    }
    input.next();
    (!out.is_empty()).then_some(out)
}

fn atom(input: &mut Peekable<Chars>, depth: usize) -> Option<String> {
    if depth > 16 {
        return None;
    }
    let c = input.next()?;
    match c {
        '^' | '_' => {
            let value = if *input.peek()? == '{' {
                group(input, depth)?
            } else {
                atom(input, depth + 1)?
            };
            raised(&value, c == '^')
        }
        '\\' => {
            let mut word = String::new();
            while input.peek().is_some_and(|c| c.is_ascii_alphabetic()) {
                word.push(input.next()?);
            }
            match word.as_str() {
                "" => match input.next()? {
                    ',' | ' ' => Some(" ".into()),
                    v @ ('{' | '}' | '%' | '$' | '&' | '#' | '_') => Some(v.to_string()),
                    _ => None,
                },
                "sqrt" => Some(format!("√({})", group(input, depth)?)),
                "frac" | "tfrac" | "dfrac" => Some(format!(
                    "({})/({})",
                    group(input, depth)?,
                    group(input, depth)?
                )),
                "text" | "mathrm" | "operatorname" => group(input, depth),
                _ => symbol(&word).map(str::to_owned),
            }
        }
        '{' | '}' | '$' | '#' | '&' | '%' => None,
        _ => Some(c.to_string()),
    }
}

pub(super) fn plain(source: &str) -> Option<String> {
    if source.is_empty() || source.len() > 4096 || source.trim().is_empty() {
        return None;
    }
    let mut input = source.chars().peekable();
    let mut out = String::new();
    while input.peek().is_some() {
        out.push_str(&atom(&mut input, 0)?);
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn symbols_and_grouped_scripts_preserve_order() {
        assert_eq!(plain(r"A = \pi r^2").as_deref(), Some("A = π r²"));
        assert_eq!(plain(r"T_{12} = 18^\circ").as_deref(), Some("T₁₂ = 18°"));
        assert_eq!(
            plain(r"\sum_{i=1}^{n} x_i = \frac{n(n+1)}{2}").as_deref(),
            Some("∑ᵢ₌₁ⁿ xᵢ = (n(n+1))/(2)")
        );
        assert_eq!(plain(r"\sqrt{a^2+b^2}").as_deref(), Some("√(a²+b²)"));
    }
    #[test]
    fn unsupported_or_incomplete_equations_keep_the_source() {
        for value in [
            r"\unknown{x}",
            r"\frac{3}{2",
            r"\matrix{1 & 2}",
            r"x^{2q}",
            r"\href{file:///a}{a}",
            r"\sqrt{}",
        ] {
            assert!(plain(value).is_none());
        }
        assert!(plain(&"^".repeat(3000)).is_none());
        assert!(plain(&"x".repeat(5000)).is_none());
    }
}
