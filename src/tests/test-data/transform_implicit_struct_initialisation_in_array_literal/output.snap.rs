#[derive(Default)]
struct inner {
    pub inner_key: string,
}
fn test() {
    let mut test = {
        let array: [inner; 1] = [
            inner {
                inner_key: "hello".to_string(),
            },
        ];
        array
    };
}
