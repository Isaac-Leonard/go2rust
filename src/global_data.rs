pub struct Settings {
    pub anonymous_name_counter: usize,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            anonymous_name_counter: 0,
        }
    }
}
