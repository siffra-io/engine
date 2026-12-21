//! R225 to R227: named styles. A workbook table of name and look; a look in
//! the dictionary may be based on one (R226). The engine never merges the
//! two: the app draws the named style's look, then the cell's own parts.

use crate::document::Document;
use crate::error::EngineError;
use crate::names::check_name;
use crate::shared::Text;
use crate::slot::StyleId;
use crate::styles::NamedStyleId;

/// One named style (R225).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NamedStyle {
    pub name: Text,
    /// Its look, in the style dictionary (R60). Never based on a named
    /// style itself.
    pub look: StyleId,
    /// R226: removed. Its look stays for the looks based on it, and its
    /// name is free again.
    pub removed: bool,
}

impl Document {
    /// Every named style in id order, removed ones too (R225).
    pub fn named_styles(&self) -> impl Iterator<Item = (NamedStyleId, &NamedStyle)> {
        self.named_styles.iter().map(|(&id, style)| (id, style))
    }

    /// A named style by its id.
    pub fn named_style(&self, id: NamedStyleId) -> Option<&NamedStyle> {
        self.named_styles.get(&id)
    }

    /// R225: a name no other live style has, and a look of the dictionary
    /// that has no base of its own.
    fn check_named_style(&self, name: &str, look: StyleId, own: Option<NamedStyleId>) -> Result<(), EngineError> {
        check_name(name)?;
        let taken = self
            .named_styles
            .iter()
            .any(|(&id, style)| Some(id) != own && !style.removed && crate::case::same(&style.name, name));
        if taken {
            return Err(EngineError::NameTaken);
        }
        let look = self.styles.look(look).ok_or(EngineError::MissingStyle)?;
        if look.based_on.is_some() {
            return Err(EngineError::InvalidShape);
        }
        Ok(())
    }

    /// R225: adds a named style and answers its id. Ids start at 1 and are
    /// never reused.
    pub(crate) fn add_named_style(&mut self, name: &str, look: StyleId) -> Result<NamedStyleId, EngineError> {
        self.check_named_style(name, look, None)?;
        self.next_named_style += 1;
        let id = NamedStyleId(self.next_named_style);
        self.named_styles.insert(
            id,
            NamedStyle {
                name: Text::from(name),
                look,
                removed: false,
            },
        );
        Ok(id)
    }

    /// R225: a live named style's name and look, both given.
    pub(crate) fn set_named_style(&mut self, id: NamedStyleId, name: &str, look: StyleId) -> Result<(), EngineError> {
        self.live_named_style(id)?;
        self.check_named_style(name, look, Some(id))?;
        let style = self.named_styles.get_mut(&id).ok_or(EngineError::MissingNamedStyle)?;
        style.name = Text::from(name);
        style.look = look;
        Ok(())
    }

    /// R226: marks a live named style removed. Its look and the looks based
    /// on it stay as they are.
    pub(crate) fn remove_named_style(&mut self, id: NamedStyleId) -> Result<(), EngineError> {
        self.live_named_style(id)?;
        let style = self.named_styles.get_mut(&id).ok_or(EngineError::MissingNamedStyle)?;
        style.removed = true;
        Ok(())
    }

    fn live_named_style(&self, id: NamedStyleId) -> Result<(), EngineError> {
        match self.named_styles.get(&id) {
            Some(style) if !style.removed => Ok(()),
            _ => Err(EngineError::MissingNamedStyle),
        }
    }

    /// R227: a named style a file holds, under its own id, before the looks
    /// are built; `check_named_styles` checks them after.
    pub(crate) fn put_named_style(&mut self, id: NamedStyleId, style: NamedStyle) -> Result<(), EngineError> {
        if id.0 == 0 || id.0 > self.next_named_style || self.named_styles.contains_key(&id) {
            return Err(EngineError::InvalidShape);
        }
        self.named_styles.insert(id, style);
        Ok(())
    }

    /// R227: every named style a file brought is as R225 has it.
    pub(crate) fn check_named_styles(&self) -> Result<(), EngineError> {
        self.named_styles.iter().try_for_each(|(&id, style)| {
            if style.removed {
                let look = self.styles.look(style.look).ok_or(EngineError::MissingStyle)?;
                return if look.based_on.is_some() {
                    Err(EngineError::InvalidShape)
                } else {
                    check_name(&style.name)
                };
            }
            self.check_named_style(&style.name, style.look, Some(id))
        })
    }

    /// True when a look is based on this named style (R104).
    pub(crate) fn named_style_in_use(&self, id: NamedStyleId) -> bool {
        self.styles.based_on(id).iter().any(|&based| based)
    }

    /// R227: how many slots, and how many rows, columns and fields, have a
    /// look based on this named style. Walks the document when asked.
    pub fn named_style_uses(&self, id: NamedStyleId) -> Result<(u64, u64), EngineError> {
        if !self.named_styles.contains_key(&id) {
            return Err(EngineError::MissingNamedStyle);
        }
        let based = self.styles.based_on(id);
        if !based.iter().any(|&based| based) {
            return Ok((0, 0));
        }
        Ok(self.count_styles(&|style: StyleId| {
            style
                .0
                .checked_sub(1)
                .is_some_and(|index| based.get(index as usize).copied().unwrap_or(false))
        }))
    }
}
