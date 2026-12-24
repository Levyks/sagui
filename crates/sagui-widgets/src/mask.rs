//! Fixed formats such as `000.000.000-00`. The model keeps only what the user
//! entered; the literals exist on screen.

#[derive(Debug, Clone, Copy, PartialEq)]
enum Token {
    Digit,
    Letter,
    Any,
    Literal(char),
}

impl Token {
    fn accepts(self, c: char) -> bool {
        match self {
            Self::Digit => c.is_ascii_digit(),
            Self::Letter => c.is_alphabetic(),
            Self::Any => c.is_alphanumeric(),
            Self::Literal(_) => false,
        }
    }
}

#[derive(Debug)]
pub(crate) struct Mask(Vec<Token>);

impl Mask {
    pub fn new(pattern: &str) -> Self {
        Self(
            pattern
                .chars()
                .map(|c| match c {
                    '0' => Token::Digit,
                    'A' => Token::Letter,
                    '*' => Token::Any,
                    other => Token::Literal(other),
                })
                .collect(),
        )
    }

    pub fn slots(&self) -> usize {
        self.0
            .iter()
            .filter(|t| !matches!(t, Token::Literal(_)))
            .count()
    }

    /// The text on screen for `raw`, and where each caret position of `raw`
    /// (`len + 1` of them) is in it, in chars. Literals appear once something
    /// follows them, or when every slot is filled.
    pub fn format(&self, raw: &str) -> (String, Vec<usize>) {
        let mut shown = String::new();
        let mut len = 0;
        let mut positions = Vec::new();
        let mut literals = String::new();
        let mut tokens = self.0.iter();
        let mut chars = raw.chars().peekable();
        while chars.peek().is_some() {
            let Some(&token) = tokens.next() else {
                break;
            };
            if let Token::Literal(literal) = token {
                literals.push(literal);
                continue;
            }
            // Characters written by the application that do not fit are not shown.
            while chars.peek().is_some_and(|&c| !token.accepts(c)) {
                chars.next();
                positions.push(len);
            }
            let Some(c) = chars.next() else {
                break;
            };
            len += literals.chars().count();
            shown.push_str(&literals);
            literals.clear();
            positions.push(len);
            shown.push(c);
            len += 1;
        }
        let rest = tokens.as_slice();
        if len > 0 && rest.iter().all(|t| matches!(t, Token::Literal(_))) {
            for &token in rest {
                if let Token::Literal(literal) = token {
                    literals.push(literal);
                }
            }
            len += literals.chars().count();
            shown.push_str(&literals);
        }
        positions.extend(chars.map(|_| len));
        positions.push(len);
        (shown, positions)
    }

    /// The characters of `raw` that fit the slots in order.
    pub fn conform(&self, raw: &str) -> String {
        let mut slots = self
            .0
            .iter()
            .filter(|t| !matches!(t, Token::Literal(_)))
            .peekable();
        raw.chars()
            .filter(|&c| slots.next_if(|t| t.accepts(c)).is_some())
            .collect()
    }

    /// The raw characters in `input`, which is inserted before slot `slot`. It may
    /// be typed, or pasted with or without the literals.
    pub fn extract(&self, input: &str, slot: usize) -> String {
        // Digits in the literals (a country code) are only taken for literals in
        // text that shows its punctuation.
        let formatted = input.chars().nth(1).is_some()
            && self.0.iter().any(|t| {
                matches!(t, Token::Literal(l) if !l.is_alphanumeric() && !l.is_whitespace() && input.contains(*l))
            });
        let mut at = if slot == 0 {
            0
        } else {
            self.0
                .iter()
                .enumerate()
                .filter(|(_, t)| !matches!(t, Token::Literal(_)))
                .nth(slot - 1)
                .map_or(self.0.len(), |(i, _)| i + 1)
        };
        let mut raw = String::new();
        for c in input.chars() {
            let mut was_literal = false;
            while let Some(&Token::Literal(literal)) = self.0.get(at)
                && !was_literal
            {
                at += 1;
                was_literal = formatted && literal == c;
            }
            if was_literal {
                continue;
            }
            match self.0.get(at) {
                Some(token) if token.accepts(c) => {
                    raw.push(c);
                    at += 1;
                }
                Some(_) => {}
                None => break,
            }
        }
        raw
    }
}

#[cfg(test)]
mod tests {
    use super::Mask;

    #[test]
    fn formats_lazily_and_maps_caret_positions() {
        let mask = Mask::new("(00) 00");
        assert_eq!(mask.format(""), (String::new(), vec![0]));
        assert_eq!(mask.format("12"), ("(12".into(), vec![1, 2, 3]));
        assert_eq!(mask.format("123"), ("(12) 3".into(), vec![1, 2, 5, 6]));
        assert_eq!(Mask::new("00%").format("12").0, "12%");
    }

    #[test]
    fn reads_formatted_and_raw_pastes() {
        let mask = Mask::new("+55 (00) 0000");
        assert_eq!(mask.extract("+55 (11) 2222", 0), "112222");
        assert_eq!(mask.extract("112222", 0), "112222");
        assert_eq!(mask.extract("5", 0), "5");
        let cpf = Mask::new("000.000.000-00");
        assert_eq!(cpf.extract("111.444.777-35", 0), "11144477735");
        assert_eq!(cpf.extract("111 444 777 35", 0), "11144477735");
        assert_eq!(cpf.extract("abc1", 3), "1");
        assert_eq!(Mask::new("AA-**").conform("a1b2c"), "ab2c");
    }
}
