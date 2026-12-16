use crate::Part;

impl Clone for Part {
    fn clone(&self) -> Self {
        Self {
            inner: self.inner.clone(),
        }
    }
}
