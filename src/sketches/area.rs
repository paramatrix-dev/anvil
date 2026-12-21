use crate::Edge;

/// A flat area that is enclosed by a closed chain of edges and may contain holes.
///
/// The boundary runs counter-clockwise and the holes run clockwise. Neither of them intersect
/// themselves or each other.
pub(crate) struct Area {
    pub(crate) boundary: Vec<Edge>,
    pub(crate) holes: Vec<Vec<Edge>>,
}
