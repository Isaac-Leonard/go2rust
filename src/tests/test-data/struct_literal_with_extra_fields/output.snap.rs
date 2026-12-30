pub fn TestRetryResumed(t: &mut testing::T) {
    #[derive(Default)]
    pub struct AnonymousStruct1 {}
    let mut x = AnonymousStruct1 {
        attempts: vec![],
    };
}
