//! R180, R181: local names and calls of function values in formula text.
//! `LET` and `LAMBDA` are read here, not as calls: their names bring local
//! names into scope for the text after them, and a local name is stored by
//! its place among the names around it, never as text to look up.

use crate::case::same;
use crate::error::EngineError;
use crate::formula::{FormulaRef, Lambda, LambdaParam, Node, Target};
use crate::names::{Owner, is_plain};
use crate::parse::{Compiler, INVALID};
use crate::shared::{Shared, Text};

/// R180: a LET holds up to 126 names, as in Excel.
pub(crate) const MAX_LET_NAMES: usize = 126;

/// R180: a LAMBDA takes up to 253 parameters, as in Excel.
pub(crate) const MAX_PARAMS: usize = 253;

/// R180: a local name follows the rules for Names (R13): letters, digits and
/// `_`, not starting with a digit, never all capitals (so it can't read as a
/// cell, `TAX2023`, or as a function name, `SUM`), and not TRUE, FALSE or
/// `this`.
pub(crate) fn is_local_name(name: &str) -> bool {
    let all_capitals = name.chars().any(char::is_uppercase) && !name.chars().any(char::is_lowercase);
    let reserved = ["true", "false", "this"].iter().any(|word| same(name, word));
    is_plain(name) && !all_capitals && !reserved
}

/// Letters only, with at least one capital: how a function's name is written
/// (R181). Dots and digits may follow (`STDEV.S`, `LOG10`).
pub(crate) fn is_function_spelling(name: &str) -> bool {
    name.chars().any(char::is_uppercase) && !name.chars().any(char::is_lowercase)
}

impl Compiler<'_> {
    /// The local name in scope with this spelling, the innermost first,
    /// compared without case (R87).
    pub(crate) fn local(&self, name: &str) -> Option<u32> {
        self.locals
            .iter()
            .rposition(|local| same(local, name))
            .map(|level| level as u32)
    }

    /// A local name as written where LET or LAMBDA brings one in; `None`
    /// (with nothing read) when the text there isn't one.
    fn local_name(&mut self) -> Option<Text> {
        let start = self.at;
        let word = self.word();
        if is_local_name(word) {
            Some(Text::from(word))
        } else {
            self.at = start;
            None
        }
    }

    /// `LET(` has been read. Names and values, in order, then the result
    /// (R180). Each value sees the names before it, never its own.
    pub(crate) fn let_form(&mut self) -> Result<Node, EngineError> {
        self.enter()?;
        let base = self.locals.len();
        let read = self.let_parts(base);
        self.locals.truncate(base);
        self.depth -= 1;
        read
    }

    fn let_parts(&mut self, base: usize) -> Result<Node, EngineError> {
        let mut bindings: Vec<(Text, Node)> = Vec::new();
        loop {
            self.space();
            let name = self.local_name().ok_or(INVALID)?;
            // One LET can't bring in the same name twice.
            if self.locals[base..].iter().any(|local| same(local, &name)) {
                return Err(INVALID);
            }
            self.space();
            self.expect(',')?;
            self.space();
            let value = if self.peek() == Some(',') {
                Node::Omitted
            } else {
                self.expression(0)?
            };
            self.space();
            // A LET ends with its result, never with a value.
            self.expect(',')?;
            bindings.push((name.clone(), value));
            self.locals.push(name);
            if bindings.len() > MAX_LET_NAMES {
                return Err(INVALID);
            }
            self.space();
            let start = self.at;
            if self.local_name().is_some() {
                self.space();
                let another = self.peek() == Some(',');
                self.at = start;
                if another {
                    continue;
                }
            }
            let result = if self.peek() == Some(')') {
                Node::Omitted
            } else {
                self.expression(0)?
            };
            self.space();
            self.expect(')')?;
            return Ok(Node::Let(bindings, Box::new(result)));
        }
    }

    /// `LAMBDA(` has been read. Parameters, `[x]` for an optional one, then
    /// the body, which sees them all (R180).
    pub(crate) fn lambda_form(&mut self) -> Result<Node, EngineError> {
        self.enter()?;
        let base = self.locals.len();
        let read = self.lambda_parts(base);
        self.locals.truncate(base);
        self.depth -= 1;
        read
    }

    fn lambda_parts(&mut self, base: usize) -> Result<Node, EngineError> {
        let mut params: Vec<LambdaParam> = Vec::new();
        loop {
            self.space();
            let start = self.at;
            if let Some(param) = self.param() {
                self.space();
                if self.eat(',') {
                    if self.locals[base..].iter().any(|local| same(local, &param.name)) {
                        return Err(INVALID);
                    }
                    self.locals.push(param.name.clone());
                    params.push(param);
                    if params.len() > MAX_PARAMS {
                        return Err(INVALID);
                    }
                    continue;
                }
            }
            self.at = start;
            // `LAMBDA()` and `LAMBDA(x,)` have no body.
            if matches!(self.peek(), Some(')' | ',') | None) {
                return Err(INVALID);
            }
            let body = self.expression(0)?;
            self.space();
            self.expect(')')?;
            return Ok(Node::Lambda(Shared::new(Lambda { params, body })));
        }
    }

    /// `x` or `[x]`, or `None` with nothing read.
    fn param(&mut self) -> Option<LambdaParam> {
        let start = self.at;
        let optional = self.eat('[');
        if optional {
            self.space();
        }
        let Some(name) = self.local_name() else {
            self.at = start;
            return None;
        };
        if optional {
            self.space();
            if !self.eat(']') {
                self.at = start;
                return None;
            }
        }
        Some(LambdaParam { name, optional })
    }

    /// R181: `name(` for a name the function table doesn't have: a local
    /// name, a Name or block (whose value is called), or a name nothing
    /// holds yet, which waits for one. `None` when the name can't be a
    /// Name's (`NOSUCH`, `A.B`): it stays an unknown function.
    pub(crate) fn callee(&mut self, name: &str) -> Option<Node> {
        if let Some(level) = self.local(name) {
            return Some(Node::Local(level, Text::from(name)));
        }
        if !is_local_name(name) {
            return None;
        }
        let target = match self.doc.namespace.owner(name) {
            Some(Owner::Name(id)) => Target::Name(id),
            Some(Owner::Block(id)) => Target::Block(id),
            None => {
                self.doc.note_unresolved(crate::case::fold(name));
                Target::Unresolved(Text::from(name))
            }
        };
        Some(Node::Reference(FormulaRef {
            target,
            path: Vec::new(),
            range: None,
            deleted: false,
        }))
    }

    /// R199: the Name or block a file's text calls, before its `(`. A call
    /// follows its Name through a rename, so a file can hold one by a name
    /// that can't be typed there: with a space (`'Tax rate'(5)`), or a
    /// function's (`Sum(5)`, where the function itself is saved as `SUM`).
    pub(crate) fn saved_callee(&self, name: &str) -> Option<Node> {
        if !self.saved || self.peek() != Some('(') || self.local(name).is_some() {
            return None;
        }
        let (target, spelled) = match self.doc.namespace.owner(name)? {
            Owner::Name(id) => (Target::Name(id), &*self.doc.named_item(id)?.name),
            Owner::Block(id) => (Target::Block(id), self.doc.block_name(id)?),
        };
        (spelled == name).then(|| {
            Node::Reference(FormulaRef {
                target,
                path: Vec::new(),
                range: None,
                deleted: false,
            })
        })
    }

    /// A call of what `callee` gives; its `(` has been read.
    pub(crate) fn invoke(&mut self, callee: Node) -> Result<Node, EngineError> {
        self.enter()?;
        let arguments = self.arguments();
        self.depth -= 1;
        Ok(Node::Invoke(Box::new(callee), arguments?))
    }

    /// R181: `(…)` right after something that can give a function — a
    /// LAMBDA, a call (a LET too), another such call or a group — calls what it gives,
    /// as often as written: `LAMBDA(x, x*2)(5)`, `make(2)(3)`.
    pub(crate) fn invocations(&mut self, mut node: Node) -> Result<Node, EngineError> {
        while self.peek() == Some('(') && invocable(&node) {
            self.at += 1;
            node = self.invoke(node)?;
        }
        Ok(node)
    }
}

/// What `(…)` right after it calls. An error stands where a deleted Name
/// was called (`#REF!(100)`), so the text it prints reads again.
fn invocable(node: &Node) -> bool {
    matches!(
        node,
        Node::Lambda(_)
            | Node::Let(..)
            | Node::Invoke(..)
            | Node::Group(_)
            | Node::Call(..)
            | Node::Local(..)
            | Node::Error(_)
    )
}
