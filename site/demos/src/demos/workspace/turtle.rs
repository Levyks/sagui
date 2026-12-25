//! A small drawing language: a turtle walks, and its pen leaves lines.
use std::{collections::HashMap, rc::Rc};

pub const WORDS: &[&str] = &[
    "back", "color", "down", "forward", "if", "left", "let", "repeat", "right", "to",
    "up", "width",
];
/// Enough for any drawing here, and few enough that a mistake cannot hang.
const MOST_LINES: usize = 20_000;
const MOST_STEPS: usize = 200_000;
const DEEPEST: usize = 60;

#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    pub from: (f64, f64),
    pub to: (f64, f64),
    pub color: Rc<str>,
    pub width: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Problem {
    /// Counted from 0.
    pub line: usize,
    pub text: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Drawing {
    pub lines: Vec<Line>,
    pub problems: Vec<Problem>,
}

/// Draws as far as the program makes sense, and says where it stopped.
pub fn draw(source: &str) -> Drawing {
    let mut problems = Vec::new();
    let mut reader = Reader { tokens: tokens(source), at: 0 };
    let program = reader.steps(None, &mut problems);
    let mut turtle =
        Turtle { color: "ink".into(), width: 2.0, down: true, ..Turtle::default() };
    if let Err(problem) = turtle.run(&program, 0) {
        problems.push(problem);
    }
    Drawing { lines: turtle.lines, problems }
}

type Token = (usize, String);
type Try<T> = Result<T, Problem>;

fn wrong<T>(line: usize, text: impl Into<String>) -> Try<T> {
    Err(Problem { line, text: text.into() })
}

fn tokens(source: &str) -> Vec<Token> {
    let mut found = Vec::new();
    for (number, line) in source.lines().enumerate() {
        let mut rest = line.split('#').next().unwrap_or("").trim_start();
        while let Some(first) = rest.chars().next() {
            let word = |c: char| c.is_alphanumeric() || c == '_' || c == '.';
            let length = if word(first) {
                rest.find(|c| !word(c)).unwrap_or(rest.len())
            } else {
                first.len_utf8()
            };
            found.push((number, rest[..length].to_owned()));
            rest = rest[length..].trim_start();
        }
    }
    found
}

enum Sum {
    Number(f64),
    Name(String),
    Both(Box<Sum>, char, Box<Sum>),
}

enum Step {
    Forward(Sum, f64),
    Right(Sum, f64),
    Repeat(Sum, Vec<(usize, Step)>),
    If(Sum, char, Sum, Vec<(usize, Step)>),
    Let(String, Sum),
    To(String, Rc<Routine>),
    Call(String, Vec<Sum>),
    Color(String),
    Width(Sum),
    Pen(bool),
}

struct Routine {
    takes: Vec<String>,
    steps: Vec<(usize, Step)>,
}

struct Reader {
    tokens: Vec<Token>,
    at: usize,
}

impl Reader {
    fn line(&self) -> usize {
        self.tokens.get(self.at).or(self.tokens.last()).map_or(0, |t| t.0)
    }

    fn peek(&self) -> &str {
        self.tokens.get(self.at).map_or("", |t| &t.1)
    }

    fn next(&mut self) -> String {
        let token = self.peek().to_owned();
        self.at += 1;
        token
    }

    fn expect(&mut self, wanted: &str) -> Try<()> {
        // Said where the last word was, not at the start of the next line.
        let line = self.tokens.get(self.at.saturating_sub(1)).map_or(0, |t| t.0);
        if self.peek() == wanted {
            self.at += 1;
            return Ok(());
        }
        wrong(line, format!("expected “{wanted}” here"))
    }

    fn name(&mut self) -> Try<String> {
        let line = self.line();
        let name = self.next();
        if name.starts_with(char::is_alphabetic) && !WORDS.contains(&&*name) {
            return Ok(name);
        }
        wrong(line, "expected a name here")
    }

    /// Reads to the end, or to the brace that closes the one at `opened`.
    fn steps(
        &mut self,
        opened: Option<usize>,
        problems: &mut Vec<Problem>,
    ) -> Vec<(usize, Step)> {
        let mut steps = Vec::new();
        while !self.peek().is_empty() {
            let line = self.line();
            if self.peek() == "}" {
                self.at += 1;
                if opened.is_some() {
                    return steps;
                }
                problems
                    .push(Problem {
                        line, text: "nothing is open for this “}”".into()
                    });
                continue;
            }
            match self.step(problems) {
                Ok(step) => steps.push((line, step)),
                Err(problem) => {
                    problems.push(problem);
                    // Goes on with the next line, so one slip is one problem.
                    while !self.peek().is_empty() && self.line() == line {
                        self.at += 1;
                    }
                }
            }
        }
        if let Some(line) = opened {
            problems.push(Problem { line, text: "this “{” is never closed".into() });
        }
        steps
    }

    fn block(&mut self, problems: &mut Vec<Problem>) -> Try<Vec<(usize, Step)>> {
        let line = self.line();
        self.expect("{")?;
        Ok(self.steps(Some(line), problems))
    }

    fn step(&mut self, problems: &mut Vec<Problem>) -> Try<Step> {
        let line = self.line();
        Ok(match &*self.next() {
            "forward" => Step::Forward(self.sum()?, 1.0),
            "back" => Step::Forward(self.sum()?, -1.0),
            "right" => Step::Right(self.sum()?, 1.0),
            "left" => Step::Right(self.sum()?, -1.0),
            "width" => Step::Width(self.sum()?),
            "color" => Step::Color(self.name()?),
            "up" => Step::Pen(false),
            "down" => Step::Pen(true),
            "repeat" => Step::Repeat(self.sum()?, self.block(problems)?),
            "if" => {
                let left = self.sum()?;
                let sign = self.next();
                if sign != "<" && sign != ">" {
                    return wrong(line, "compare with “<” or “>”");
                }
                Step::If(
                    left,
                    if sign == "<" { '<' } else { '>' },
                    self.sum()?,
                    self.block(problems)?,
                )
            }
            "let" => {
                let name = self.name()?;
                self.expect("=")?;
                Step::Let(name, self.sum()?)
            }
            "to" => {
                let name = self.name()?;
                let takes = self.list(Self::name)?;
                Step::To(name, Rc::new(Routine { takes, steps: self.block(problems)? }))
            }
            name if self.peek() == "(" => {
                Step::Call(name.to_owned(), self.list(Self::sum)?)
            }
            word => {
                return wrong(
                    line,
                    format!("“{word}” is not something the turtle knows"),
                );
            }
        })
    }

    fn list<T>(&mut self, read: fn(&mut Self) -> Try<T>) -> Try<Vec<T>> {
        self.expect("(")?;
        let mut found = Vec::new();
        while self.peek() != ")" {
            found.push(read(self)?);
            if self.peek() != ")" {
                self.expect(",")?;
            }
        }
        self.at += 1;
        Ok(found)
    }

    fn sum(&mut self) -> Try<Sum> {
        self.chain(&["+", "-"], |r| r.chain(&["*", "/"], Self::value))
    }

    fn chain(&mut self, signs: &[&str], part: fn(&mut Self) -> Try<Sum>) -> Try<Sum> {
        let mut left = part(self)?;
        while signs.contains(&self.peek()) {
            let sign = self.next().chars().next().unwrap_or('+');
            left = Sum::Both(Box::new(left), sign, Box::new(part(self)?));
        }
        Ok(left)
    }

    fn value(&mut self) -> Try<Sum> {
        let line = self.tokens.get(self.at.saturating_sub(1)).map_or(0, |t| t.0);
        if self.peek() == "(" {
            self.at += 1;
            let inside = self.sum()?;
            self.expect(")")?;
            return Ok(inside);
        }
        if self.peek() == "-" {
            self.at += 1;
            return Ok(Sum::Both(
                Box::new(Sum::Number(0.0)),
                '-',
                Box::new(self.value()?),
            ));
        }
        if let Ok(number) = self.peek().parse() {
            self.at += 1;
            return Ok(Sum::Number(number));
        }
        self.name().map(Sum::Name).or_else(|_| wrong(line, "expected a number here"))
    }
}

#[derive(Default)]
struct Turtle {
    x: f64,
    y: f64,
    /// In degrees, 0 is up.
    facing: f64,
    down: bool,
    color: Rc<str>,
    width: f64,
    lines: Vec<Line>,
    routines: HashMap<String, Rc<Routine>>,
    /// The names of each call that is running, the program's first.
    names: Vec<HashMap<String, f64>>,
    steps: usize,
}

impl Turtle {
    fn value(&self, line: usize, sum: &Sum) -> Try<f64> {
        Ok(match sum {
            Sum::Number(number) => *number,
            Sum::Name(name) => {
                let known = |names: &HashMap<String, f64>| names.get(name).copied();
                match self
                    .names
                    .last()
                    .and_then(known)
                    .or(self.names.first().and_then(known))
                {
                    Some(value) => value,
                    None => return wrong(line, format!("“{name}” has no value yet")),
                }
            }
            Sum::Both(left, sign, right) => {
                let (left, right) = (self.value(line, left)?, self.value(line, right)?);
                match sign {
                    '+' => left + right,
                    '-' => left - right,
                    '*' => left * right,
                    _ if right == 0.0 => return wrong(line, "this divides by zero"),
                    _ => left / right,
                }
            }
        })
    }

    fn run(&mut self, steps: &[(usize, Step)], depth: usize) -> Try<()> {
        if self.names.is_empty() {
            self.names.push(HashMap::new());
        }
        for (line, step) in steps {
            let line = *line;
            self.steps += 1;
            if self.steps > MOST_STEPS {
                return wrong(line, "this never seems to end");
            }
            match step {
                Step::Forward(by, way) => {
                    let by = self.value(line, by)? * way;
                    let (sin, cos) = self.facing.to_radians().sin_cos();
                    let to = (self.x + by * sin, self.y - by * cos);
                    if self.down {
                        if self.lines.len() == MOST_LINES {
                            return wrong(line, format!("more than {MOST_LINES} lines"));
                        }
                        let (color, width) = (self.color.clone(), self.width);
                        self.lines.push(Line {
                            from: (self.x, self.y),
                            to,
                            color,
                            width,
                        });
                    }
                    (self.x, self.y) = to;
                }
                Step::Right(by, way) => self.facing += self.value(line, by)? * way,
                Step::Width(width) => {
                    self.width = self.value(line, width)?.clamp(0.5, 40.0)
                }
                Step::Color(color) => {
                    if !COLORS.iter().any(|(name, _)| name == color) {
                        let known: Vec<_> =
                            COLORS.iter().map(|(name, _)| *name).collect();
                        return wrong(
                            line,
                            format!("the colors are {}", known.join(", ")),
                        );
                    }
                    self.color = color.as_str().into();
                }
                Step::Pen(down) => self.down = *down,
                Step::Let(name, sum) => {
                    let value = self.value(line, sum)?;
                    self.names.last_mut().unwrap().insert(name.clone(), value);
                }
                Step::To(name, routine) => {
                    self.routines.insert(name.clone(), routine.clone());
                }
                Step::Repeat(times, steps) => {
                    for _ in 0..self.value(line, times)?.max(0.0) as usize {
                        self.run(steps, depth)?;
                        self.steps += 1;
                        if self.steps > MOST_STEPS {
                            return wrong(line, "this never seems to end");
                        }
                    }
                }
                Step::If(left, sign, right, steps) => {
                    let (left, right) =
                        (self.value(line, left)?, self.value(line, right)?);
                    if (*sign == '<' && left < right) || (*sign == '>' && left > right) {
                        self.run(steps, depth)?;
                    }
                }
                Step::Call(name, given) => {
                    let Some(routine) = self.routines.get(name).cloned() else {
                        return wrong(line, format!("nothing is called “{name}”"));
                    };
                    if given.len() != routine.takes.len() {
                        return wrong(
                            line,
                            format!("“{name}” takes {} values", routine.takes.len()),
                        );
                    }
                    if depth == DEEPEST {
                        return wrong(line, format!("“{name}” keeps calling itself"));
                    }
                    let mut names = HashMap::new();
                    for (name, sum) in routine.takes.iter().zip(given) {
                        names.insert(name.clone(), self.value(line, sum)?);
                    }
                    self.names.push(names);
                    self.run(&routine.steps, depth + 1)?;
                    self.names.pop();
                }
            }
        }
        Ok(())
    }
}

/// `ink` follows the theme. The others are read well on light and dark.
pub const COLORS: &[(&str, u32)] = &[
    ("ink", 0),
    ("red", 0xD6493F),
    ("orange", 0xDB8430),
    ("green", 0x3F9A5F),
    ("blue", 0x3D82D8),
    ("violet", 0x8567E8),
];

/// Every line indented by the braces around it.
pub fn tidy(source: &str) -> String {
    let mut depth = 0usize;
    let mut out = String::new();
    for line in source.lines() {
        let line = line.trim();
        let code = line.split('#').next().unwrap_or("");
        let closes_first = code.chars().take_while(|c| *c == '}').count();
        if !line.is_empty() {
            out.push_str(&"    ".repeat(depth.saturating_sub(closes_first)));
            out.push_str(line);
        }
        out.push('\n');
        depth =
            (depth + code.matches('{').count()).saturating_sub(code.matches('}').count());
    }
    out
}
