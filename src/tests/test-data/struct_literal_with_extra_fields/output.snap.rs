#[derive(Default)]
pub struct AnonymousStruct1 {}
pub fn TestRetryResumed(t: &mut testing::T) {
    let mut x = AnonymousStruct1 {
        attempts: vec![],
    };
}
