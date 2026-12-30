#[derive(Default)]
pub struct AnonymousStruct1 {
    pub want: string,
}
fn test() {
    let mut tests = &[
        AnonymousStruct1 {
            want: "0123456789".to_string(),
        },
    ];
}
