#[derive(Default)]
pub struct TestStruct {
    pub first: int,
    pub second: string,
    pub last: int,
}
fn test() {
    let mut variable = TestStruct {
        first: 89,
        second: "Hello".to_string(),
        last: 42,
    };
}
