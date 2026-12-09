//! Estado de valor con detección de cambios.
pub struct State<T>(T);

impl<T> State<T> {
    pub fn new(value: T) -> Self {
        Self(value)
    }

    pub fn get(&self) -> &T {
        &self.0
    }
}

impl<T: PartialEq> State<T> {
    /// Indica si hay que volver a componer la vista.
    pub fn set(&mut self, value: T) -> bool {
        if self.0 == value {
            return false;
        }
        self.0 = value;
        true
    }

    pub fn update(&mut self, update: impl FnOnce(&T) -> T) -> bool {
        self.set(update(&self.0))
    }
}
