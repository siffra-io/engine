//! A workbook for the scaling runner: blocks of Grid cells, each a value or
//! formula text. Read from `tools/xlsx-blocks` output (`.blocks` files) or
//! made by `sheets`, then grown or cut to a formula count.

/// What a cell holds.
#[derive(Clone, Debug)]
pub(crate) enum CellContent {
    Number(f64),
    Boolean(bool),
    Text(String),
    Error(String),
    /// Formula text, starting with `=`.
    Formula(String),
}

impl CellContent {
    pub(crate) fn is_formula(&self) -> bool {
        matches!(self, CellContent::Formula(_))
    }
}

#[derive(Clone, Debug)]
pub(crate) struct BookBlock {
    pub(crate) name: String,
    /// The rows and columns the source region covers.
    pub(crate) rows: u32,
    pub(crate) columns: u32,
    /// (row, column, content), rows first.
    pub(crate) cells: Vec<(u32, u32, CellContent)>,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct Book {
    pub(crate) blocks: Vec<BookBlock>,
}

fn unescape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        if c == '\\' {
            match chars.next() {
                Some('n') => out.push('\n'),
                Some('t') => out.push('\t'),
                Some(other) => out.push(other),
                None => {}
            }
        } else {
            out.push(c);
        }
    }
    out
}

impl Book {
    /// Reads a `.blocks` file (see `tools/xlsx-blocks`).
    pub(crate) fn parse(text: &str) -> Result<Book, String> {
        let mut book = Book::default();
        for (number, line) in text.lines().enumerate() {
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            if let Some(rest) = line.strip_prefix("block ") {
                let mut parts = rest.split('\t');
                let name = parts.next().unwrap_or_default().to_string();
                let rows = parts.next().and_then(|s| s.parse().ok()).unwrap_or(1);
                let columns = parts.next().and_then(|s| s.parse().ok()).unwrap_or(1);
                book.blocks.push(BookBlock {
                    name,
                    rows,
                    columns,
                    cells: Vec::new(),
                });
                continue;
            }
            let bad = || format!("line {}: {line}", number + 1);
            let mut parts = line.splitn(4, '\t');
            let row: u32 = parts.next().and_then(|s| s.parse().ok()).ok_or_else(bad)?;
            let column: u32 = parts.next().and_then(|s| s.parse().ok()).ok_or_else(bad)?;
            let kind = parts.next().ok_or_else(bad)?;
            let body = parts.next().unwrap_or_default();
            let content = match kind {
                "n" => CellContent::Number(body.parse().map_err(|_| bad())?),
                "b" => CellContent::Boolean(body == "1"),
                "t" => CellContent::Text(unescape(body)),
                "e" => CellContent::Error(body.to_string()),
                "f" => CellContent::Formula(body.to_string()),
                _ => return Err(bad()),
            };
            book.blocks
                .last_mut()
                .ok_or_else(bad)?
                .cells
                .push((row, column, content));
        }
        Ok(book)
    }

    pub(crate) fn formulas(&self) -> usize {
        self.blocks
            .iter()
            .map(|b| b.cells.iter().filter(|c| c.2.is_formula()).count())
            .sum()
    }

    /// The book with `count` formulas. A book with more is cut: its formulas
    /// are kept in block order, rows first, and the rest left out (values
    /// stay). A book with fewer is grown by stacking: each block's cells are
    /// copied below themselves, one region height further down each time, so
    /// relative references move with the copy and `$` ones keep pointing at
    /// the first, as a sheet grown by copying down would.
    pub(crate) fn sized(&self, count: usize) -> Book {
        let total = self.formulas();
        if total == 0 {
            return self.clone();
        }
        let copies = count.div_ceil(total).max(1);
        let mut left = count;
        let mut book = Book::default();
        for block in &self.blocks {
            book.blocks.push(BookBlock {
                name: block.name.clone(),
                rows: block.rows * copies as u32,
                columns: block.columns,
                cells: Vec::new(),
            });
        }
        'copies: for copy in 0..copies {
            for (index, block) in self.blocks.iter().enumerate() {
                let down = block.rows * copy as u32;
                for (row, column, content) in &block.cells {
                    if content.is_formula() {
                        if left == 0 {
                            if copy > 0 {
                                break 'copies;
                            }
                            continue;
                        }
                        left -= 1;
                    }
                    book.blocks[index].cells.push((row + down, *column, content.clone()));
                }
            }
        }
        book
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_writes_and_sizes() {
        let text = "# x\nblock Data\t2\t2\n0\t0\tn\t1\n1\t0\tf\t=A1+1\nblock Sum\t1\t1\n0\t0\tf\t=Data!A2\n";
        let book = Book::parse(text).unwrap();
        assert_eq!(book.formulas(), 2);
        assert_eq!(book.sized(1).formulas(), 1);
        let grown = book.sized(7);
        assert_eq!(grown.formulas(), 7);
        assert_eq!(grown.blocks[0].rows, 8);
        assert!(grown.blocks[0].cells.iter().any(|c| c.0 == 7));
    }
}
