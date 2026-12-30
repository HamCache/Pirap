use pirap_domain::Document;

#[derive(Debug, Clone, PartialEq)]
#[must_use]
pub struct Cleared<T>(T);

impl<T> Cleared<T> {
    fn new(value: T) -> Self {
        Self(value)
    }

    pub fn get(&self) -> &T {
        &self.0
    }

    pub fn into_inner(self) -> T {
        self.0
    }
}

pub fn clear(document: Document) -> Cleared<Document> {
    Cleared::new(document)
}
