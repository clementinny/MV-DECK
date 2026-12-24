//! The calibration book on disk, and what its screen shows.
use mv_deck::calbook::{example, Book, Entry, Item, HEADER};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::Path;

#[derive(Default)]
pub struct CalBook {
    pub book: Book,
    /// An invented book is shown instead.
    pub example: Option<Book>,
    pub chosen: Option<Item>,
    /// The instrument's name while it is being typed.
    pub text: String,
}

impl CalBook {
    pub fn shown(&self) -> &Book {
        self.example.as_ref().unwrap_or(&self.book)
    }

    /// The chosen item, or the first one.
    pub fn item(&self) -> Option<Item> {
        let all = self.shown().items();
        let chosen = self.chosen.filter(|i| all.contains(i));
        chosen.or_else(|| all.first().copied())
    }

    pub fn show_example(&mut self, on: bool) {
        self.example = on.then(|| example(crate::bench::unix_now()));
        self.chosen = None;
    }
}

/// Add one line at the end; what is there stays untouched. A line that was
/// cut off when the power failed is closed first, so it spoils only itself.
pub fn append(path: &Path, e: &Entry) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let mut f = std::fs::OpenOptions::new()
        .read(true)
        .append(true)
        .create(true)
        .open(path)?;
    let mut text = String::new();
    if f.metadata()?.len() == 0 {
        text += HEADER;
    } else {
        f.seek(SeekFrom::End(-1))?;
        let mut last = [0];
        f.read_exact(&mut last)?;
        if last != *b"\n" {
            text.push('\n');
        }
    }
    text += &e.line();
    f.write_all(text.as_bytes())?;
    f.sync_all()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_are_added_and_a_cut_one_spoils_only_itself() {
        let dir = std::env::temp_dir().join(format!("mv-deck-book-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let path = dir.join("new").join("book.csv");
        let e = |at| Entry::supply(None, 7_400_000, 7_300_000, at, "Meter, old");
        append(&path, &e(1)).unwrap();
        append(&path, &e(2)).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.starts_with(HEADER));
        assert_eq!(Book::parse(&text).0.len(), 2);
        std::fs::write(&path, &text[..text.len() - 20]).unwrap();
        append(&path, &e(3)).unwrap();
        let (book, skipped) = Book::parse(&std::fs::read_to_string(&path).unwrap());
        assert_eq!((book.len(), skipped), (2, 1));
        assert_eq!(book.latest(Item::Supply), Some(&e(3)));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
