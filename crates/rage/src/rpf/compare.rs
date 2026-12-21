use super::{EntryKind, EntryRef, Error};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum EntryComparison {
    Equal,
    StorageOnly,
    Kind,
    Content,
}

impl EntryComparison {
    pub fn is_equal(self) -> bool {
        matches!(self, Self::Equal | Self::StorageOnly)
    }
}

/// Compares entries independently of their offsets and compression, with optional content equivalence.
pub fn compare_entries(
    left: EntryRef<'_>,
    right: EntryRef<'_>,
    equivalent: impl FnOnce(&[u8], &[u8]) -> bool,
) -> Result<EntryComparison, Error> {
    use EntryComparison::*;
    if left.nested().is_some() && right.nested().is_some() {
        return Ok(Equal);
    }
    let (lhs, rhs) = (left.entry().kind(), right.entry().kind());
    if left.nested().is_some() != right.nested().is_some() || !same_logical_kind(lhs, rhs) {
        return Ok(Kind);
    }
    let same_bytes = left.stored_eq(right)?;
    if lhs == rhs && same_bytes && left.entry().name() == right.entry().name() {
        return Ok(Equal);
    }
    let (a, b) = (left.read_logical()?, right.read_logical()?);
    if a == b || (left.entry().path().ends_with(".gfx") && same_movie(&a, &b)) || equivalent(&a, &b)
    {
        return Ok(if same_bytes { Equal } else { StorageOnly });
    }
    Ok(Content)
}

fn same_logical_kind(a: EntryKind, b: EntryKind) -> bool {
    match (a, b) {
        (EntryKind::Binary { .. }, EntryKind::Binary { .. }) => true,
        (
            EntryKind::Resource {
                system, graphics, ..
            },
            EntryKind::Resource {
                system: other_system,
                graphics: other_graphics,
                ..
            },
        ) => (system, graphics) == (other_system, other_graphics),
        _ => false,
    }
}

fn same_movie(a: &[u8], b: &[u8]) -> bool {
    fn uncompressed(bytes: &[u8]) -> Option<Vec<u8>> {
        crate::gfx::Movie::parse(bytes)
            .ok()?
            .encode_with(false)
            .ok()
    }
    uncompressed(a)
        .zip(uncompressed(b))
        .is_some_and(|(a, b)| a == b)
}
