#[derive(Default)]
pub struct AnonymousStruct1 {
    pub test: bool,
}
fn test() {
    let mut arr = &[AnonymousStruct1 { test: true }, AnonymousStruct1 { test: false }];
}
