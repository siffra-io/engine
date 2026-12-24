//! R55: formula text into a compiled tree. The grammar follows Excel's. The
//! references inside it are read in `references.rs`; every
//! reference is read with R41's text and stored by id and position.

use crate::document::{BlockId, Document};
use crate::error::EngineError;
use crate::formula::{Infix, Node, Prefix, Target};
use crate::functions::Functions;
use crate::kinds::ErrorKind;
use crate::limits::MAX_FORMULA_DEPTH;
use crate::names::is_letter;
use crate::shared::Text;

/// The postfix `%` binds tighter than every binary operator (R55).
const PERCENT: u8 = 6;

pub(crate) const INVALID: EngineError = EngineError::InvalidFormula;

/// Reads one formula's text. It holds the document mutably only to give keys
/// their ids (R40) and to note unresolved names.
pub(crate) struct Compiler<'a> {
    pub(crate) doc: &'a mut Document,
    pub(crate) functions: &'a Functions,
    pub(crate) text: &'a str,
    pub(crate) at: usize,
    /// Where relative grid parts are measured from: the formula's Grid cell,
    /// else A1.
    pub(crate) origin: (u32, u32),
    /// The block holding the formula; `None` for a named item.
    pub(crate) own: Option<BlockId>,
    /// A validation object's or a look's formula: a plain cell means the
    /// checked cell's block, whichever it is.
    pub(crate) any_block: bool,
    /// The formula sits in a property of its block other than `data`, so it
    /// is on no row of the block's Table (R153).
    pub(crate) outside_table: bool,
    /// The text comes from a file, which keeps what older rules let in.
    pub(crate) saved: bool,
    /// The steps being read are kept as written, whatever is there now: a
    /// saved text's that don't fit it (R199).
    pub(crate) as_written: bool,
    /// How many groups, calls, array literals and unary operators the reader
    /// is inside (R90, gate 5).
    pub(crate) depth: usize,
    /// R180: the LET names and LAMBDA parameters in scope, outermost first.
    pub(crate) locals: Vec<Text>,
}

impl<'a> Compiler<'a> {
    /// The whole formula: `=` then one expression.
    pub(crate) fn formula(&mut self) -> Result<Node, EngineError> {
        if !self.eat('=') {
            return Err(INVALID);
        }
        let node = self.expression(0)?;
        self.space();
        if self.at != self.text.len() {
            return Err(INVALID);
        }
        Ok(node)
    }

    /// Just one reference, as R41 text (used when an unresolved name binds).
    pub(crate) fn reference_only(&mut self) -> Result<Node, EngineError> {
        let node = self.primary()?;
        if self.at != self.text.len() || !matches!(node, Node::Reference(_)) {
            return Err(INVALID);
        }
        Ok(node)
    }

    // --- Reading characters -------------------------------------------------

    pub(crate) fn rest(&self) -> &'a str {
        &self.text[self.at..]
    }

    pub(crate) fn peek(&self) -> Option<char> {
        self.rest().chars().next()
    }

    pub(crate) fn peek_second(&self) -> Option<char> {
        self.rest().chars().nth(1)
    }

    pub(crate) fn eat(&mut self, c: char) -> bool {
        if self.peek() == Some(c) {
            self.at += c.len_utf8();
            true
        } else {
            false
        }
    }

    pub(crate) fn expect(&mut self, c: char) -> Result<(), EngineError> {
        if self.eat(c) { Ok(()) } else { Err(INVALID) }
    }

    pub(crate) fn space(&mut self) {
        let trimmed = self.rest().trim_start_matches([' ', '\t', '\n', '\r']);
        self.at = self.text.len() - trimmed.len();
    }

    /// Letters, ASCII digits and `_`.
    pub(crate) fn word(&mut self) -> &'a str {
        let rest = &self.text[self.at..];
        let end = rest
            .find(|c: char| !(is_letter(c) || c.is_ascii_digit() || c == '_'))
            .unwrap_or(rest.len());
        self.at += end;
        &rest[..end]
    }

    // --- Expressions (R55) ---------------------------------------------------

    /// Binary operators by binding power, left-associative, with `%` above
    /// them all and unary signs above `%`.
    pub(crate) fn expression(&mut self, min: u8) -> Result<Node, EngineError> {
        let mut left = self.unary()?;
        loop {
            // `B3#`, right after a Grid cell: its whole spill.
            if self.peek() == Some('#')
                && let Node::Reference(reference) = &mut left
            {
                let cell = matches!(reference.path.last(), Some(crate::formula::RefStep::Cell(_)));
                if !cell || reference.range.is_some() {
                    return Err(INVALID);
                }
                reference.range = Some(crate::formula::RangePart::Spill);
                self.at += 1;
                continue;
            }
            self.space();
            if PERCENT >= min && self.peek() == Some('%') {
                self.at += 1;
                // `%` nests its operand one level deeper (R90).
                if self.depth + nesting(&left) + 1 > MAX_FORMULA_DEPTH {
                    return Err(EngineError::TooDeep);
                }
                left = Node::Percent(Box::new(left));
                continue;
            }
            let Some((op, length)) = self.infix() else { break };
            if op.level() < min {
                break;
            }
            self.at += length;
            let right = self.expression(op.level() + 1)?;
            if op == Infix::Range && !(self.reference_result(&left) || self.reference_result(&right)) {
                return Err(INVALID);
            }
            // Operators of one level join one flat chain (gate 5).
            match &mut left {
                Node::Chain(_, rest) if rest.first().is_some_and(|(first, _)| first.level() == op.level()) => {
                    rest.push((op, right));
                }
                _ => left = Node::Chain(Box::new(left), vec![(op, right)]),
            }
        }
        Ok(left)
    }

    pub(crate) fn infix(&self) -> Option<(Infix, usize)> {
        let rest = self.rest();
        let two = [
            ("<=", Infix::LessOrEqual),
            (">=", Infix::GreaterOrEqual),
            ("<>", Infix::NotEqual),
        ];
        if let Some(&(_, op)) = two.iter().find(|(symbol, _)| rest.starts_with(symbol)) {
            return Some((op, 2));
        }
        let op = match rest.chars().next()? {
            ':' => Infix::Range,
            '^' => Infix::Power,
            '*' => Infix::Times,
            '/' => Infix::Divide,
            '+' => Infix::Add,
            '-' => Infix::Subtract,
            '&' => Infix::Join,
            '=' => Infix::Equal,
            '<' => Infix::Less,
            '>' => Infix::Greater,
            _ => return None,
        };
        Some((op, 1))
    }

    /// R209 extends colon endpoints to reference-returning calls. Ordinary
    /// typed ranges still use the existing same-Grid token grammar.
    fn reference_result(&self, node: &Node) -> bool {
        match node {
            Node::Group(n) => self.reference_result(n),
            Node::Local(..) | Node::Let(..) | Node::Invoke(..) => true,
            Node::Call(id, _) => self
                .functions
                .entry(*id)
                .is_some_and(|e| matches!(&*e.name, "INDEX" | "IF" | "TRIMRANGE")),
            _ => false,
        }
    }

    /// Unary signs, read in a loop so a long chain never recurses: each one
    /// is a level (R90).
    pub(crate) fn unary(&mut self) -> Result<Node, EngineError> {
        let mut signs = Vec::new();
        loop {
            self.space();
            let sign = if self.eat('-') {
                Prefix::Minus
            } else if self.eat('+') {
                Prefix::Plus
            } else {
                break;
            };
            self.enter()?;
            signs.push(sign);
        }
        let operand = self.primary().and_then(|node| self.invocations(node));
        self.depth -= signs.len();
        let mut node = operand?;
        for sign in signs.into_iter().rev() {
            node = Node::Prefix(sign, Box::new(node));
        }
        Ok(node)
    }

    /// One level deeper: a group, a call, an array literal or a unary sign.
    /// Past the limit it answers `too_deep` before reading any further, so
    /// deep text never runs the stack out (R90, gate 5).
    pub(crate) fn enter(&mut self) -> Result<(), EngineError> {
        if self.depth >= MAX_FORMULA_DEPTH {
            return Err(EngineError::TooDeep);
        }
        self.depth += 1;
        Ok(())
    }

    pub(crate) fn primary(&mut self) -> Result<Node, EngineError> {
        self.space();
        let Some(c) = self.peek() else { return Err(INVALID) };
        match c {
            '(' => {
                self.at += 1;
                self.enter()?;
                let inner = self.expression(0);
                self.depth -= 1;
                let inner = inner?;
                self.space();
                self.expect(')')?;
                Ok(Node::Group(Box::new(inner)))
            }
            '"' => Ok(Node::Text(Text::from(self.text_literal()?.as_str()))),
            '{' => self.array(),
            '[' if self.peek_second() == Some('@') => self.here(),
            '[' => self.list(),
            '#' => Ok(Node::Error(self.error_literal()?)),
            '\'' => {
                let name = self.quoted()?;
                if let Some(callee) = self.saved_callee(&name) {
                    self.at += 1;
                    return self.invoke(callee);
                }
                self.named(&name, true)
            }
            _ => {
                if let Some(token) = self.grid_token(&Target::Own)? {
                    if !self.any_block {
                        self.own()?;
                    }
                    return self.own_grid(token);
                }
                if (c.is_ascii_digit() || c == '.')
                    && let Some(number) = self.number()?
                {
                    return Ok(Node::Number(number));
                }
                if is_letter(c) || c.is_ascii_digit() || c == '_' {
                    return self.word_start();
                }
                Err(INVALID)
            }
        }
    }

    /// A function call, TRUE or FALSE, or a name.
    pub(crate) fn word_start(&mut self) -> Result<Node, EngineError> {
        let start = self.at;
        // A function name may hold dots (`STDEV.S`), so look past them for `(`.
        let rest = self.rest();
        let end = rest
            .find(|c: char| !(is_letter(c) || c.is_ascii_digit() || c == '_' || c == '.'))
            .unwrap_or(rest.len());
        if rest[end..].starts_with('(') {
            let name = rest[..end].to_string();
            self.at += end;
            let callee = self.saved_callee(&name);
            self.at += 1;
            if let Some(callee) = callee {
                return self.invoke(callee);
            }
            return self.call(&name);
        }
        let dotted = &rest[..end];
        let word = self.word().to_string();
        let next = self.peek();
        if !matches!(next, Some('.' | '[' | '!')) {
            if word.eq_ignore_ascii_case("TRUE") {
                return Ok(Node::Boolean(true));
            }
            if word.eq_ignore_ascii_case("FALSE") {
                return Ok(Node::Boolean(false));
            }
            // R180: a local name hides a Name or block of its spelling.
            if let Some(level) = self.local(&word) {
                return Ok(Node::Local(level, Text::from(word.as_str())));
            }
        }
        // R181: a built-in function's name, written in capitals without
        // brackets, is the function itself (`BYROW(data, SUM)`).
        if crate::parse_local::is_function_spelling(dotted)
            && !matches!(rest[end..].chars().next(), Some('[' | '!'))
            && !dotted.eq_ignore_ascii_case("LET")
            && !dotted.eq_ignore_ascii_case("LAMBDA")
            && let Some(id) = self.functions.id(dotted)
        {
            self.at = start + end;
            return Ok(Node::Function(id));
        }
        if word.is_empty() {
            self.at = start;
            return Err(INVALID);
        }
        self.named(&word, false)
    }

    pub(crate) fn call(&mut self, name: &str) -> Result<Node, EngineError> {
        if name.eq_ignore_ascii_case("LET") {
            return self.let_form();
        }
        if name.eq_ignore_ascii_case("LAMBDA") {
            return self.lambda_form();
        }
        if name.eq_ignore_ascii_case("PREVIOUS") || name.eq_ignore_ascii_case("NEXT") {
            let inside = self.at;
            match self.neighbour(name.eq_ignore_ascii_case("PREVIOUS")) {
                // A file saved before R241 can hold the word as a function
                // there never was: it still reads as that.
                Err(_) if self.saved => self.at = inside,
                read => return read,
            }
        }
        self.enter()?;
        let arguments = self.arguments();
        self.depth -= 1;
        let arguments = arguments?;
        match self.functions.id(name) {
            Some(id) => {
                let entry = self.functions.entry(id).ok_or(INVALID)?;
                let count = arguments.len();
                if count >= entry.min && entry.max.is_none_or(|max| count <= max) {
                    return Ok(Node::Call(id, arguments));
                }
                // R199: saved before there was such a function, which takes
                // another number of arguments: it stays unknown.
                if self.saved {
                    return Ok(Node::UnknownCall(Text::from(name.to_uppercase().as_str()), arguments));
                }
                Err(INVALID)
            }
            None => Ok(match self.callee(name) {
                Some(callee) => Node::Invoke(Box::new(callee), arguments),
                None => Node::UnknownCall(Text::from(name.to_uppercase().as_str()), arguments),
            }),
        }
    }

    pub(crate) fn arguments(&mut self) -> Result<Vec<Node>, EngineError> {
        let mut arguments = Vec::new();
        self.space();
        if !self.eat(')') {
            loop {
                self.space();
                let argument = if matches!(self.peek(), Some(',' | ')')) {
                    Node::Omitted
                } else {
                    self.expression(0)?
                };
                arguments.push(argument);
                self.space();
                if self.eat(',') {
                    continue;
                }
                self.expect(')')?;
                break;
            }
        }
        Ok(arguments)
    }

    // --- Literals -----------------------------------------------------------

    /// `"text"` with `""` for a quote.
    pub(crate) fn text_literal(&mut self) -> Result<String, EngineError> {
        self.expect('"')?;
        let mut text = String::new();
        loop {
            let c = self.peek().ok_or(INVALID)?;
            self.at += c.len_utf8();
            if c != '"' {
                text.push(c);
            } else if self.eat('"') {
                text.push('"');
            } else {
                return Ok(text);
            }
        }
    }

    /// An error literal of R89, in any case.
    pub(crate) fn error_literal(&mut self) -> Result<ErrorKind, EngineError> {
        let rest = self.rest();
        let found = ErrorKind::ALL
            .iter()
            .filter(|kind| {
                let name = kind.model_name();
                rest.get(..name.len())
                    .is_some_and(|start| start.eq_ignore_ascii_case(name))
            })
            .max_by_key(|kind| kind.model_name().len())
            .copied()
            .ok_or(INVALID)?;
        self.at += found.model_name().len();
        Ok(found)
    }

    /// A number: digits, an optional fraction and an optional exponent. Answers
    /// `None` when the text goes on as a name (`2023Tax`).
    pub(crate) fn number(&mut self) -> Result<Option<f64>, EngineError> {
        let rest = self.rest();
        let bytes = rest.as_bytes();
        let mut end = 0;
        let digits = |from: usize| bytes[from..].iter().take_while(|b| b.is_ascii_digit()).count();
        let whole = digits(0);
        end += whole;
        let mut fraction = 0;
        if bytes.get(end) == Some(&b'.') {
            fraction = digits(end + 1);
            end += 1 + fraction;
        }
        if whole + fraction == 0 {
            return Ok(None);
        }
        if matches!(bytes.get(end), Some(b'e' | b'E')) {
            let sign = usize::from(matches!(bytes.get(end + 1), Some(b'+' | b'-')));
            let exponent = digits(end + 1 + sign);
            if exponent > 0 {
                end += 1 + sign + exponent;
            }
        }
        if rest[end..]
            .chars()
            .next()
            .is_some_and(|c| is_letter(c) || c.is_ascii_digit() || c == '_')
        {
            return Ok(None);
        }
        let number: f64 = rest[..end].parse().map_err(|_| INVALID)?;
        // A number too large to hold is refused, as Excel does (gate 5).
        if !number.is_finite() {
            return Err(INVALID);
        }
        self.at += end;
        Ok(Some(number))
    }

    /// `{1,2;3,4}`: constants only, rows of one length.
    pub(crate) fn array(&mut self) -> Result<Node, EngineError> {
        self.expect('{')?;
        // An array literal is a level, though it holds only constants (R90).
        if self.depth >= MAX_FORMULA_DEPTH {
            return Err(EngineError::TooDeep);
        }
        let mut rows: Vec<Vec<Node>> = vec![Vec::new()];
        loop {
            self.space();
            let element = self.constant()?;
            rows.last_mut().ok_or(INVALID)?.push(element);
            self.space();
            match self.peek() {
                Some(',') => self.at += 1,
                Some(';') => {
                    self.at += 1;
                    rows.push(Vec::new());
                }
                Some('}') => {
                    self.at += 1;
                    break;
                }
                _ => return Err(INVALID),
            }
        }
        if rows.iter().any(|row| row.len() != rows[0].len()) {
            return Err(INVALID);
        }
        Ok(Node::Array(rows))
    }

    /// `["Base", "Upside"]`: a List of constants, as an array literal holds
    /// (R151). `[]` is the empty List.
    pub(crate) fn list(&mut self) -> Result<Node, EngineError> {
        self.expect('[')?;
        // A list literal is a level, as an array literal is (R90).
        if self.depth >= MAX_FORMULA_DEPTH {
            return Err(EngineError::TooDeep);
        }
        let mut items = Vec::new();
        self.space();
        if self.peek() == Some(']') {
            self.at += 1;
            return Ok(Node::List(items));
        }
        loop {
            self.space();
            items.push(self.constant()?);
            self.space();
            match self.peek() {
                Some(',') => self.at += 1,
                Some(']') => {
                    self.at += 1;
                    break;
                }
                _ => return Err(INVALID),
            }
        }
        Ok(Node::List(items))
    }

    pub(crate) fn constant(&mut self) -> Result<Node, EngineError> {
        match self.peek().ok_or(INVALID)? {
            '"' => Ok(Node::Text(Text::from(self.text_literal()?.as_str()))),
            '#' => Ok(Node::Error(self.error_literal()?)),
            '-' => {
                self.at += 1;
                Ok(Node::Number(-self.number()?.ok_or(INVALID)?))
            }
            c if c.is_ascii_digit() || c == '.' => Ok(Node::Number(self.number()?.ok_or(INVALID)?)),
            _ => match self.word() {
                word if word.eq_ignore_ascii_case("TRUE") => Ok(Node::Boolean(true)),
                word if word.eq_ignore_ascii_case("FALSE") => Ok(Node::Boolean(false)),
                _ => Err(INVALID),
            },
        }
    }
}

/// How deeply groups, calls, array literals, unary signs and `%` nest inside
/// a tree (R90). Walked with a list, not recursion, so any tree is safe.
pub(crate) fn nesting(node: &Node) -> usize {
    let mut deepest = 0;
    let mut stack = vec![(node, 0usize)];
    while let Some((node, depth)) = stack.pop() {
        let inner = match node {
            Node::Prefix(..)
            | Node::Percent(_)
            | Node::Group(_)
            | Node::Call(..)
            | Node::UnknownCall(..)
            | Node::Array(_)
            | Node::List(_)
            | Node::Let(..)
            | Node::Lambda(_)
            | Node::Invoke(..) => depth + 1,
            _ => depth,
        };
        deepest = deepest.max(inner);
        match node {
            Node::Prefix(_, child) | Node::Percent(child) | Node::Group(child) => stack.push((child, inner)),
            Node::Chain(first, rest) => {
                stack.push((first, inner));
                stack.extend(rest.iter().map(|(_, operand)| (operand, inner)));
            }
            Node::Call(_, children) | Node::UnknownCall(_, children) => {
                stack.extend(children.iter().map(|child| (child, inner)));
            }
            Node::Let(bindings, result) => {
                stack.extend(bindings.iter().map(|(_, value)| (value, inner)));
                stack.push((result, inner));
            }
            Node::Lambda(lambda) => stack.push((&lambda.body, inner)),
            Node::Invoke(callee, children) => {
                stack.push((callee, inner));
                stack.extend(children.iter().map(|child| (child, inner)));
            }
            _ => {}
        }
    }
    deepest
}
