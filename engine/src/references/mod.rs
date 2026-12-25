//! R41, R55: the references inside formula text. Each is read with R41's
//! text and stored by id and position; a name nothing holds is stored
//! unresolved.

pub(crate) mod address;
pub(crate) mod lookup;
pub(crate) mod lookup_index;
pub(crate) mod move_refs;
pub(crate) mod opening;
pub(crate) mod pointers;
pub(crate) mod positions;
pub(crate) mod reach;
pub(crate) mod read;
pub(crate) mod read_ranges;
pub(crate) mod read_walk;
pub(crate) mod reference_graph;
pub(crate) mod reference_reads;
pub(crate) mod reference_view;
pub(crate) mod shift;

use crate::address::{Address, Root, Step, column_position};
use crate::case::fold;
use crate::document::{BlockId, DATA};
use crate::error::{EngineError, Question};
use crate::formula::{Away, Bracket, CellRef, Coord, Extent, FormulaRef, Node, RangePart, RefStep, Target};
use crate::formula_printer::{BROKEN, Printer, here_field, quote_field};
use crate::limits::{GRID_COLUMNS, GRID_ROWS};
use crate::names::{Owner, check_block_name, is_letter, is_plain};
use crate::parse::{Compiler, INVALID};
use crate::reach::Reached;
use crate::shared::Text;
use crate::table::FieldId;
use crate::value::Value;

/// R137: `this` in any spelling.
pub(crate) fn is_this(name: &str) -> bool {
    crate::case::same(name, "this")
}

/// A grid reference read from text: one cell, or an area.
pub(crate) enum GridToken {
    Cell(CellRef),
    Area(Extent, Extent),
}

/// What a reference's path reaches in the document now, as far as the
/// compiler needs to know to pick the next step (R41).
pub(crate) enum Seen {
    Object,
    List,
    Array,
    Table(Option<FieldId>),
    Grid,
    /// Something else is there (a literal, a blank cell).
    Other,
    /// Nothing is there; the error says why (R41).
    Missing(EngineError),
    /// Nothing is there yet: a blank cell or a missing key. A later value can
    /// fill it, so steps into it are stored as written (gate 5).
    Nothing,
    /// The value isn't known: the name is unresolved.
    Unknown,
}

impl Compiler<'_> {
    /// Text in single quotes, where `''` is one quote (R41).
    pub(crate) fn quoted(&mut self) -> Result<String, EngineError> {
        self.expect('\'')?;
        let mut text = String::new();
        loop {
            let c = self.peek().ok_or(INVALID)?;
            self.at += c.len_utf8();
            if c != '\'' {
                text.push(c);
            } else if self.eat('\'') {
                text.push('\'');
            } else {
                return Ok(text);
            }
        }
    }

    pub(crate) fn own(&self) -> Result<BlockId, EngineError> {
        // A plain cell in a named item's formula has no Grid of its own.
        self.own.ok_or(EngineError::InvalidReference)
    }

    /// A reference that starts with a name (R41). A name nothing holds is
    /// stored unresolved.
    pub(crate) fn named(&mut self, name: &str, quoted: bool) -> Result<Node, EngineError> {
        let allowed = |c: char| is_letter(c) || c.is_ascii_digit() || (quoted && c == ' ');
        if name.is_empty() || !name.chars().all(allowed) {
            return Err(EngineError::InvalidReference);
        }
        // R137: `this`, in any spelling, is the block that holds the formula.
        // No block or name can hold it (R13), so it never meets the namespace.
        if is_this(name) {
            if !self.any_block {
                self.own()?;
            }
            return self.steps(Target::This, Vec::new());
        }
        let target = match self.doc.namespace.owner(name) {
            Some(Owner::Block(id)) => Target::Block(id),
            Some(Owner::Name(id)) => Target::Name(id),
            // A quoted name R13 forbids ('A1', 'TRUE', '123') could never be
            // claimed, and its text would change meaning (gate 5). A name
            // that matches without case ('SALES BY REGION') is still found.
            None if quoted && check_block_name(name).is_err() => return Err(EngineError::InvalidReference),
            None => {
                self.doc.note_unresolved(fold(name));
                Target::Unresolved(Text::from(name))
            }
        };
        self.steps(target, Vec::new())
    }

    /// The steps after a reference's start, up to the end of the reference.
    ///
    /// R199: in a text a file holds, steps that don't fit what is there now
    /// are kept as written, as they are when a name is taken after its
    /// formula was typed (gate 5): the formula opens and shows its error.
    pub(crate) fn steps(&mut self, target: Target, path: Vec<RefStep>) -> Result<Node, EngineError> {
        if !self.saved {
            return self.steps_now(target, path);
        }
        let start = self.at;
        if let Ok(read) = self.steps_now(target.clone(), path.clone()) {
            return Ok(read);
        }
        self.at = start;
        self.as_written = true;
        let read = self.steps_now(target.clone(), path);
        self.as_written = false;
        let read = read?;
        // Kept under the block's or the Name's id, some would be written
        // `#REF!` from now on. They wait for the name instead, as a look's
        // do, so the text stays.
        let Some(name) = self.lost(&target, &read) else {
            return Ok(read);
        };
        self.at = start;
        self.doc.note_unresolved(fold(&name));
        self.steps_now(Target::Unresolved(name), Vec::new())
    }

    /// The name of the block or Name a reference starts at, when the
    /// reference would be written `#REF!`.
    fn lost(&self, target: &Target, read: &Node) -> Option<Text> {
        let name = match target {
            Target::Block(id) => self.doc.block_name(*id)?,
            Target::Name(id) => &self.doc.named_item(*id)?.name,
            _ => return None,
        };
        let Node::Reference(reference) = read else { return None };
        let printer = Printer {
            doc: self.doc,
            functions: self.functions,
            origin: self.origin,
            own: self.own.map(Root::Block),
            spans: None,
            unnamed_broken: true,
        };
        (printer.reference(reference).ok()? == BROKEN).then(|| Text::from(name))
    }

    /// A reference that starts at a cell of the formula's own block.
    pub(crate) fn own_grid(&mut self, token: GridToken) -> Result<Node, EngineError> {
        match token {
            GridToken::Cell(cell) => self.steps(Target::Own, vec![RefStep::Cell(cell)]),
            area => self.steps_after_grid(Target::Own, Vec::new(), area),
        }
    }

    fn steps_now(&mut self, target: Target, mut path: Vec<RefStep>) -> Result<Node, EngineError> {
        loop {
            match self.peek() {
                Some('.') if self.peek_second().is_some_and(|c| is_letter(c) || c == '_') => {
                    self.at += 1;
                    let key = self.word().to_string();
                    if !is_plain(&key) {
                        return Err(EngineError::InvalidReference);
                    }
                    let seen = self.seen(&target, &path, None)?;
                    if !self.as_written
                        && !matches!(seen, Seen::Object | Seen::Missing(_) | Seen::Nothing | Seen::Unknown)
                    {
                        return Err(EngineError::InvalidReference);
                    }
                    path.push(RefStep::Key(self.doc.keys.intern(&key)));
                }
                Some('!') => {
                    self.at += 1;
                    self.data_first(&target, &mut path);
                    let seen = self.seen(&target, &path, None)?;
                    if !self.as_written
                        && !matches!(seen, Seen::Grid | Seen::Missing(_) | Seen::Nothing | Seen::Unknown)
                    {
                        return Err(EngineError::InvalidReference);
                    }
                    let token = self.grid_token(&target)?.ok_or(INVALID)?;
                    return self.steps_after_grid(target, path, token);
                }
                Some('[') => {
                    self.data_first(&target, &mut path);
                    if let Some(range) = self.brackets(&target, &mut path)? {
                        return self.finish(target, path, Some(range));
                    }
                }
                _ => return self.finish(target, path, None),
            }
        }
    }

    fn steps_after_grid(
        &mut self,
        target: Target,
        mut path: Vec<RefStep>,
        token: GridToken,
    ) -> Result<Node, EngineError> {
        match token {
            GridToken::Cell(cell) => {
                path.push(RefStep::Cell(cell));
                self.steps_now(target, path)
            }
            GridToken::Area(rows, columns) => self.finish(target, path, Some(RangePart::Cells { rows, columns })),
        }
    }

    /// A range ends the reference: no step may follow it.
    pub(crate) fn finish(
        &mut self,
        target: Target,
        path: Vec<RefStep>,
        range: Option<RangePart>,
    ) -> Result<Node, EngineError> {
        if range.is_some() && matches!(self.peek(), Some('.' | '[' | '!' | ':')) {
            return Err(INVALID);
        }
        Ok(Node::Reference(FormulaRef {
            target,
            path,
            range,
            deleted: false,
        }))
    }

    /// Before a bracket or a cell, a bare block stands for its `data` (R41).
    pub(crate) fn data_first(&mut self, target: &Target, path: &mut Vec<RefStep>) {
        if matches!(target, Target::Block(_) | Target::This) && path.is_empty() {
            path.push(RefStep::Key(self.doc.keys.intern(DATA)));
        }
    }

    /// `[...]` steps: typed by the value they land on, or kept as written after
    /// an unresolved name. Answers the range part when they end in
    /// one.
    pub(crate) fn brackets(
        &mut self,
        target: &Target,
        path: &mut Vec<RefStep>,
    ) -> Result<Option<RangePart>, EngineError> {
        // R153: `Tasks[@Start]`, the same row's cell.
        if self.peek_second() == Some('@') && !self.saved_column(target, path)? {
            let name = self.here_name(target, path)?;
            let seen = match target {
                Target::Unresolved(_) => Seen::Unknown,
                _ if self.as_written => Seen::Unknown,
                _ => self.seen(target, path, Some(&name))?,
            };
            path.push(match seen {
                Seen::Table(Some(field)) => RefStep::Here(field),
                Seen::Table(None) => return Err(EngineError::MissingField),
                Seen::Unknown => RefStep::HereName(Text::from(name.as_str())),
                Seen::Missing(error) => return Err(error),
                _ => return Err(EngineError::InvalidReference),
            });
            return Ok(None);
        }
        let first = self.bracket()?;
        // R143: a Table's first bracket is always a field, so `[2023]` there
        // names the field `2023`.
        let field = match &first {
            Inner::Field(name) | Inner::Position(_, name) | Inner::Pieces(_, name) => Some(name.as_str()),
        };
        let seen = match target {
            Target::Unresolved(_) => Seen::Unknown,
            _ => self.seen(target, path, field)?,
        };
        if self.as_written
            && let Inner::Position(position, _) = first
            && !matches!(seen, Seen::Table(_) | Seen::Missing(_) | Seen::Nothing | Seen::Unknown)
        {
            return self.position_as_written(position, path);
        }
        if self.as_written || matches!(seen, Seen::Unknown | Seen::Nothing) {
            path.push(match first {
                Inner::Field(name) => RefStep::FieldName(Text::from(name.as_str())),
                Inner::Position(position, _) => RefStep::Position(position),
                // Kept as written until a Table is there: only the
                // form that needs no quotes can be, since a kept name is
                // one text.
                Inner::Pieces(..) => return Err(EngineError::InvalidReference),
            });
            return Ok(None);
        }
        match seen {
            Seen::List => match first {
                Inner::Position(Bracket::One(item), _) => path.push(RefStep::Item(item)),
                Inner::Position(Bracket::Span(a, b), _) => return Ok(Some(RangePart::Items(a, b))),
                Inner::Field(_) | Inner::Pieces(..) => return Err(EngineError::InvalidReference),
            },
            Seen::Array => {
                let Inner::Position(row, _) = first else {
                    return Err(EngineError::InvalidReference);
                };
                let column = if self.peek() == Some('[') {
                    match self.bracket()? {
                        Inner::Position(column, _) => Some(column),
                        Inner::Field(_) | Inner::Pieces(..) => return Err(EngineError::InvalidReference),
                    }
                } else {
                    None
                };
                match (row, column) {
                    (Bracket::One(row), Some(Bracket::One(column))) => path.push(RefStep::Element(row, column)),
                    (Bracket::Span(a, b), None) => return Ok(Some(RangePart::Items(a, b))),
                    (row, Some(column)) => return Ok(Some(RangePart::Elements(row, column))),
                    (Bracket::One(_), None) => return Err(EngineError::InvalidReference),
                }
            }
            Seen::Table(field) => {
                // R235, R236: the whole text is one field when the Table
                // has it; otherwise it may be a range or a list of fields.
                let pieces = match (&first, field) {
                    (_, Some(field)) => vec![(field, field)],
                    (Inner::Pieces(tokens, _), None) => {
                        self.pieces(target, path, tokens)?.ok_or(EngineError::MissingField)?
                    }
                    (Inner::Field(text) | Inner::Position(_, text), None) => {
                        match self.pieces(target, path, &[Token::Plain(text.clone())])? {
                            Some(pieces) => pieces,
                            // R199: a rename can put a comma in an end of a
                            // range a file holds.
                            None if self.saved => {
                                vec![self.cut(target, path, text, false)?.ok_or(EngineError::MissingField)?]
                            }
                            None => return Err(EngineError::MissingField),
                        }
                    }
                };
                let one = match pieces[..] {
                    [(field, last)] if field == last => Some(field),
                    _ => None,
                };
                let rows = if self.peek() == Some('[') {
                    match (self.bracket()?, one) {
                        (Inner::Position(Bracket::One(row), _), Some(field)) => {
                            path.push(RefStep::Field(field, row));
                            return Ok(None);
                        }
                        (Inner::Position(Bracket::One(row), _), None) => Some((row, row)),
                        (Inner::Position(Bracket::Span(a, b), _), _) => Some((a, b)),
                        (Inner::Field(_) | Inner::Pieces(..), _) => return Err(EngineError::InvalidReference),
                    }
                } else {
                    None
                };
                return Ok(Some(match pieces[..] {
                    [(field, last)] if field == last => RangePart::Rows(field, rows),
                    [(field, last)] => RangePart::Fields(field, last, rows),
                    _ => RangePart::List(crate::shared::Shared::new(pieces), rows),
                }));
            }
            Seen::Missing(error) => return Err(error),
            Seen::Object | Seen::Grid | Seen::Other | Seen::Unknown | Seen::Nothing => {
                return Err(EngineError::InvalidReference);
            }
        }
        Ok(None)
    }

    /// R199: a position a file holds that doesn't fit the value there now:
    /// the item or items it was of the List or Array that was there. Kept
    /// so, its text stays as it is.
    fn position_as_written(
        &mut self,
        position: Bracket,
        path: &mut Vec<RefStep>,
    ) -> Result<Option<RangePart>, EngineError> {
        Ok(match position {
            Bracket::One(item) => {
                path.push(RefStep::Item(item));
                None
            }
            Bracket::Span(a, b) if self.peek() != Some('[') => Some(RangePart::Items(a, b)),
            rows => match self.bracket()? {
                Inner::Position(columns, _) => Some(RangePart::Elements(rows, columns)),
                Inner::Field(_) | Inner::Pieces(..) => return Err(EngineError::InvalidReference),
            },
        })
    }

    /// R235, R236: a bracket's text that isn't one field of the Table, as
    /// its pieces. Commas cut it into pieces, and each piece is a field or
    /// a range of fields. `None` when a piece is neither.
    fn pieces(
        &mut self,
        target: &Target,
        path: &[RefStep],
        tokens: &[Token],
    ) -> Result<Option<Vec<(FieldId, FieldId)>>, EngineError> {
        let mut pieces: Vec<Vec<Token>> = vec![Vec::new()];
        for token in tokens {
            match token {
                Token::Quoted(_) => pieces.last_mut().expect("one piece").push(token.clone()),
                Token::Plain(text) => {
                    for (at, part) in text.split(',').enumerate() {
                        if at > 0 {
                            pieces.push(Vec::new());
                        }
                        if !part.is_empty() {
                            pieces
                                .last_mut()
                                .expect("one piece")
                                .push(Token::Plain(part.to_string()));
                        }
                    }
                }
            }
        }
        // R143: a space at either end is part of a name. Only in a list
        // may a name also be found without the spaces around it, so that
        // `[Jan, Mar]` reads.
        let spaced = pieces.len() > 1;
        let mut found = Vec::with_capacity(pieces.len());
        for piece in &pieces {
            let ends = match &piece[..] {
                [Token::Plain(text)] => match self.field_typed(target, path, text, spaced)? {
                    Some(field) => Some((field, field)),
                    None => self.cut(target, path, text, spaced)?,
                },
                [Token::Quoted(name)] => self.exactly(target, path, name)?.map(|field| (field, field)),
                [Token::Quoted(first), Token::Plain(rest)] => match rest.strip_prefix(':') {
                    Some(last) => self.ends(target, path, Some(first), None, last, spaced)?,
                    None => None,
                },
                [Token::Plain(rest), Token::Quoted(last)] => match rest.strip_suffix(':') {
                    Some(first) => self.ends(target, path, None, Some(last), first, spaced)?,
                    None => None,
                },
                [Token::Quoted(first), Token::Plain(colon), Token::Quoted(last)] if colon == ":" => {
                    match (self.exactly(target, path, first)?, self.exactly(target, path, last)?) {
                        (Some(first), Some(last)) => Some((first, last)),
                        _ => None,
                    }
                }
                _ => None,
            };
            match ends {
                Some(ends) => found.push(ends),
                None => return Ok(None),
            }
        }
        Ok(Some(found))
    }

    /// A range piece with one end in quotes and the other as typed.
    fn ends(
        &mut self,
        target: &Target,
        path: &[RefStep],
        first: Option<&str>,
        last: Option<&str>,
        typed: &str,
        spaced: bool,
    ) -> Result<Option<(FieldId, FieldId)>, EngineError> {
        let Some(typed) = self.field_typed(target, path, typed, spaced)? else {
            return Ok(None);
        };
        Ok(match (first, last) {
            (Some(first), _) => self.exactly(target, path, first)?.map(|first| (first, typed)),
            (_, Some(last)) => self.exactly(target, path, last)?.map(|last| (typed, last)),
            _ => None,
        })
    }

    /// The Table's field of exactly this name.
    fn exactly(&mut self, target: &Target, path: &[RefStep], name: &str) -> Result<Option<FieldId>, EngineError> {
        Ok(match self.seen(target, path, Some(name))? {
            Seen::Table(field) => field,
            _ => None,
        })
    }

    /// The Table's field named as typed, or when `spaced`, as typed without
    /// the spaces around it.
    fn field_typed(
        &mut self,
        target: &Target,
        path: &[RefStep],
        text: &str,
        spaced: bool,
    ) -> Result<Option<FieldId>, EngineError> {
        if text.is_empty() {
            return Ok(None);
        }
        match self.exactly(target, path, text)? {
            Some(field) => Ok(Some(field)),
            None if spaced && text.trim() != text && !text.trim().is_empty() => self.exactly(target, path, text.trim()),
            None => Ok(None),
        }
    }

    /// R235: a piece cut at the first colon that leaves a field on both
    /// sides.
    fn cut(
        &mut self,
        target: &Target,
        path: &[RefStep],
        text: &str,
        spaced: bool,
    ) -> Result<Option<(FieldId, FieldId)>, EngineError> {
        for (at, _) in text.match_indices(':') {
            if let (Some(first), Some(last)) = (
                self.field_typed(target, path, &text[..at], spaced)?,
                self.field_typed(target, path, &text[at + 1..], spaced)?,
            ) {
                return Ok(Some((first, last)));
            }
        }
        Ok(None)
    }

    /// R153: `[@Start]` at the start of a reference, the field's cell on the
    /// formula's own row. Only a formula in a Table has one: elsewhere it
    /// answers `outside_table`, and a field the Table doesn't have
    /// `missing_field`. A rule's or a look's formula doesn't know its Table
    /// yet, so it keeps the field by name.
    pub(crate) fn here(&mut self) -> Result<Node, EngineError> {
        let step = match self.here_field()? {
            HereField::Id(field) => RefStep::Here(field),
            HereField::Name(name) => RefStep::HereName(name),
        };
        self.steps(Target::Own, vec![step])
    }

    /// The field a `[@Name]` names.
    fn here_field(&mut self) -> Result<HereField, EngineError> {
        let name = self.here_name(&Target::Own, &[])?;
        if self.any_block {
            return Ok(HereField::Name(Text::from(name.as_str())));
        }
        self.own()?;
        if self.outside_table {
            return Err(EngineError::OutsideTable);
        }
        match self.seen(&Target::Own, &[], Some(&name))? {
            Seen::Table(Some(field)) => Ok(HereField::Id(field)),
            // R199: a file's formula opens whatever is there now.
            _ if self.saved => Ok(HereField::Name(Text::from(name.as_str()))),
            Seen::Table(None) => Err(EngineError::MissingField),
            _ => Err(EngineError::OutsideTable),
        }
    }

    /// R241: the inside of `PREVIOUS(` and `NEXT(`, up to the closing
    /// bracket: one `[@Field]`, then how many rows, a whole number written
    /// there. It is a reference to one cell, not a call.
    pub(crate) fn neighbour(&mut self, up: bool) -> Result<Node, EngineError> {
        let wrong = EngineError::InvalidNeighbour;
        self.space();
        if !self.rest().starts_with("[@") {
            return Err(if self.rest().is_empty() { INVALID } else { wrong });
        }
        let field = self.here_field()?;
        self.space();
        let mut by = 1;
        if self.eat(',') {
            self.space();
            let digits = self.run(|c| c.is_ascii_digit());
            if digits.is_empty() || digits.bytes().all(|digit| digit == b'0') {
                return Err(wrong);
            }
            by = digits.parse().map_err(|_| EngineError::OutOfRange)?;
            self.space();
        }
        if !self.eat(')') {
            return Err(if self.rest().is_empty() { INVALID } else { wrong });
        }
        let away = if up { Away::Up(by) } else { Away::Down(by) };
        let step = match field {
            HereField::Id(field) => {
                self.doc.intern_opening(field);
                RefStep::Neighbour(field, away)
            }
            HereField::Name(name) => RefStep::NeighbourName(name, away),
        };
        Ok(Node::Reference(FormulaRef {
            target: Target::Own,
            path: vec![step],
            range: None,
            deleted: false,
        }))
    }

    /// R199: whether a file's `[@x]` is the whole field `@x`, which is
    /// written so (R144), and not the same row of a field `x`.
    fn saved_column(&mut self, target: &Target, path: &[RefStep]) -> Result<bool, EngineError> {
        let rest = self.rest();
        let whole = self.saved_field(target, path, |name| {
            name.starts_with('@') && rest.starts_with(&format!("[{}]", quote_field(name)))
        })?;
        Ok(match whole {
            Some(name) => !matches!(self.seen(target, path, Some(&name[1..]))?, Seen::Table(Some(_))),
            None => false,
        })
    }

    /// `[@Name]` or Excel's `[@[Name]]`: the name, as typed (R143). In a
    /// file it may hold a `]`, when a field was renamed to one (R199).
    fn here_name(&mut self, target: &Target, path: &[RefStep]) -> Result<String, EngineError> {
        let rest = self.rest();
        let written = |name: &str| format!("[@{}]", here_field(name));
        let marked = self.saved_field(target, path, |name| {
            name.contains(']') && rest.starts_with(&written(name))
        })?;
        if let Some(name) = marked {
            self.at += written(&name).len();
            return Ok(name);
        }
        self.expect('[')?;
        self.expect('@')?;
        let inner = self.peek() == Some('[');
        if inner {
            self.at += 1;
        }
        let rest = self.rest();
        let end = rest.find(']').ok_or(INVALID)?;
        let name = rest[..end].to_string();
        self.at += end;
        self.expect(']')?;
        if inner {
            self.expect(']')?;
        }
        if name.is_empty() {
            return Err(INVALID);
        }
        Ok(name)
    }

    /// R235, R236: the inside of a `[...]` that holds a name in quotes, up
    /// to its `]`: the quoted names and the text between them. A quote
    /// opens a name only at the start or right after a colon or a comma.
    /// `None`, and nothing read, when no name is in quotes or the text
    /// doesn't read this way.
    fn tokens(&mut self) -> Option<Vec<Token>> {
        let start = self.at;
        let mut tokens = Vec::new();
        let mut quoted = false;
        let done = loop {
            if self.peek() == Some('\'') {
                let Ok(name) = self.quoted() else { break false };
                tokens.push(Token::Quoted(name));
                quoted = true;
                match self.peek() {
                    Some(']') => break true,
                    Some(':' | ',') => {}
                    _ => break false,
                }
            }
            let rest = self.rest();
            let mut end = None;
            let mut before = None;
            for (at, c) in rest.char_indices() {
                if c == ']' || (c == '\'' && matches!(before, Some(':' | ','))) {
                    end = Some((at, c == ']'));
                    break;
                }
                before = Some(c);
            }
            let Some((end, closed)) = end else { break false };
            if end > 0 {
                tokens.push(Token::Plain(rest[..end].to_string()));
            }
            self.at += end;
            if closed {
                break true;
            }
        };
        if done && quoted {
            Some(tokens)
        } else {
            self.at = start;
            None
        }
    }

    /// One `[...]`: `n` or `a:b`, counting from 1 (R44), or else a field
    /// name: everything up to the first `]`, as typed (R143). A name in
    /// quotes reads too, and is the only way to write one holding `]` or
    /// starting with `'`.
    pub(crate) fn bracket(&mut self) -> Result<Inner, EngineError> {
        self.expect('[')?;
        let start = self.at;
        let inner = if let Some(tokens) = self.tokens() {
            match &tokens[..] {
                [Token::Quoted(name)] => Inner::Field(name.clone()),
                _ => Inner::Pieces(tokens, self.text[start..self.at].to_string()),
            }
        } else if self.peek() == Some('\'') {
            return Err(INVALID);
        } else {
            let rest = self.rest();
            let end = rest.find(']').ok_or(INVALID)?;
            let text = rest[..end].to_string();
            self.at += end;
            // Digits with a leading zero (`007`) are never a position, so
            // they name a field.
            let digits =
                |t: &str| !t.is_empty() && t.bytes().all(|b| b.is_ascii_digit()) && (t == "0" || !t.starts_with('0'));
            match text.split_once(':') {
                Some((a, b)) if digits(a) && digits(b) => {
                    let (a, b) = (position_from_one(a)?, position_from_one(b)?);
                    Inner::Position(Bracket::Span(a.min(b), a.max(b)), text)
                }
                _ if digits(&text) => Inner::Position(Bracket::One(position_from_one(&text)?), text),
                _ if text.is_empty() => return Err(INVALID),
                _ => Inner::Field(text),
            }
        };
        self.expect(']')?;
        Ok(inner)
    }

    /// A cell (`$B$3`), whole columns (`B:C`), whole rows (`3:5`) or an area
    /// (`B3:C5`), at the cursor. Answers `None`, moving nothing, when the text
    /// there isn't one. `target` is the reference's start, which a second
    /// `Name!` after `:` must name again.
    pub(crate) fn grid_token(&mut self, target: &Target) -> Result<Option<GridToken>, EngineError> {
        let start = self.at;
        let Some(first) = self.grid_part() else {
            self.at = start;
            return Ok(None);
        };
        if self.peek() != Some(':') {
            return match first {
                Part::Cell(column, row) => Ok(Some(GridToken::Cell(self.cell(column, row)?))),
                _ => {
                    self.at = start;
                    Ok(None)
                }
            };
        }
        self.at += 1;
        let before_end = self.at;
        if !matches!(target, Target::Own) {
            self.same_start(target)?;
        }
        let second = self.grid_part();
        let token = match (first, second) {
            (Part::Cell(column, row), None) => {
                self.at = before_end - 1;
                return Ok(Some(GridToken::Cell(self.cell(column, row)?)));
            }
            (Part::Cell(c1, r1), Some(Part::Cell(c2, r2))) => {
                let rows = self.extent(r1, r2, Along::Rows)?;
                let columns = self.extent(c1, c2, Along::Columns)?;
                GridToken::Area(rows, columns)
            }
            (Part::Columns(c1), Some(Part::Columns(c2))) => {
                GridToken::Area(Extent::Whole, self.extent(c1, c2, Along::Columns)?)
            }
            (Part::Rows(r1), Some(Part::Rows(r2))) => GridToken::Area(self.extent(r1, r2, Along::Rows)?, Extent::Whole),
            (Part::Columns(_) | Part::Rows(_), _) if self.at == before_end => {
                // `B:` or `3:` followed by something else isn't a grid token.
                self.at = start;
                return Ok(None);
            }
            _ => return Err(INVALID),
        };
        Ok(Some(token))
    }

    /// After `:`, an optional `Name!` naming the same start again.
    pub(crate) fn same_start(&mut self, target: &Target) -> Result<(), EngineError> {
        let start = self.at;
        let name = match self.peek() {
            Some('\'') => self.quoted()?,
            Some(c) if is_letter(c) || c.is_ascii_digit() => self.word().to_string(),
            _ => return Ok(()),
        };
        if !self.eat('!') {
            self.at = start;
            return Ok(());
        }
        let same = match (target, self.doc.namespace.owner(&name)) {
            (Target::Block(id), Some(Owner::Block(other))) => *id == other,
            (Target::Name(id), Some(Owner::Name(other))) => *id == other,
            (Target::Unresolved(text), None) => fold(text) == fold(&name),
            (Target::This, _) => is_this(&name),
            _ => false,
        };
        if same { Ok(()) } else { Err(INVALID) }
    }

    /// One end of a grid token: a cell, a column or a row, each with optional
    /// `$`. Cell references are uppercase only (R13).
    pub(crate) fn grid_part(&mut self) -> Option<Part> {
        let start = self.at;
        let column_dollar = self.eat('$');
        let letters = self.run(|c| c.is_ascii_uppercase());
        let row_dollar = self.eat('$');
        let digits = self.run(|c| c.is_ascii_digit());
        let next = self.peek();
        let ends = !next.is_some_and(|c| is_letter(c) || c.is_ascii_digit() || c == '_' || c == '(' || c == '$');
        let part = match (letters.is_empty(), digits.is_empty()) {
            // `A0` and `A01` have a cell's shape; `coord` refuses them (gate 5).
            (false, false) if ends => Some(Part::Cell(
                (column_dollar, letters.clone()),
                (row_dollar, digits.clone()),
            )),
            (false, true) if !row_dollar && ends => Some(Part::Columns((column_dollar, letters.clone()))),
            (true, false) if !row_dollar && ends && !digits.starts_with('0') => {
                Some(Part::Rows((column_dollar, digits.clone())))
            }
            _ => None,
        };
        // A lone column or row is only a grid part next to `:`.
        let lone = matches!(part, Some(Part::Columns(_) | Part::Rows(_)));
        let after_colon = self.text[..start].ends_with(':');
        if part.is_none() || (lone && next != Some(':') && !after_colon) {
            self.at = start;
            return None;
        }
        part
    }

    pub(crate) fn run(&mut self, take: impl Fn(char) -> bool) -> String {
        let rest = self.rest();
        let end = rest.find(|c: char| !take(c)).unwrap_or(rest.len());
        self.at += end;
        rest[..end].to_string()
    }

    pub(crate) fn cell(&self, column: (bool, String), row: (bool, String)) -> Result<CellRef, EngineError> {
        Ok(CellRef {
            row: self.coord(row, Along::Rows)?,
            column: self.coord(column, Along::Columns)?,
        })
    }

    /// One part: `$` makes it absolute; otherwise it is an offset from the
    /// formula's slot (R55). A part past the grid's limits answers
    /// `out_of_range` (R41).
    pub(crate) fn coord(&self, (absolute, text): (bool, String), axis: Along) -> Result<Coord, EngineError> {
        // Rows start at 1, written without leading zeros: `A0` and `A01`
        // answer `invalid_reference` (gate 5).
        if matches!(axis, Along::Rows) && text.starts_with('0') {
            return Err(EngineError::InvalidReference);
        }
        let (position, limit, origin) = match axis {
            Along::Rows => (position_from_one(&text)?, GRID_ROWS, self.origin.0),
            Along::Columns => (column_position(&text).ok_or(INVALID)?, GRID_COLUMNS, self.origin.1),
        };
        if position >= limit {
            return Err(EngineError::OutOfRange);
        }
        Ok(if absolute {
            Coord::Absolute(position)
        } else {
            Coord::Relative(i64::from(position) - i64::from(origin))
        })
    }

    /// Two ends on one axis, first one first, as Excel orders a range.
    pub(crate) fn extent(&self, a: (bool, String), b: (bool, String), axis: Along) -> Result<Extent, EngineError> {
        let (a, b) = (self.coord(a, axis)?, self.coord(b, axis)?);
        let origin = match axis {
            Along::Rows => self.origin.0,
            Along::Columns => self.origin.1,
        };
        let at = |coord: Coord| match coord {
            Coord::Absolute(position) => i64::from(position),
            Coord::Relative(offset) => i64::from(origin) + offset,
        };
        Ok(if at(a) <= at(b) {
            Extent::Lines(a, b)
        } else {
            Extent::Lines(b, a)
        })
    }

    /// What the reference reaches so far (R41). `field` asks a Table for a
    /// field's id.
    pub(crate) fn seen(&mut self, target: &Target, path: &[RefStep], field: Option<&str>) -> Result<Seen, EngineError> {
        Ok(match self.so_far(target, path)? {
            Ok(address) => self.seen_at(&address, field),
            Err(seen) => seen,
        })
    }

    /// The address of what the reference reaches so far, or why it has none.
    fn so_far(&mut self, target: &Target, path: &[RefStep]) -> Result<Result<Address, Seen>, EngineError> {
        let mut address = match target {
            Target::Block(id) => Address::block(*id),
            Target::Name(id) => Address::name(*id),
            // Checked against whichever cell: its block isn't known.
            Target::Own | Target::This if self.any_block => return Ok(Err(Seen::Unknown)),
            Target::This => Address::block(self.own()?),
            Target::Own => {
                let data = self.doc.keys.intern(DATA);
                Address::block(self.own()?).then(Step::Key(data))
            }
            Target::Unresolved(_) => return Ok(Err(Seen::Unknown)),
        };
        for step in path {
            address.path.push(match *step {
                RefStep::Key(id) => Step::Key(id),
                RefStep::Item(item) => Step::Item(item),
                RefStep::Element(row, column) => Step::Element(row, column),
                RefStep::Field(field, row) => Step::Field(field, row),
                RefStep::Cell(cell) => {
                    let row = cell.row.resolve(self.origin.0, GRID_ROWS);
                    let column = cell.column.resolve(self.origin.1, GRID_COLUMNS);
                    match (row, column) {
                        (Some(row), Some(column)) => Step::Cell(row, column),
                        _ => return Ok(Err(Seen::Missing(EngineError::OutOfRange))),
                    }
                }
                RefStep::Position(_)
                | RefStep::FieldName(_)
                | RefStep::Here(_)
                | RefStep::HereName(_)
                | RefStep::Neighbour(..)
                | RefStep::NeighbourName(..) => {
                    return Ok(Err(Seen::Unknown));
                }
            });
        }
        Ok(Ok(address))
    }

    fn seen_at(&self, address: &Address, field: Option<&str>) -> Seen {
        match self.doc.reach(address) {
            Ok(Reached::Block(_)) => Seen::Object,
            // A blank cell holds nothing yet (R50).
            Ok(Reached::Blank) => Seen::Nothing,
            Ok(Reached::Slot(slot)) => match slot.value() {
                Some(Value::Object(_)) => Seen::Object,
                Some(Value::List(_)) => Seen::List,
                Some(Value::Array(_)) => Seen::Array,
                Some(Value::Table(table)) => Seen::Table(field.and_then(|name| table.field_id(name))),
                Some(Value::Grid(_)) => Seen::Grid,
                Some(_) => Seen::Other,
                // Stepping into a formula's result is open.
                None => Seen::Missing(EngineError::Unspecified(Question::IntoFormulaResult)),
            },
            Err(EngineError::MissingProperty) => Seen::Nothing,
            Err(error) => Seen::Missing(error),
        }
    }

    /// R199: the field of the Table a file's reference reaches whose name
    /// `reads` finds next in the text; the longest, when there are more. A
    /// rename can give a field a name that can't be typed there.
    fn saved_field(
        &mut self,
        target: &Target,
        path: &[RefStep],
        reads: impl Fn(&str) -> bool,
    ) -> Result<Option<String>, EngineError> {
        if !self.saved {
            return Ok(None);
        }
        let Ok(address) = self.so_far(target, path)? else {
            return Ok(None);
        };
        let Ok(Reached::Slot(slot)) = self.doc.reach(&address) else {
            return Ok(None);
        };
        let Some(Value::Table(table)) = slot.value() else {
            return Ok(None);
        };
        let names = table.fields().iter().map(|field| &*field.name);
        Ok(names
            .filter(|name| reads(name))
            .max_by_key(|name| name.len())
            .map(str::to_string))
    }
}

/// The field of a `[@Field]`: its id, or its name in a rule or a look, whose
/// Table isn't known yet (R153).
enum HereField {
    Id(FieldId),
    Name(Text),
}

/// The inside of one `[...]`.
pub(crate) enum Inner {
    Field(String),
    /// R235, R236: a range or a list of fields with a name written in
    /// quotes: the names and the text between them, and the whole text as
    /// typed, which is one field when the Table has it (R143).
    Pieces(Vec<Token>, String),
    /// A position, and its text as typed, which names a field on a Table.
    Position(Bracket, String),
}

/// A part of a bracket's text that holds a quoted name (R235, R236).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Token {
    /// A name written in quotes: exactly that field.
    Quoted(String),
    /// Text as typed: names, with the colons and commas between them.
    Plain(String),
}

/// One end of a grid token, as written: `$` or not, then letters or digits.
pub(crate) enum Part {
    Cell((bool, String), (bool, String)),
    Columns((bool, String)),
    Rows((bool, String)),
}

#[derive(Clone, Copy)]
pub(crate) enum Along {
    Rows,
    Columns,
}

/// A position written from 1 (R44): ASCII digits with no leading zero. `0`, or
/// a number too large to be any position, answers `out_of_range` (R41).
pub(crate) fn position_from_one(text: &str) -> Result<u32, EngineError> {
    if text.is_empty() || !text.bytes().all(|b| b.is_ascii_digit()) || (text.starts_with('0') && text != "0") {
        return Err(EngineError::InvalidReference);
    }
    match text.parse::<u64>() {
        Ok(n) if n >= 1 && n <= u64::from(u32::MAX) => Ok((n - 1) as u32),
        _ => Err(EngineError::OutOfRange),
    }
}
