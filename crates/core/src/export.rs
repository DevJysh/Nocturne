use std::fmt::Write;

use nocturne_db::Database;

use crate::diary::DiaryRepo;
use crate::error::CoreError;
use crate::notes::NoteRepo;
use crate::people::PeopleRepo;

/// Export non-vault diary entries, active notes, and people profiles to Markdown.
/// Per-person `private_notes` are excluded unless `include_private_notes` is explicitly `true`.
pub fn export_markdown(db: &Database, include_private_notes: bool) -> Result<String, CoreError> {
    let diary = DiaryRepo::new(db).list(false)?;
    let notes = NoteRepo::new(db).list_active(None)?;
    let people = PeopleRepo::new(db).list()?;

    let mut md = String::new();
    writeln!(&mut md, "# Nocturne Export\n").ok();

    writeln!(&mut md, "## Diary\n").ok();
    for entry in diary {
        writeln!(
            &mut md,
            "### {} — {} (Mood {}/7: {})\n",
            entry.entry_date,
            entry.title,
            entry.mood.as_u8(),
            entry.mood.feather_label()
        )
        .ok();
        if let Some(w) = entry.weather {
            writeln!(&mut md, "- Weather: {w}").ok();
        }
        if !entry.tags.is_empty() {
            writeln!(&mut md, "- Tags: {}", entry.tags.join(", ")).ok();
        }
        writeln!(&mut md, "\n{}\n", entry.body).ok();
    }

    writeln!(&mut md, "## Notes\n").ok();
    for note in notes {
        writeln!(&mut md, "### {}\n", note.title).ok();
        if let Some(folder) = note.folder {
            writeln!(&mut md, "- Folder: {folder}").ok();
        }
        writeln!(&mut md, "\n{}\n", note.body).ok();
        for item in note.checklist {
            let box_mark = if item.checked { "x" } else { " " };
            writeln!(&mut md, "- [{box_mark}] {}", item.text).ok();
        }
        writeln!(&mut md).ok();
    }

    writeln!(&mut md, "## People\n").ok();
    for person in people {
        writeln!(&mut md, "### {}\n", person.name).ok();
        if let Some(rel) = person.relationship {
            writeln!(&mut md, "- Relationship: {rel}").ok();
        }
        if let Some(bday) = person.birthday {
            writeln!(&mut md, "- Birthday: {bday}").ok();
        }
        if let Some(facts) = person.facts {
            writeln!(&mut md, "- Facts: {facts}").ok();
        }
        if include_private_notes {
            if let Some(private) = person.private_notes {
                writeln!(&mut md, "- Private Notes: {private}").ok();
            }
        }
        writeln!(&mut md).ok();
    }

    Ok(md)
}
