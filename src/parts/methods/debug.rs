use std::fmt::Debug;

use crate::Part;

impl Debug for Part {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self.stl() {
            Ok(stl) => f.debug_struct("Part").field("stl", &stl).finish(),
            Err(_) => f.write_str("Part::empty()"),
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::{Cube, IntoLength, Part};

    #[test]
    fn empty() {
        assert_eq!(format!("{:?}", Part::empty()), "Part::empty()")
    }

    #[test]
    fn not_empty() {
        assert!(format!("{:?}", Cube::from_size(1.m())).contains("vertex"))
    }
}
