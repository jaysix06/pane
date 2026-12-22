//! Undo (Ctrl+Z) for Pane's own file operations: what each one did, item by
//! item as Windows reported it, and how to put it back. Only what is certain
//! is kept. An item that landed on something already there (a folder merged
//! into another, a file replaced) is left out: taking it back would take
//! what was there along. Deleting for good can't be undone.

use std::path::{Path, PathBuf};

use pane_shell::fileops::{Op, OpOutcome};
use pane_shell::recycle::Recycled;

/// How many operations can be undone, one after another.
pub const KEEP: usize = 20;

/// The way back.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Back {
    /// Moved: each item, as (where it is, where it was).
    Move(Vec<(PathBuf, PathBuf)>),
    /// Renamed: the item as it is, and the name it had.
    Rename(PathBuf, String),
    /// Copied or created: these go to the Recycle Bin.
    Recycle(Vec<PathBuf>),
    /// Sent to the Recycle Bin at this time (FILETIME) or a little later.
    Restore(Vec<PathBuf>, u64),
    /// A new folder: removed while it's still empty.
    RemoveFolder(PathBuf),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    /// "move of 3 items", after "Undo".
    pub label: String,
    pub back: Back,
}

fn name(p: &Path) -> String {
    p.file_name().map_or_else(|| p.display().to_string(), |n| n.to_string_lossy().into_owned())
}

fn what(paths: &[&Path]) -> String {
    match paths {
        [one] => name(one),
        many => format!("{} items", many.len()),
    }
}

/// Where `op` would put its items that something already is, looked at
/// before it runs.
pub fn already_there(op: &Op) -> Vec<PathBuf> {
    match op {
        Op::Copy { from, to } | Op::Move { from, to } => {
            from.iter().filter_map(|p| p.file_name()).map(|n| to.join(n)).filter(|p| p.symlink_metadata().is_ok()).collect()
        }
        _ => Vec::new(),
    }
}

/// Whether two paths name the same item, which may be gone. Windows gives
/// folders their long names where Pane may have been given the short ones
/// ("ADMINI~1"), so folders that read differently are looked up.
fn same_item(a: &Path, b: &Path) -> bool {
    let low = |p: &std::ffi::OsStr| p.to_string_lossy().to_lowercase();
    if low(a.as_os_str()) == low(b.as_os_str()) {
        return true;
    }
    let (Some(an), Some(bn), Some(ad), Some(bd)) = (a.file_name(), b.file_name(), a.parent(), b.parent()) else {
        return false;
    };
    low(an) == low(bn) && matches!((ad.canonicalize(), bd.canonicalize()), (Ok(x), Ok(y)) if x == y)
}

/// How to undo `op`, which began at `began` and did `out`.
pub fn entry(op: &Op, out: &OpOutcome, there: &[PathBuf], began: u64) -> Option<Entry> {
    // The items asked for (Windows also reports what's inside a folder), but
    // none that landed on something.
    let landed = |from: &[PathBuf]| -> Vec<(PathBuf, PathBuf)> {
        out.moved
            .iter()
            .filter(|(was, now)| from.iter().any(|f| same_item(f, was)) && !there.iter().any(|t| same_item(t, now)))
            .cloned()
            .collect()
    };
    let (verb, paths, back) = match op {
        Op::Move { from, .. } => {
            let items: Vec<_> = landed(from).into_iter().map(|(was, now)| (now, was)).collect();
            ("move", items.iter().map(|(now, _)| now.clone()).collect::<Vec<_>>(), Back::Move(items))
        }
        Op::Copy { from, .. } => {
            let made: Vec<_> = landed(from).into_iter().map(|(_, now)| now).collect();
            ("copy", made.clone(), Back::Recycle(made))
        }
        Op::Rename { path, .. } => {
            let (_, now) = out.moved.iter().find(|(was, _)| same_item(was, path))?;
            ("rename", vec![now.clone()], Back::Rename(now.clone(), name(path)))
        }
        Op::Delete { paths, permanent: false } => {
            let gone: Vec<_> = paths.iter().filter(|p| p.symlink_metadata().is_err()).cloned().collect();
            ("delete", gone.clone(), Back::Restore(gone, began))
        }
        Op::NewFolder { parent, name } => {
            let made = parent.join(name);
            ("new folder", vec![made.clone()], Back::RemoveFolder(made))
        }
        Op::Delete { permanent: true, .. } | Op::Purge { .. } | Op::Put { .. } => return None,
    };
    if paths.is_empty() || !out.failed.is_empty() && matches!(op, Op::NewFolder { .. }) {
        return None;
    }
    let refs: Vec<&Path> = paths.iter().map(PathBuf::as_path).collect();
    Some(Entry { label: format!("{verb} of {}", what(&refs)).replace("new folder of", "new folder"), back })
}

/// The bin's items that are `gone`, deleted at `began` or since: the latest
/// of each, should a path have been deleted more than once.
pub fn in_bin(bin: &[Recycled], gone: &[PathBuf], began: u64) -> Vec<Recycled> {
    gone.iter()
        .filter_map(|p| {
            bin.iter().filter(|r| r.deleted >= began && same_item(&r.original, p)).max_by_key(|r| r.deleted).cloned()
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(s: &str) -> PathBuf {
        PathBuf::from(s)
    }

    #[test]
    fn a_move_goes_back_item_by_item() {
        let op = Op::Move { from: vec![p(r"C:\a\x.txt"), p(r"C:\a\sub"), p(r"C:\a\old")], to: p(r"C:\b") };
        let out = OpOutcome {
            moved: vec![
                // Kept both: it has another name there.
                (p(r"C:\a\x.txt"), p(r"C:\b\x (2).txt")),
                (p(r"C:\a\sub"), p(r"C:\b\sub")),
                // What's inside a folder is reported too.
                (p(r"C:\a\sub\in.txt"), p(r"C:\b\sub\in.txt")),
                // Merged into a folder that was there.
                (p(r"C:\a\old"), p(r"C:\b\old")),
            ],
            ..Default::default()
        };
        let e = entry(&op, &out, &[p(r"C:\b\OLD")], 0).unwrap();
        assert_eq!(e.label, "move of 2 items");
        assert_eq!(
            e.back,
            Back::Move(vec![(p(r"C:\b\x (2).txt"), p(r"C:\a\x.txt")), (p(r"C:\b\sub"), p(r"C:\a\sub"))])
        );
    }

    #[test]
    fn a_copy_that_only_replaced_things_cant_be_undone() {
        let op = Op::Copy { from: vec![p(r"C:\a\x.txt")], to: p(r"C:\b") };
        let out = OpOutcome { moved: vec![(p(r"C:\a\x.txt"), p(r"C:\b\x.txt"))], ..Default::default() };
        assert_eq!(entry(&op, &out, &[p(r"C:\b\x.txt")], 0), None);
        assert_eq!(entry(&op, &out, &[], 0).unwrap().back, Back::Recycle(vec![p(r"C:\b\x.txt")]));
    }

    #[test]
    fn folders_that_read_differently_are_the_same() {
        let d = std::env::temp_dir().join(format!("pane-undo-{}", std::process::id()));
        std::fs::create_dir_all(d.join("sub")).unwrap();
        assert!(same_item(&d.join("gone.txt"), &d.join("sub").join("..").join("GONE.txt")));
        assert!(!same_item(&d.join("gone.txt"), &d.join("sub").join("gone.txt")));
        std::fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn deleting_for_good_isnt_offered() {
        let op = Op::Delete { paths: vec![p(r"C:\nowhere\x")], permanent: true };
        assert_eq!(entry(&op, &OpOutcome::default(), &[], 0), None);
    }

    #[test]
    fn finds_what_was_just_deleted() {
        let item = |orig: &str, deleted| Recycled {
            data: p(&format!(r"C:\$R{deleted}")),
            info: p(""),
            original: p(orig),
            is_dir: false,
            size: 0,
            deleted,
        };
        let bin = [item(r"C:\a\x", 5), item(r"C:\a\x", 20), item(r"C:\a\x", 30), item(r"C:\a\y", 40)];
        let found = in_bin(&bin, &[p(r"c:\A\x")], 10);
        assert_eq!(found.iter().map(|r| r.deleted).collect::<Vec<_>>(), [30]);
        assert!(in_bin(&bin, &[p(r"C:\a\x")], 31).is_empty(), "not one from before");
    }
}
