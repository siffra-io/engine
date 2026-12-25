//! R60, R61: the shared style dictionary and number format codes.

pub(crate) mod cascade;
pub(crate) mod check;
pub(crate) mod rule_shift;
pub(crate) mod validations;

use std::collections::HashMap;

use crate::content::Dictionary;
use crate::error::EngineError;
use crate::object::Object;
use crate::shared::Text;
use crate::slot::StyleId;

/// The parts a look is made of (R60). The number format is a part too, kept as
/// text (R61); every other part is an Object of properties.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PartKind {
    Font,
    Fill,
    Border,
    Alignment,
    Protection,
}

impl PartKind {
    pub const ALL: [PartKind; 5] = [
        PartKind::Font,
        PartKind::Fill,
        PartKind::Border,
        PartKind::Alignment,
        PartKind::Protection,
    ];

    const fn index(self) -> usize {
        self as usize
    }
}

/// One part of one kind, kept once (R60). Ids start at 1 within their kind.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct PartId(pub u32);

/// One number format, kept once by its exact text (R61). Ids start at 1.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct FormatId(pub u32);

/// A named style's stable id (R225). Ids start at 1 and are never reused.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct NamedStyleId(pub u32);

/// A look: the set of its part ids (R60). A style id points at one.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Look {
    pub font: Option<PartId>,
    pub fill: Option<PartId>,
    pub border: Option<PartId>,
    pub alignment: Option<PartId>,
    pub protection: Option<PartId>,
    pub number_format: Option<FormatId>,
    /// R226: the named style this look is based on. The engine never
    /// merges the two.
    pub based_on: Option<NamedStyleId>,
}

/// The parts of a look to add, by content (R60). The engine doesn't interpret
/// them: each Object is stored as it is.
#[derive(Clone, Debug, Default)]
pub struct LookParts {
    pub font: Option<Object>,
    pub fill: Option<Object>,
    pub border: Option<Object>,
    pub alignment: Option<Object>,
    pub protection: Option<Object>,
    pub number_format: Option<String>,
    /// R226: the named style the look is based on.
    pub based_on: Option<NamedStyleId>,
}

impl LookParts {
    /// True when the look has no parts at all (R60).
    pub fn is_empty(&self) -> bool {
        self.objects().iter().all(|(_, part)| part.is_none()) && self.number_format.is_none() && self.based_on.is_none()
    }

    /// The Object parts, by kind.
    pub(crate) fn objects(&self) -> [(PartKind, Option<&Object>); 5] {
        [
            (PartKind::Font, self.font.as_ref()),
            (PartKind::Fill, self.fill.as_ref()),
            (PartKind::Border, self.border.as_ref()),
            (PartKind::Alignment, self.alignment.as_ref()),
            (PartKind::Protection, self.protection.as_ref()),
        ]
    }
}

/// The shared style dictionary (R60). Each look is stored once, and each part
/// once. Style ids start at 1 and are never reused; looks nothing points at
/// are kept for now (open question 27).
#[derive(Clone, Debug, Default)]
pub struct Styles {
    parts: [Dictionary; 5],
    formats: Vec<Text>,
    format_ids: HashMap<String, FormatId>,
    /// `None` where an undo withdrew an added look (step 8). Its id stays
    /// taken.
    looks: Vec<Option<Look>>,
    look_ids: HashMap<Look, StyleId>,
}

impl Styles {
    /// The look a style id points at.
    pub fn look(&self, id: StyleId) -> Option<&Look> {
        let index = id.0.checked_sub(1)?;
        self.looks.get(index as usize)?.as_ref()
    }

    /// True when the dictionary has this style id.
    pub fn contains(&self, id: StyleId) -> bool {
        self.look(id).is_some()
    }

    /// One part, as it was first stored.
    pub fn part(&self, kind: PartKind, id: PartId) -> Option<&Object> {
        self.parts[kind.index()].get(id.0)
    }

    /// One number format's text (R61).
    pub fn format(&self, id: FormatId) -> Option<&str> {
        let index = id.0.checked_sub(1)?;
        self.formats.get(index as usize).map(|code| &**code)
    }

    /// R226: for each style id from 1, whether its look is based on this
    /// named style.
    pub(crate) fn based_on(&self, named: NamedStyleId) -> Vec<bool> {
        self.looks
            .iter()
            .map(|look| look.is_some_and(|look| look.based_on == Some(named)))
            .collect()
    }

    /// How many looks are stored.
    pub fn len(&self) -> usize {
        self.looks.iter().filter(|look| look.is_some()).count()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// How many style ids were ever given, withdrawn ones included.
    pub(crate) fn seats(&self) -> usize {
        self.looks.len()
    }

    /// How many ids each table ever gave: the five part kinds, the number
    /// formats and the looks.
    pub(crate) fn marks(&self) -> [usize; 7] {
        let mut marks = [0; 7];
        for (mark, part) in marks.iter_mut().zip(&self.parts) {
            *mark = part.seats();
        }
        marks[5] = self.formats.len();
        marks[6] = self.looks.len();
        marks
    }

    /// Forgets everything stored after `marks`, for a refused transaction
    /// (R100): the dictionary is as it was.
    pub(crate) fn truncate(&mut self, marks: [usize; 7]) {
        for (part, &mark) in self.parts.iter_mut().zip(&marks) {
            part.truncate(mark);
        }
        self.formats.truncate(marks[5]);
        self.format_ids.retain(|_, id| (id.0 as usize) <= marks[5]);
        self.looks.truncate(marks[6]);
        self.look_ids.retain(|_, id| (id.0 as usize) <= marks[6]);
    }

    /// Takes an added look out again, for an undo (step 8). Its id is never
    /// given to another look (R11). Its parts stay stored.
    pub(crate) fn withdraw(&mut self, id: StyleId) {
        let Some(index) = id.0.checked_sub(1).map(|index| index as usize) else {
            return;
        };
        if let Some(Some(look)) = self.looks.get(index) {
            if self.look_ids.get(look) == Some(&id) {
                self.look_ids.remove(look);
            }
            self.looks[index] = None;
        }
    }

    /// Puts a withdrawn look back under its id, for a redo (step 8).
    pub(crate) fn restore(&mut self, id: StyleId, look: Look) {
        let Some(index) = id.0.checked_sub(1).map(|index| index as usize) else {
            return;
        };
        if index < self.looks.len() {
            self.look_ids.entry(look).or_insert(id);
            self.looks[index] = Some(look);
        }
    }

    /// Takes the next style id with no look under it, for an id a saved
    /// file left out (R199): it is never given to a look.
    pub(crate) fn skip_seat(&mut self) {
        self.looks.push(None);
    }

    /// New content under a part's id, so every look holding the part keeps
    /// it: a saved file's look takes its ids with its formulas still text,
    /// and they are compiled once the blocks they read are in (R199).
    pub(crate) fn replace_part(&mut self, kind: PartKind, id: PartId, object: Object) {
        self.parts[kind.index()].replace(id.0, object);
    }

    /// How many parts of one kind are stored.
    pub fn part_count(&self, kind: PartKind) -> usize {
        self.parts[kind.index()].len()
    }

    /// How many number formats are stored.
    pub fn format_count(&self) -> usize {
        self.formats.len()
    }

    /// Stores the look's parts and the look, each once, and answers the look's
    /// style id. The document checks the parts first (`Document::add_style`).
    pub(crate) fn add(&mut self, parts: LookParts) -> StyleId {
        let look = self.store(parts);
        match self.look_ids.get(&look) {
            Some(&id) => id,
            None => self.seat(look),
        }
    }

    /// Stores a file's look under the next style id, also when an earlier
    /// one is the same (R199). Two looks can be told apart and still be
    /// written alike: `#REF!` stands for every block that was deleted.
    pub(crate) fn add_saved(&mut self, parts: LookParts) -> StyleId {
        let look = self.store(parts);
        self.seat(look)
    }

    fn seat(&mut self, look: Look) -> StyleId {
        self.looks.push(Some(look));
        let id = StyleId(self.looks.len() as u32);
        self.look_ids.entry(look).or_insert(id);
        id
    }

    /// Stores the look's parts, each once.
    fn store(&mut self, parts: LookParts) -> Look {
        let LookParts {
            font,
            fill,
            border,
            alignment,
            protection,
            number_format,
            based_on,
        } = parts;
        let mut part =
            |kind: PartKind, object: Option<Object>| object.map(|object| PartId(self.parts[kind.index()].add(object)));
        Look {
            font: part(PartKind::Font, font),
            fill: part(PartKind::Fill, fill),
            border: part(PartKind::Border, border),
            alignment: part(PartKind::Alignment, alignment),
            protection: part(PartKind::Protection, protection),
            number_format: number_format.map(|code| self.add_format(code)),
            based_on,
        }
    }

    fn add_format(&mut self, code: String) -> FormatId {
        if let Some(&id) = self.format_ids.get(&code) {
            return id;
        }
        self.formats.push(Text::from(code.as_str()));
        let id = FormatId(self.formats.len() as u32);
        self.format_ids.insert(code, id);
        id
    }
}

/// R61: a number format's sections, split on `;` outside double quotes,
/// `[...]`, and the character after `\`, `_` or `*`. The engine checks only the
/// shape: no more than four sections, every quote and bracket closed, no
/// bracket inside a bracket, and no `\`, `_` or `*` at the end. Anything else answers `invalid_format`. Inside quotes,
/// `[`, `]` and `\` are text; inside brackets, `"` and `\` are text. The engine
/// never formats a value.
pub(crate) fn format_sections(code: &str) -> Result<Vec<&str>, EngineError> {
    #[derive(PartialEq)]
    enum In {
        Code,
        Quote,
        Bracket,
    }
    let mut state = In::Code;
    let mut sections = Vec::new();
    let mut start = 0;
    let mut chars = code.char_indices();
    while let Some((at, c)) = chars.next() {
        match (&state, c) {
            // `\\`, `_` and `*` take the next character, so `_;` doesn't split
            // a section (R61).
            (In::Code, '\\' | '_' | '*') => {
                chars.next().ok_or(EngineError::InvalidFormat)?;
            }
            (In::Code, '"') => state = In::Quote,
            (In::Code, '[') => state = In::Bracket,
            (In::Code, ']') | (In::Bracket, '[') => return Err(EngineError::InvalidFormat),
            (In::Code, ';') => {
                sections.push(&code[start..at]);
                start = at + 1;
            }
            (In::Quote, '"') | (In::Bracket, ']') => state = In::Code,
            _ => {}
        }
    }
    if state != In::Code {
        return Err(EngineError::InvalidFormat);
    }
    sections.push(&code[start..]);
    if sections.len() > 4 {
        return Err(EngineError::InvalidFormat);
    }
    Ok(sections)
}
